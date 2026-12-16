//! Everything the running app knows, behind one lock, plus the snapshot the UI renders from.

use chrono::{DateTime, Local, Utc};
use fclient_core::account::{AccountData, PlaytimeView};
use fclient_core::api::Api;
use fclient_core::cfx::ServerStatus;
use fclient_core::fivem::history::HistoryWatcher;
use fclient_core::fivem::process::FiveMState;
use fclient_core::fivem::disconnect::{self, DisconnectKind};
use fclient_core::fivem::gta::Games;
use fclient_core::fivem::{Edition, Installs};
use fclient_core::playtime::{Event, Tracker};
use fclient_core::protocol::{Announcement, FriendList, Me, Presence, PresenceState, Reason, ServerDoc, Timing};
use fclient_core::settings::{LocalSettings, SyncedSettings};
use fclient_core::store;
use fclient_core::sync::Scheduler;
use serde::Serialize;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use std::time::Instant;
use uuid::Uuid;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Where the window may open links (the opener's scope in capabilities/default.json allows the same).
const OPENABLE: [&str; 2] = ["https://fclient.snepcnep.nl/", "https://github.com/SnepCnep/"];

/// An announcement's link as the window may open it: a path on FClient's site becomes its full address; a link to
/// anywhere else is dropped (no button), so the server can't send people to another site or program.
fn openable_link(link: Option<&str>) -> Option<String> {
    let link = link?.trim();
    let full = match link.strip_prefix('/') {
        Some(path) if !path.starts_with('/') && !path.starts_with('\\') => format!("{}{path}", OPENABLE[0]),
        Some(_) => return None,
        None => link.to_string(),
    };
    let clean = !full.chars().any(|c| c.is_whitespace() || c.is_control() || matches!(c, '"' | '<' | '>' | '\\'));
    // Written back unchanged by the URL parser: no `..` (or encoded dots), login or port that would lead elsewhere.
    let plain = fclient_core::reqwest::Url::parse(&full).is_ok_and(|url| url.as_str() == full && url.username().is_empty() && url.password().is_none() && url.port().is_none());
    (clean && plain && OPENABLE.iter().any(|base| full.starts_with(base))).then_some(full)
}

/// The official backend. Forks and self-hosters build with `FCLIENT_API_URL=https://… cargo tauri build`.
pub fn api_url() -> String {
    if cfg!(debug_assertions) {
        if let Ok(url) = std::env::var("FCLIENT_API_URL") {
            return url;
        }
    }
    option_env!("FCLIENT_API_URL").unwrap_or("https://fclient.snepcnep.nl").to_string()
}

pub struct Shared {
    inner: Mutex<Inner>,
    pub api: Api,
    pub http: fclient_core::reqwest::Client,
    /// Your Discord status (a thread that talks to the Discord app on this PC, if it runs).
    pub discord: crate::discord::Presence,
}

impl Shared {
    pub fn new(data_dir: PathBuf) -> Self {
        let mut local: LocalSettings = store::load(&data_dir.join("settings.json"));
        // A folder off this PC's own drives (hand-edited, or from an older version) is forgotten and searched for again.
        for folder in [&mut local.fivem_folder, &mut local.enhanced_folder, &mut local.gta_folder, &mut local.gta_enhanced_folder] {
            if folder.as_deref().is_some_and(|f| !fclient_core::drives::on_this_pc(f)) {
                *folder = None;
            }
        }
        let offline = Inner::load_offline(&data_dir);
        let installs = Installs::detect(local.fivem_folder.as_deref(), local.enhanced_folder.as_deref());
        let games = Games::detect(local.gta_folder.as_deref(), local.gta_enhanced_folder.as_deref(), &installs);
        Self {
            inner: Mutex::new(Inner {
                data_dir,
                local,
                session: None,
                offline,
                tracker: Tracker::default(),
                watcher: None,
                fivem: FiveMState::default(),
                installs,
                games,
                drops: disconnect::Watcher::default(),
                rejoins: disconnect::Attempts::default(),
                reconnect: None,
                was_game: false,
                session_edition: None,
                session_server: None,
                queue: Vec::new(),
                tray_servers: Vec::new(),
                game_edition: None,
                watched: None,
                scheduler: Scheduler::new(Timing::default()),
                window_visible: false,
                syncing: false,
                sync_error: None,
                notice: None,
                statuses: HashMap::new(),
                last_checkpoint: Instant::now(),
                quitting: false,
                update: None,
                next_update_check: Instant::now(),
                overlay: Default::default(),
            }),
            api: Api::new(&api_url(), VERSION),
            http: fclient_core::cfx::client(),
            discord: crate::discord::Presence::start(None),
        }
    }

    pub fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

/// A signed-in account.
pub struct Session {
    pub token: String,
    pub account: AccountData,
}

pub struct Inner {
    pub data_dir: PathBuf,
    pub local: LocalSettings,
    pub session: Option<Session>,
    /// What was used without an account on this PC (`accounts/offline.json`), while signed out. In use when
    /// `local.offline` is on; otherwise kept to offer bringing it into an account at sign-in.
    pub offline: Option<AccountData>,
    pub tracker: Tracker,
    pub watcher: Option<HistoryWatcher>,
    pub fivem: FiveMState,
    pub installs: Installs,
    /// Where GTA V and GTA V Enhanced themselves are.
    pub games: Games,
    /// Drops out of a server (crash, kick, ban, lost connection), from FiveM's log and crash dumps.
    pub drops: disconnect::Watcher,
    /// Automatic rejoins lately (at most 3 in 10 minutes).
    pub rejoins: disconnect::Attempts,
    /// A rejoin counting down.
    pub reconnect: Option<Rejoin>,
    /// The game ran at the last look.
    pub was_game: bool,
    /// The client and server of the last game session (kept after the game stops, for a crash).
    pub session_edition: Option<Edition>,
    pub session_server: Option<Uuid>,
    /// Full servers watched for a free slot.
    pub queue: Vec<QueueWatch>,
    /// The servers the tray's join menu shows now (rebuilt when this changes).
    pub tray_servers: Vec<(Uuid, String)>,
    /// Which client the running game is (None while it isn't running).
    pub game_edition: Option<Edition>,
    /// Whose join history `watcher` reads (Legacy and Enhanced each keep their own).
    pub watched: Option<Edition>,
    pub scheduler: Scheduler,
    pub window_visible: bool,
    pub syncing: bool,
    /// Why the last sync failed, shown as a small hint.
    pub sync_error: Option<SyncProblem>,
    /// Something the user must see (signed out because the session expired, update needed).
    pub notice: Option<String>,
    pub statuses: HashMap<String, (Instant, ServerStatus)>,
    pub last_checkpoint: Instant,
    pub quitting: bool,
    /// A newer FClient on GitHub, if one was found.
    pub update: Option<fclient_core::update::Update>,
    pub next_update_check: Instant,
    /// The in-game overlay's windows, shortcut and notifications.
    pub overlay: crate::overlay::Runtime,
}

impl Inner {
    /// The signed-in account's data, or the offline profile while FClient is used without an account.
    pub fn account(&self) -> Option<&AccountData> {
        match &self.session {
            Some(session) => Some(&session.account),
            None => self.offline.as_ref().filter(|_| self.local.offline),
        }
    }

    pub fn account_mut(&mut self) -> Option<&mut AccountData> {
        match &mut self.session {
            Some(session) => Some(&mut session.account),
            None if self.local.offline => self.offline.as_mut(),
            None => None,
        }
    }

    /// Used without an account right now.
    pub fn is_offline(&self) -> bool {
        self.session.is_none() && self.local.offline
    }

    pub fn offline_path(data_dir: &Path) -> PathBuf {
        data_dir.join("accounts").join("offline.json")
    }

    /// The offline profile on disk, if there is one.
    pub fn load_offline(data_dir: &Path) -> Option<AccountData> {
        let path = Self::offline_path(data_dir);
        path.is_file().then(|| store::load(&path))
    }

    pub fn synced_settings(&self) -> SyncedSettings {
        self.account().map(|a| SyncedSettings::from_map(&a.settings)).unwrap_or_default()
    }

    pub fn account_path(data_dir: &Path, user_id: &str) -> PathBuf {
        let safe: String = user_id.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-').collect();
        data_dir.join("accounts").join(format!("{safe}.json"))
    }

    /// Writes the account (data + outbox), or the offline profile while in use, to disk.
    pub fn save_account(&self) {
        let Some(session) = &self.session else {
            if let Some(offline) = self.offline.as_ref().filter(|_| self.local.offline) {
                if let Err(err) = store::save(&Self::offline_path(&self.data_dir), offline) {
                    log::error!("saving the offline profile failed: {err}");
                }
            }
            return;
        };
        let Some(me) = &session.account.me else { return };
        if let Err(err) = store::save(&Self::account_path(&self.data_dir, &me.id), &session.account) {
            log::error!("saving the account failed: {err}");
        }
    }

    pub fn save_local(&self) {
        if let Err(err) = store::save(&self.data_dir.join("settings.json"), &self.local) {
            log::error!("saving settings failed: {err}");
        }
    }

    /// Handles what the playtime tracker reported. Returns true when the backend should hear about it.
    pub fn apply_tracker_events(&mut self, events: Vec<Event>) -> bool {
        let mut tell = false;
        for event in events {
            match event {
                Event::Finished(session) => {
                    if let Some(account) = self.account_mut() {
                        account.finish_session(session);
                    }
                    tell = true;
                }
                Event::Started { .. } | Event::ServerKnown { .. } => tell = true,
                Event::Discarded => {
                    if let Some(account) = self.account_mut() {
                        account.checkpoint(None);
                    }
                    tell = true;
                }
            }
        }
        if tell {
            let open = self.tracker.current().cloned();
            if let Some(account) = self.account_mut() {
                account.checkpoint(open);
            }
            self.save_account();
            self.scheduler.trigger(Reason::Game, Instant::now());
        }
        tell
    }

    /// What friends see: appear offline, playing (with the server only if shared), or online.
    pub fn presence(&self) -> Presence {
        let settings = self.synced_settings();
        if settings.appear_offline {
            return Presence { state: PresenceState::Offline, server: None };
        }
        if self.fivem.game {
            let server_id = self.tracker.current().and_then(|s| s.server_id);
            let server = self.account().and_then(|a| a.presence_server(server_id));
            return Presence { state: PresenceState::Playing, server };
        }
        Presence { state: PresenceState::Online, server: None }
    }

    pub fn snapshot(&self) -> Snapshot {
        let account = self.account();
        let current = self.tracker.current();
        let playing = current.map(|s| Playing {
            server_id: s.server_id,
            server_name: s.server_id.and_then(|id| account?.server(id)).map(|srv| srv.name.clone()),
            started_at: s.started_at,
        });
        let pending = account.map(|a| a.outbox.sessions.len() + a.outbox.servers.len() + usize::from(a.outbox.settings.is_some())).unwrap_or(0);
        let state = if self.is_offline() {
            "local"
        } else if self.syncing {
            "syncing"
        } else if let Some(problem) = &self.sync_error {
            if problem.temporary {
                "offline"
            } else {
                "paused"
            }
        } else if pending > 0 {
            "pending"
        } else {
            "synced"
        };
        Snapshot {
            version: VERSION,
            api_url: api_url().trim_end_matches('/').to_string(),
            signed_in: self.session.is_some(),
            offline: self.is_offline(),
            offline_data: self
                .offline
                .as_ref()
                .filter(|o| self.session.is_none() && !self.local.offline && o.has_offline_data())
                .map(|o| OfflineData {
                    servers: o.servers.iter().filter(|s| !s.removed).count(),
                    sessions: o.outbox.sessions.len() + usize::from(o.outbox.open.is_some()),
                }),
            me: account.and_then(|a| a.me.clone()),
            sync: SyncInfo { state, message: self.sync_error.as_ref().map(|p| p.message.clone()), pending },
            notice: self.notice.clone(),
            fivem: FiveMInfo {
                installed: self.installs.any(),
                legacy: self.installs.legacy.as_ref().map(|i| i.folder.display().to_string()),
                enhanced: self.installs.enhanced.as_ref().map(|i| i.folder.display().to_string()),
                running: self.fivem.running,
                game: self.fivem.game,
                edition: self.game_edition,
                games: self.games.clone(),
            },
            playing,
            servers: account.map(|a| a.servers.iter().filter(|s| !s.removed).cloned().collect()).unwrap_or_default(),
            playtime: account.map(|a| a.playtime_view(Local::now().date_naive())),
            friends: account.map(|a| a.friends.clone()).unwrap_or_default(),
            announcement: account.and_then(|a| a.announcement.clone()).map(|mut a| {
                a.link = openable_link(a.link.as_deref());
                a
            }),
            settings: self.synced_settings(),
            local: self.local.clone(),
            reconnect: self.reconnect.clone(),
            queue: self.queue.clone(),
            update: self.update.clone(),
            overlay: OverlayStatus { hotkey_ok: self.overlay.hotkey_ok },
        }
    }

    /// The saved server played most recently: what the "join last server" shortcut joins.
    pub fn last_played_server(&self) -> Option<Uuid> {
        let account = self.account()?;
        let view = account.playtime_view(Local::now().date_naive());
        view.totals
            .iter()
            .filter_map(|t| Some((t.server_id?, t.last_played_at?)))
            .filter(|(id, _)| account.servers.iter().any(|s| s.id == *id && !s.removed))
            .max_by_key(|(_, at)| *at)
            .map(|(id, _)| id)
    }

    /// Pinned servers first, then the most recently played: what the tray offers to join (6 at most).
    pub fn quick_join(&self) -> Vec<(Uuid, String)> {
        let Some(account) = self.account() else { return vec![] };
        let view = account.playtime_view(Local::now().date_naive());
        let last = |id: Uuid| view.totals.iter().find(|t| t.server_id == Some(id)).and_then(|t| t.last_played_at);
        let mut servers: Vec<&ServerDoc> = account.servers.iter().filter(|s| !s.removed).collect();
        servers.sort_by_key(|s| (std::cmp::Reverse(s.is_pinned), std::cmp::Reverse(last(s.id)), s.name.to_lowercase()));
        servers.into_iter().take(6).map(|s| (s.id, s.name.clone())).collect()
    }


    /// The saved server for an address, or a new one (added to the list when auto-add is on). `edition`: the client it
    /// was joined from, when known (FiveM's history says it for auto-added servers), remembered on the server.
    /// The saved server for `address`, added when needed. `name` is the server's name from FiveM's history, if known.
    pub fn server_for_address(&mut self, address: &str, auto_added: bool, edition: Option<Edition>, name: Option<&str>) -> Option<Uuid> {
        let name = name.map(str::trim).filter(|n| !n.is_empty());
        let auto_add = self.synced_settings().auto_add_servers;
        let account = self.account_mut()?;
        if let Some(existing) = account.server_by_address(address).cloned() {
            let mut server = existing.clone();
            if !auto_added {
                server.removed = false;
            }
            server.edition = edition.or(server.edition);
            // Still named after its address: use the real name once FiveM's history has it.
            if let Some(name) = name {
                if server.name == fclient_core::address::default_name(&server.address) {
                    server.name = name.to_string();
                }
            }
            if server != existing {
                account.put_server(server);
                self.scheduler.trigger(Reason::Change, Instant::now());
                self.save_account();
            }
            return Some(existing.id);
        }
        if auto_added && !auto_add {
            return None;
        }
        let mut server = fclient_core::account::new_server(address, name, auto_added, Utc::now())?;
        server.edition = edition;
        let id = server.id;
        account.put_server(server);
        self.scheduler.trigger(Reason::Change, Instant::now());
        self.save_account();
        Some(id)
    }

    pub fn server(&self, id: Uuid) -> Option<ServerDoc> {
        self.account()?.server(id).cloned()
    }
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub version: &'static str,
    pub api_url: String,
    pub signed_in: bool,
    /// Used without an account: everything stays on this PC.
    pub offline: bool,
    /// On the sign-in screen: what was used without an account, which signing in can bring along.
    pub offline_data: Option<OfflineData>,
    pub me: Option<Me>,
    pub sync: SyncInfo,
    pub notice: Option<String>,
    pub fivem: FiveMInfo,
    pub playing: Option<Playing>,
    pub servers: Vec<ServerDoc>,
    pub playtime: Option<PlaytimeView>,
    pub friends: FriendList,
    pub announcement: Option<Announcement>,
    pub settings: SyncedSettings,
    pub local: LocalSettings,
    /// A rejoin counting down (after a crash or lost connection).
    pub reconnect: Option<Rejoin>,
    /// Full servers watched for a free slot.
    pub queue: Vec<QueueWatch>,
    /// A newer FClient (shown with a link to its release page).
    pub update: Option<fclient_core::update::Update>,
    pub overlay: OverlayStatus,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OverlayStatus {
    /// Windows took the overlay's shortcut (another app can already own the same keys).
    pub hotkey_ok: bool,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OfflineData {
    pub servers: usize,
    pub sessions: usize,
}

/// An automatic rejoin, shown with a countdown and a Cancel button.
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Rejoin {
    pub server_id: Uuid,
    pub server_name: String,
    pub at: DateTime<Utc>,
    pub kind: DisconnectKind,
    pub detail: Option<String>,
}

/// A full server watched for a free slot (every 20 s, for an hour at most).
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QueueWatch {
    pub address: String,
    pub name: String,
    pub since: DateTime<Utc>,
    #[serde(skip)]
    pub next_check: Instant,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncInfo {
    /// "synced", "pending" (changes waiting), "syncing", "offline" (retried soon), "paused" (the server refused; retried
    /// in 10 minutes, `message` says why), "local" (used without an account: nothing is synced).
    pub state: &'static str,
    pub message: Option<String>,
    pub pending: usize,
}

/// Why the last sync failed. `temporary` (offline, server busy) is retried soon; the rest waits 10 minutes.
#[derive(Clone, Debug)]
pub struct SyncProblem {
    pub message: String,
    pub temporary: bool,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FiveMInfo {
    /// Either client was found.
    pub installed: bool,
    /// The FiveM Legacy folder, if found.
    pub legacy: Option<String>,
    /// The FiveM Enhanced folder, if found.
    pub enhanced: Option<String>,
    pub running: bool,
    pub game: bool,
    /// Which client the running game is.
    pub edition: Option<Edition>,
    /// Where GTA V and GTA V Enhanced are installed.
    pub games: Games,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Playing {
    pub server_id: Option<Uuid>,
    pub server_name: Option<String>,
    pub started_at: DateTime<Utc>,
}

#[cfg(test)]
mod tests {
    use super::openable_link;

    #[test]
    fn announcement_links_only_go_to_fclients_own_pages() {
        assert_eq!(openable_link(Some("/changelog")).as_deref(), Some("https://fclient.snepcnep.nl/changelog"));
        assert_eq!(openable_link(Some("https://fclient.snepcnep.nl/faq")).as_deref(), Some("https://fclient.snepcnep.nl/faq"));
        assert_eq!(openable_link(Some("https://github.com/SnepCnep/FClient/releases")).as_deref(), Some("https://github.com/SnepCnep/FClient/releases"));
        for bad in ["//evil.example/x", "https://evil.example/", "https://fclient.snepcnep.nl.evil.example/", "file:///C:/x.exe", "ms-msdt:/id", "/\\evil", "https://fclient.snepcnep.nl/a b", "https://github.com/SnepCnep/../attacker/repo", "https://github.com/SnepCnep/%2e%2e/attacker", "https://fclient.snepcnep.nl:8443/", "https://user@fclient.snepcnep.nl/"] {
            assert_eq!(openable_link(Some(bad)), None, "{bad}");
        }
        assert_eq!(openable_link(None), None);
    }
}
