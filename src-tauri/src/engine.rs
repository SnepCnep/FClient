//! The background loop: every 5 s it looks at FiveM (process list, history file), feeds the playtime tracker, and
//! runs a sync when the scheduler says one is due. Most ticks send nothing at all.

use crate::secrets;
use crate::state::{Inner, Rejoin, Session, Shared, Snapshot, SyncProblem};
use fclient_core::account::{AccountData, Merged};
use chrono::Utc;
use fclient_core::api::ApiError;
use fclient_core::fivem::disconnect::{Disconnect, DisconnectKind, ReconnectMode};
use fclient_core::fivem::{history, process, Installs};
use fclient_core::playtime::Tracker;
use fclient_core::protocol::{ClientInfo, FriendList, PresenceState, Reason, SyncRequest, PROTOCOL};
use fclient_core::settings::SyncedSettings;
use fclient_core::store;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};

const TICK: Duration = Duration::from_secs(5);
const CHECKPOINT: Duration = Duration::from_secs(30);
/// How long a rejoin counts down (time to read why you dropped, or to cancel).
const REJOIN_AFTER: chrono::TimeDelta = chrono::TimeDelta::seconds(10);
/// How often a watched full server is checked, and for how long.
const QUEUE_EVERY: Duration = Duration::from_secs(20);
const QUEUE_FOR: chrono::TimeDelta = chrono::TimeDelta::hours(1);
/// How often GitHub is asked for a newer FClient.
const UPDATE_EVERY: Duration = Duration::from_secs(6 * 3600);
/// How old the playing server's status may get while Discord shows it.
const DISCORD_STATUS_AGE: Duration = Duration::from_secs(120);

pub fn start(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        let mut interval = tokio::time::interval(TICK);
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            interval.tick().await;
            tick(&app).await;
        }
    });
}

/// Sends the UI a fresh snapshot (and updates the tray's join list when it changed).
pub fn emit(app: &AppHandle) {
    let snapshot: Snapshot = app.state::<Shared>().lock().snapshot();
    let _ = app.emit("state", snapshot);
    crate::tray::refresh(app);
}

async fn tick(app: &AppHandle) {
    let state = tauri::async_runtime::spawn_blocking(process::state).await.unwrap_or_default();
    let shared = app.state::<Shared>();

    let (mut changed, history_folder, edition) = {
        let mut inner = shared.lock();
        let game = state.game;
        // Legacy or Enhanced: from where the game's exe is. Each keeps its own join history.
        let edition = game.then(|| inner.installs.edition_of(state.game_exe.as_deref()));
        if edition.is_some() && inner.watched != edition {
            inner.watcher = None;
            inner.watched = edition;
        }
        let mut changed = inner.fivem != state || inner.game_edition != edition;
        inner.fivem = state;
        inner.game_edition = edition;
        let enabled = inner.account().is_some() && inner.synced_settings().track_playtime;
        let events = inner.tracker.tick(Utc::now(), game, enabled);
        changed |= inner.apply_tracker_events(events);

        if inner.last_checkpoint.elapsed() >= CHECKPOINT && inner.tracker.current().is_some() {
            let open = inner.tracker.current().cloned();
            if let Some(account) = inner.account_mut() {
                account.checkpoint(open);
            }
            inner.save_account();
            inner.last_checkpoint = Instant::now();
            changed = true; // the running timer and totals moved
        }

        // Only look at FiveM's history while the game runs, and only read it when the files changed.
        let folder = edition.and_then(|e| inner.installs.get(e)).map(|i| i.history_folder());
        let watch = game && inner.account().is_some();
        let folder = folder.filter(|f| watch && inner.watcher.as_ref().is_none_or(|w| w.changed(history::last_write(f))));
        (changed, folder, edition)
    };

    let mut unnamed = None;
    if let Some(folder) = history_folder {
        let snapshot = tauri::async_runtime::spawn_blocking(move || history::read(&folder)).await.unwrap_or_default();
        let mut inner = shared.lock();
        let current_address = inner.tracker.current().and_then(|s| s.server_id).and_then(|id| inner.server(id)).map(|s| s.address);
        let joined = match inner.watcher.as_mut() {
            Some(watcher) => watcher.check(&snapshot, current_address.as_deref()),
            None => {
                // Also catches the server you joined before FClient started (or before you signed in).
                let (watcher, current) = history::HistoryWatcher::start(&snapshot, inner.fivem.started_at);
                inner.watcher = Some(watcher);
                current
            }
        };
        if let Some(address) = joined {
            let name = snapshot.name_of(&address).map(str::to_string);
            if let Some(id) = inner.server_for_address(&address, true, edition, name.as_deref()) {
                let events = inner.tracker.joined(id, Utc::now());
                inner.apply_tracker_events(events);
                if name.is_none() {
                    unnamed = Some(address);
                }
            }
        }
    }
    // Current FiveM keeps the server's name in a compressed record: ask the Cfx.re list instead.
    if let Some(address) = unnamed {
        let status = fclient_core::cfx::status(&shared.http, &address).await;
        let mut inner = shared.lock();
        if let Some(name) = status.name.clone().filter(|n| !n.trim().is_empty()) {
            inner.server_for_address(&address, true, edition, Some(&name));
        }
        inner.statuses.insert(address, (Instant::now(), status));
    }

    changed |= watch_drops(app).await;
    changed |= rejoin_when_due(app).await;
    changed |= check_queue(app).await;
    update_discord(app).await;
    check_for_update(app);

    let due = {
        let inner = shared.lock();
        if inner.syncing || inner.quitting || inner.session.is_none() {
            None
        } else {
            // The overlay's open panel shows friends too: they're polled as if the window showed.
            inner.scheduler.next(inner.window_visible || crate::overlay::panel_open(&inner)).filter(|(at, _)| *at <= Instant::now()).map(|(_, r)| r)
        }
    };
    if let Some(reason) = due {
        sync(app, reason).await;
    } else if changed {
        emit(app);
    }
}

/// Looks for a newer FClient at start and then every few hours, in the background (the tick doesn't wait for it).
fn check_for_update(app: &AppHandle) {
    {
        let shared = app.state::<Shared>();
        let mut inner = shared.lock();
        if inner.next_update_check > Instant::now() {
            return;
        }
        inner.next_update_check = Instant::now() + UPDATE_EVERY;
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let shared = app.state::<Shared>();
        let Some(update) = fclient_core::update::check(&shared.http, crate::state::VERSION).await else { return };
        let changed = {
            let mut inner = shared.lock();
            let changed = inner.update.as_ref() != Some(&update);
            inner.update = Some(update);
            changed
        };
        if changed {
            emit(&app);
        }
    });
}

/// Crashes, kicks, bans and lost connections, from FiveM's log while the game runs and from a fresh crash dump when
/// it just stopped. Shows a notification and starts a rejoin countdown, as the settings say.
async fn watch_drops(app: &AppHandle) -> bool {
    let shared = app.state::<Shared>();
    let work = {
        let mut inner = shared.lock();
        let game = inner.fivem.game;
        // A new game: the last session's server no longer counts, and a rejoin still counting down isn't needed.
        if game && !inner.was_game {
            inner.session_server = None;
            inner.reconnect = None;
        }
        inner.was_game = game;
        if let Some(edition) = inner.game_edition {
            inner.session_edition = Some(edition);
        }
        if let Some(id) = inner.tracker.current().and_then(|s| s.server_id) {
            inner.session_server = Some(id);
        }
        let wanted = inner.account().is_some() && (inner.local.reconnect != ReconnectMode::Off || inner.local.notify_disconnect);
        let folders = inner.session_edition.and_then(|e| inner.installs.get(e)).map(|i| (i.logs_folder(), i.crashes_folder()));
        match (wanted, folders) {
            (true, Some(folders)) => Some((std::mem::take(&mut inner.drops), game, inner.fivem.started_at, folders)),
            _ => {
                inner.drops = Default::default();
                None
            }
        }
    };
    let Some((mut drops, game, started, (logs, crashes))) = work else { return false };
    let (drops, event) = tauri::async_runtime::spawn_blocking(move || {
        let event = drops.tick(game, started, &logs, &crashes);
        (drops, event)
    })
    .await
    .unwrap_or_default();
    let notification = {
        let mut inner = shared.lock();
        inner.drops = drops;
        match event {
            Some(event) => on_drop(&mut inner, event),
            None => return false,
        }
    };
    if let Some((title, body)) = notification {
        crate::overlay::notify(app, title, body);
    }
    true
}

/// What a drop leads to: a rejoin countdown (when the settings cover it, the server is known and the limit allows)
/// and the notification to show, if any.
fn on_drop(inner: &mut Inner, event: Disconnect) -> Option<(String, String)> {
    let server = inner.session_server.and_then(|id| inner.server(id));
    let name = server.as_ref().map(|s| s.name.clone());
    let rejoin = server.is_some() && inner.local.reconnect.covers(event.kind) && inner.rejoins.take(Instant::now());
    if let (true, Some(server)) = (rejoin, &server) {
        inner.reconnect = Some(Rejoin {
            server_id: server.id,
            server_name: server.name.clone(),
            at: Utc::now() + REJOIN_AFTER,
            kind: event.kind,
            detail: event.detail.clone(),
        });
    }
    if !inner.local.notify_disconnect {
        return None;
    }
    let title = match (event.kind, name.as_deref()) {
        (DisconnectKind::Crash, _) => "FiveM crashed".to_string(),
        (DisconnectKind::Kick, Some(n)) => format!("Kicked from {n}"),
        (DisconnectKind::Kick, None) => "You were kicked".to_string(),
        (DisconnectKind::Ban, Some(n)) => format!("Banned from {n}"),
        (DisconnectKind::Ban, None) => "You were banned from the server".to_string(),
        (DisconnectKind::ConnectionLost, Some(n)) => format!("Disconnected from {n}"),
        (DisconnectKind::ConnectionLost, None) => "You were disconnected".to_string(),
    };
    let mut body = event.detail.map(|d| format!("{}.", d.trim_end_matches('.'))).unwrap_or_default();
    if rejoin {
        body = format!("{body} Rejoining in {} seconds…", REJOIN_AFTER.num_seconds()).trim().to_string();
    }
    Some((title, body))
}

/// Rejoins once the countdown is over. Only opens the join link: a running FiveM is never closed for this.
async fn rejoin_when_due(app: &AppHandle) -> bool {
    let due = {
        let shared = app.state::<Shared>();
        let mut inner = shared.lock();
        match &inner.reconnect {
            Some(r) if r.at <= Utc::now() => inner.reconnect.take(),
            _ => None,
        }
    };
    let Some(rejoin) = due else { return false };
    if let Err(message) = crate::commands::join_server(app, rejoin.server_id, false).await {
        crate::overlay::notify(app, format!("Couldn't rejoin {}", rejoin.server_name), message);
    }
    true
}

/// Checks the watched full servers and says when one has room (then stops watching it). Gives up after an hour.
async fn check_queue(app: &AppHandle) -> bool {
    let shared = app.state::<Shared>();
    let due: Vec<String> = {
        let inner = shared.lock();
        inner.queue.iter().filter(|q| q.next_check <= Instant::now()).map(|q| q.address.clone()).collect()
    };
    let mut changed = false;
    for address in due {
        let status = fclient_core::cfx::status(&shared.http, &address).await;
        let mut notification = None;
        {
            let mut inner = shared.lock();
            let Some(at) = inner.queue.iter().position(|q| q.address == address) else { continue };
            let room = status.online && status.max_players > 0 && status.players < status.max_players;
            if room {
                let watch = inner.queue.remove(at);
                notification = Some((
                    format!("There's room on {}", watch.name),
                    format!("{} of {} players. Join now, before it fills up again.", status.players, status.max_players),
                ));
                changed = true;
            } else if Utc::now() - inner.queue[at].since > QUEUE_FOR {
                inner.queue.remove(at);
                changed = true;
            } else {
                inner.queue[at].next_check = Instant::now() + QUEUE_EVERY;
            }
            inner.statuses.insert(address, (Instant::now(), status));
        }
        if let Some((title, body)) = notification {
            crate::overlay::notify(app, title, body);
        }
    }
    changed
}

/// Your Discord status: the server you play on (name, players, logo, a join button), "Playing FiveM" in the menus,
/// "Starting FiveM" while only the launcher runs; nothing while FiveM is closed, you appear offline or hide your
/// server, or the setting is off.
async fn update_discord(app: &AppHandle) {
    let shared = app.state::<Shared>();
    // The playing server's status, kept fresh while it's shown (the window may be closed).
    let stale = {
        let inner = shared.lock();
        discord_wanted(&inner)
            .then(|| inner.tracker.current().and_then(|s| s.server_id).and_then(|id| inner.server(id)))
            .flatten()
            .map(|s| s.address)
            .filter(|a| inner.statuses.get(a).is_none_or(|(at, _)| at.elapsed() > DISCORD_STATUS_AGE))
    };
    if let Some(address) = stale {
        let status = fclient_core::cfx::status(&shared.http, &address).await;
        shared.lock().statuses.insert(address, (Instant::now(), status));
    }
    let activity = discord_activity(&shared.lock());
    shared.discord.set(activity);
}

fn discord_wanted(inner: &Inner) -> bool {
    let synced = inner.synced_settings();
    inner.account().is_some() && inner.local.discord_status && synced.share_activity && !synced.appear_offline && inner.fivem.running
}

fn discord_activity(inner: &Inner) -> Option<crate::discord::Activity> {
    use crate::discord::Activity;
    if !discord_wanted(inner) {
        return None;
    }
    if !inner.fivem.game {
        return Some(Activity { details: "Starting FiveM".into(), ..Default::default() });
    }
    let current = inner.tracker.current();
    let Some(server) = current.and_then(|s| s.server_id).and_then(|id| inner.server(id)) else {
        let started_at = inner.fivem.started_at.and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs() as i64);
        return Some(Activity { details: "Playing FiveM".into(), started_at, ..Default::default() });
    };
    let status = inner.statuses.get(&server.address).map(|(_, s)| s).filter(|s| s.online);
    let buttons = fclient_core::address::join_code_of(&server.address)
        .map(|code| vec![("Join server".to_string(), format!("https://cfx.re/join/{code}"))])
        .unwrap_or_default();
    Some(Activity {
        details: server.name.clone(),
        state: status.filter(|s| s.max_players > 0).map(|s| format!("{} of {} players", s.players, s.max_players)),
        started_at: current.map(|s| s.started_at.timestamp()),
        large_image: status.and_then(|s| s.icon_url.clone()),
        large_text: Some(server.name.clone()),
        buttons,
    })
}

/// Runs one sync now: sends the outbox and presence, applies the answer.
pub async fn sync(app: &AppHandle, reason: Reason) {
    let shared = app.state::<Shared>();
    let (token, request, sent, started, friends_before) = {
        let mut inner = shared.lock();
        if inner.syncing {
            return;
        }
        let presence = if reason == Reason::Quit {
            fclient_core::protocol::Presence { state: PresenceState::Offline, server: None }
        } else {
            inner.presence()
        };
        let wants_friends = inner.window_visible || inner.synced_settings().wants_friend_updates() || crate::overlay::wants_friends(&inner);
        let Some(session) = &inner.session else { return };
        let payload = session.account.payload();
        let request = SyncRequest {
            protocol: PROTOCOL,
            client: ClientInfo { version: crate::state::VERSION.into(), platform: "windows" },
            reason,
            have: payload.have,
            presence: Some(presence),
            sessions: payload.sessions,
            servers: payload.servers,
            settings: payload.settings,
            friends: wants_friends,
        };
        let token = session.token.clone();
        let before = session.account.friends.clone();
        inner.syncing = true;
        (token, request, payload.sent, Instant::now(), before)
    };
    emit(app);

    let result = if reason == Reason::Quit {
        shared.api.sync_quick(&token, &request).await
    } else {
        shared.api.sync(&token, &request).await
    };

    let mut notifications = Vec::new();
    {
        let mut inner = shared.lock();
        inner.syncing = false;
        match result {
            Ok(response) => {
                let timing = response.timing;
                let data_dir = inner.data_dir.clone();
                let Some(session) = inner.session.as_mut() else { return };
                for rejected in session.account.apply(&sent, response) {
                    log::warn!("the backend refused a {} ({:?}): {}", rejected.kind, rejected.id, rejected.error);
                }
                // Now the account's own servers are known: bring in what was used without an account.
                let merged = if session.account.bring_offline { bring_offline_in(&data_dir, &mut session.account) } else { None };
                let after = session.account.friends.clone();
                inner.scheduler.succeeded(started, Instant::now(), timing);
                inner.sync_error = None;
                if let Some(merged) = merged {
                    inner.notice = merged_notice(merged);
                    inner.scheduler.trigger(Reason::Change, Instant::now());
                }
                inner.save_account();
                notifications = friend_notifications(&inner, &friends_before, &after);
            }
            Err(ApiError::Unauthorized(message)) | Err(ApiError::Forbidden(message)) => {
                // Expired or banned: sign out here, keep the outbox on disk for the next sign-in.
                inner.save_account();
                sign_out_locally(&mut inner);
                inner.notice = Some(message);
            }
            Err(ApiError::TooOld { message, .. }) => {
                inner.scheduler.set_paused(true);
                inner.notice = Some(message);
            }
            Err(err) => {
                if !err.is_temporary() {
                    log::error!("sync failed: {err}");
                }
                let retry = err.retry_after().or((!err.is_temporary()).then_some(Duration::from_secs(600)));
                inner.scheduler.failed(Instant::now(), retry);
                inner.sync_error = Some(SyncProblem { message: err.to_string(), temporary: err.is_temporary() });
            }
        }
    }
    for (title, body) in notifications {
        crate::overlay::notify(app, title, body);
    }
    emit(app);
}

/// One tray notification per friend who just started playing: same server as you > one of your servers > playing.
fn friend_notifications(inner: &crate::state::Inner, before: &FriendList, after: &FriendList) -> Vec<(String, String)> {
    let settings: SyncedSettings = inner.synced_settings();
    let Some(account) = inner.account() else { return vec![] };
    // The first list after signing in isn't news.
    if before.friends.is_empty() {
        return vec![];
    }
    let mine = inner.tracker.current().and_then(|s| s.server_id).and_then(|id| account.server(id));
    let mut out = Vec::new();
    for friend in &after.friends {
        let p = &friend.presence;
        let was = before.friends.iter().find(|f| f.user_id == friend.user_id).map(|f| (&f.presence.state, &f.presence.server_address));
        let now_playing = p.state == PresenceState::Playing;
        let changed = was.is_none_or(|(state, address)| *state != PresenceState::Playing || *address != p.server_address);
        if !now_playing || !changed {
            continue;
        }
        let address = p.server_address.as_deref().unwrap_or("");
        let server = p.server_name.clone().unwrap_or_else(|| "FiveM".into());
        let same = mine.is_some_and(|m| fclient_core::address::matches(&m.address, m.endpoints.as_deref(), address));
        let on_mine = !address.is_empty() && account.servers.iter().any(|s| !s.removed && fclient_core::address::matches(&s.address, s.endpoints.as_deref(), address));
        if same && settings.notify_friend_same_server {
            out.push((format!("{} joined your server", friend.username), server));
        } else if on_mine && settings.notify_friend_on_my_servers {
            out.push((format!("{} is playing on one of your servers", friend.username), server));
        } else if settings.notify_friend_playing {
            out.push((format!("{} started playing", friend.username), server));
        }
    }
    out
}

/// Brings the offline profile into the account (after the account's first sync) and moves the offline file to a
/// backup next to it, with everything in it, also playtime too old for the backend. None when there's nothing.
fn bring_offline_in(data_dir: &std::path::Path, account: &mut AccountData) -> Option<Merged> {
    account.bring_offline = false;
    let offline = Inner::load_offline(data_dir)?;
    let merged = account.merge_offline(&offline, Utc::now());
    let path = Inner::offline_path(data_dir);
    let backup = path.with_file_name(format!("offline-{}.json", Utc::now().format("%Y%m%d-%H%M%S")));
    if let Err(err) = std::fs::rename(&path, &backup) {
        log::error!("moving the offline profile to {} failed: {err}", backup.display());
    }
    Some(merged)
}

fn merged_notice(merged: Merged) -> Option<String> {
    if merged.servers == 0 && merged.sessions == 0 && merged.too_old == 0 {
        return None;
    }
    let mut text = "What you did without an account (servers and playtime) is now in your account.".to_string();
    if merged.too_old > 0 {
        text.push_str(" Playtime older than 90 days can't be added to an account; it stays in a backup on this PC.");
    }
    Some(text)
}

/// Signs in with a token from the backend (or the one remembered from last time). `bring_offline`: what was used
/// without an account on this PC comes along (after the first sync).
pub fn sign_in(app: &AppHandle, token: String, me: fclient_core::protocol::Me, bring_offline: bool) {
    let shared = app.state::<Shared>();
    let mut inner = shared.lock();
    // Leaving the offline profile: its running session ends there and is saved, so it can come along.
    if inner.is_offline() {
        let events = inner.tracker.stop();
        inner.apply_tracker_events(events);
        inner.local.offline = false;
        inner.save_local();
    }
    let bring = bring_offline && inner.offline.as_ref().is_some_and(AccountData::has_offline_data);
    inner.offline = None;
    secrets::save(&token, &me.id);
    let mut account: AccountData = store::load(&Inner::account_path(&inner.data_dir, &me.id));
    account.me = Some(me);
    account.bring_offline |= bring;

    // A session left open by a crash continues (game still running) or is finished now.
    let (tracker, events) = Tracker::resume(account.outbox.open.clone(), inner.fivem.game, Utc::now());
    inner.session = Some(Session { token, account });
    inner.tracker = tracker;
    inner.apply_tracker_events(events);
    inner.watcher = None;
    inner.notice = None;
    inner.sync_error = None;
    inner.scheduler.reset();
    inner.scheduler.trigger(Reason::Start, Instant::now());
    inner.save_account();
}

/// Forgets the session on this PC (the account file with its outbox stays for the next sign-in).
pub fn sign_out_locally(inner: &mut crate::state::Inner) {
    secrets::clear();
    inner.session = None;
    inner.offline = Inner::load_offline(&inner.data_dir);
    inner.tracker = Tracker::default();
    inner.watcher = None;
    inner.scheduler.reset();
}

/// Uses FClient without an account: the offline profile (or a new one), with a session a crash left open picked up.
pub fn use_offline(app: &AppHandle) {
    let shared = app.state::<Shared>();
    let mut inner = shared.lock();
    if inner.session.is_some() {
        return;
    }
    if inner.offline.is_none() {
        inner.offline = Some(AccountData::default());
    }
    inner.local.offline = true;
    inner.save_local();
    let open = inner.offline.as_ref().and_then(|o| o.outbox.open.clone());
    let (tracker, events) = Tracker::resume(open, inner.fivem.game, Utc::now());
    inner.tracker = tracker;
    inner.apply_tracker_events(events);
    inner.watcher = None;
    inner.notice = None;
    inner.sync_error = None;
    inner.scheduler.reset();
    inner.save_account();
}

/// Stops using FClient without an account (to sign in): the running session ends; everything stays on disk.
pub fn leave_offline(app: &AppHandle) {
    let shared = app.state::<Shared>();
    let mut inner = shared.lock();
    if !inner.is_offline() {
        return;
    }
    let events = inner.tracker.stop();
    inner.apply_tracker_events(events);
    inner.save_account();
    inner.local.offline = false;
    inner.save_local();
    inner.tracker = Tracker::default();
    inner.watcher = None;
}

/// Signs out: ends the running session, sends everything with presence "offline", revokes the token.
pub async fn sign_out(app: &AppHandle) {
    let shared = app.state::<Shared>();
    let token = {
        let mut inner = shared.lock();
        let events = inner.tracker.stop();
        inner.apply_tracker_events(events);
        inner.session.as_ref().map(|s| s.token.clone())
    };
    sync(app, Reason::Quit).await;
    if let Some(token) = token {
        let _ = shared.api.logout(&token).await;
    }
    let mut inner = shared.lock();
    inner.save_account();
    sign_out_locally(&mut inner);
    drop(inner);
    emit(app);
}

/// Quit: ends the running session, one last sync (3 s at most), then exits.
pub async fn quit(app: &AppHandle) {
    let shared = app.state::<Shared>();
    {
        let mut inner = shared.lock();
        if inner.quitting {
            return;
        }
        inner.quitting = true;
        let events = inner.tracker.stop();
        inner.apply_tracker_events(events);
        inner.save_account();
    }
    let signed_in = shared.lock().session.is_some();
    if signed_in {
        sync(app, Reason::Quit).await;
    }
    app.exit(0);
}

/// Restores the remembered sign-in at start (no request: the scheduler's start sync does that).
pub fn restore(app: &AppHandle) {
    let Some((token, user_id)) = secrets::load() else {
        if app.state::<Shared>().lock().local.offline {
            use_offline(app);
        }
        return;
    };
    let me = {
        let shared = app.state::<Shared>();
        let inner = shared.lock();
        let account: fclient_core::account::AccountData = store::load(&crate::state::Inner::account_path(&inner.data_dir, &user_id));
        account.me
    };
    let me = me.unwrap_or(fclient_core::protocol::Me {
        id: user_id,
        username: String::new(),
        role: "user".into(),
        friend_key: String::new(),
        avatar_version: None,
    });
    sign_in(app, token, me, false);
}

/// Detects both FiveM clients and both games again (after the user picked a folder, or asked to search again).
pub fn redetect(app: &AppHandle) {
    let shared = app.state::<Shared>();
    let mut inner = shared.lock();
    inner.installs = Installs::detect(inner.local.fivem_folder.as_deref(), inner.local.enhanced_folder.as_deref());
    inner.games = fclient_core::fivem::gta::Games::detect(inner.local.gta_folder.as_deref(), inner.local.gta_enhanced_folder.as_deref(), &inner.installs);
    inner.watcher = None;
    inner.watched = None;
}
