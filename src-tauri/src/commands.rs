//! What the UI can ask for. Every command returns plain data or an error message the UI shows as it is.

use crate::engine;
use crate::state::{Shared, Snapshot};
use chrono::Utc;
use fclient_core::api::{DiscordPoll, FriendRequestResult};
use fclient_core::cfx::{self, ModPolicy, ServerStatus};
use fclient_core::drives::on_this_pc;
use fclient_core::fivem::{self, gta, process, Edition};
use fclient_core::loopback::{self, Loopback};
use fclient_core::packs::{self, Installer, Library, Manifest, Pack};
use fclient_core::protocol::Reason;
use fclient_core::settings::{LocalSettings, SyncedSettings};
use serde::Serialize;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager, State};
use tauri_plugin_autostart::ManagerExt;
use uuid::Uuid;

type Result<T> = std::result::Result<T, String>;

const STATUS_TTL: Duration = Duration::from_secs(60);

/// Where an export may be saved: a .zip on this PC (the save dialog's choice).
pub(crate) fn export_target(path: &Path) -> Result<()> {
    let zip = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("zip"));
    if zip && on_this_pc(path) {
        Ok(())
    } else {
        Err("Save it as a .zip on one of this PC's drives.".into())
    }
}

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

#[tauri::command]
pub fn get_state(shared: State<Shared>) -> Snapshot {
    shared.lock().snapshot()
}

/// The UI reports whether the window is visible (it polls friends only then). Only the main window counts.
#[tauri::command]
pub fn set_window_visible(app: AppHandle, window: tauri::WebviewWindow, shared: State<Shared>, visible: bool) {
    if window.label() != "main" {
        return;
    }
    let mut inner = shared.lock();
    if visible && !inner.window_visible {
        inner.scheduler.trigger(Reason::Open, Instant::now());
    }
    inner.window_visible = visible;
    drop(inner);
    engine::emit(&app);
}

// ---------- account ----------

#[tauri::command]
pub async fn login(app: AppHandle, shared: State<'_, Shared>, username: String, password: String, bring_offline: Option<bool>) -> Result<Snapshot> {
    let result = shared.api.login(username.trim(), &password).await.map_err(err)?;
    engine::sign_in(&app, result.token, result.user, bring_offline.unwrap_or(false));
    engine::emit(&app);
    Ok(shared.lock().snapshot())
}

#[tauri::command]
pub async fn register(app: AppHandle, shared: State<'_, Shared>, username: String, password: String, bring_offline: Option<bool>) -> Result<Snapshot> {
    let result = shared.api.register(username.trim(), &password).await.map_err(err)?;
    engine::sign_in(&app, result.token, result.user, bring_offline.unwrap_or(false));
    engine::emit(&app);
    Ok(shared.lock().snapshot())
}

/// Opens Discord in the browser and waits (up to 5 minutes) until the sign-in finished there.
#[tauri::command]
pub async fn login_discord(app: AppHandle, shared: State<'_, Shared>, bring_offline: Option<bool>) -> Result<Snapshot> {
    const TOO_LONG: &str = "The Discord sign-in took too long. Try again.";
    let loopback = Loopback::bind().await.map_err(err)?;
    let start = shared.api.discord_start(loopback.port).await.map_err(err)?;
    // Only Discord's own page is opened: never another address or program, whatever the server sent.
    if !loopback::is_discord_authorize_url(&start.url) {
        return Err("The server sent a sign-in address that isn't Discord's, so FClient didn't open it.".into());
    }
    tauri_plugin_opener::open_url(&start.url, None::<&str>).map_err(err)?;

    // Wait for the browser to come back with the one-time code; meanwhile ask the backend now and then, which says
    // when the sign-in failed or was cancelled.
    let wait = tokio::time::timeout(Duration::from_secs(300), async {
        let came_back = loopback.wait(&start.state);
        tokio::pin!(came_back);
        let mut ask = tokio::time::interval(Duration::from_secs(3));
        loop {
            tokio::select! {
                callback = &mut came_back => return callback.map_err(err),
                _ = ask.tick() => match shared.api.discord_poll(&start, None).await {
                    Ok(_) => {}
                    Err(e) if e.is_temporary() => {}
                    Err(e) => return Err(err(e)),
                },
            }
        }
    });
    let code = match wait.await.map_err(|_| TOO_LONG.to_string())?? {
        loopback::Callback::Code(code) => code,
        loopback::Callback::Failed => {
            return Err(match shared.api.discord_poll(&start, None).await {
                Err(e) => err(e),
                Ok(_) => "The Discord sign-in didn't finish. Try again.".into(),
            });
        }
    };
    match shared.api.discord_poll(&start, Some(&code)).await.map_err(err)? {
        DiscordPoll::Done(result) => {
            engine::sign_in(&app, result.token, result.user, bring_offline.unwrap_or(false));
            engine::emit(&app);
            // Back from the browser: FClient in front, over the tab that says so (and closes itself when it may).
            show_window(&app);
            Ok(shared.lock().snapshot())
        }
        DiscordPoll::Pending => Err("The Discord sign-in didn't finish. Try again.".into()),
    }
}

/// Uses FClient without an account: servers, playtime and settings stay on this PC.
#[tauri::command]
pub fn use_offline(app: AppHandle, shared: State<Shared>) -> Snapshot {
    engine::use_offline(&app);
    engine::emit(&app);
    shared.lock().snapshot()
}

/// Back to the sign-in screen from using FClient without an account (nothing is lost).
#[tauri::command]
pub fn leave_offline(app: AppHandle, shared: State<Shared>) -> Snapshot {
    engine::leave_offline(&app);
    engine::emit(&app);
    shared.lock().snapshot()
}

#[tauri::command]
pub async fn logout(app: AppHandle) -> Result<()> {
    engine::sign_out(&app).await;
    Ok(())
}

#[tauri::command]
pub fn dismiss_notice(app: AppHandle, shared: State<Shared>) {
    shared.lock().notice = None;
    engine::emit(&app);
}

// ---------- FiveM ----------

/// Starts FiveM: the client asked for, else Legacy (or Enhanced when it's the only one).
#[tauri::command]
pub fn launch_fivem(shared: State<Shared>, edition: Option<Edition>) -> Result<()> {
    let install = {
        let inner = shared.lock();
        match edition {
            Some(e) => inner.installs.get(e).cloned().ok_or_else(|| format!("{} wasn't found. Choose its folder in Settings.", e.label()))?,
            None => inner.installs.preferred().cloned().ok_or("FiveM wasn't found. Choose its folder in Settings.")?,
        }
    };
    fivem::launch(&install).map_err(err)
}

/// Looks for FiveM and GTA V again (Settings → "Search again").
#[tauri::command]
pub async fn search_folders(app: AppHandle) -> Result<Snapshot> {
    let handle = app.clone();
    tauri::async_runtime::spawn_blocking(move || engine::redetect(&handle)).await.map_err(err)?;
    engine::emit(&app);
    Ok(app.state::<Shared>().lock().snapshot())
}

/// Joins a saved server: closes FiveM first when it runs (FiveM can't switch from a link), applies the server's
/// graphics pack while it's closed, then opens FiveM's own join link.
#[tauri::command]
pub async fn join(app: AppHandle, server_id: Uuid) -> Result<()> {
    join_server(&app, server_id, true).await
}

/// The join itself. `may_close`: a join the user asked for may close a running FiveM (when they turned that on);
/// an automatic rejoin never does, it only opens the link.
pub async fn join_server(app: &AppHandle, server_id: Uuid, may_close: bool) -> Result<()> {
    let shared = app.state::<Shared>();
    // Legacy and Enhanced servers don't mix: which one this is comes from the saved server, else the Cfx.re list
    // (asked now when it hasn't been yet, e.g. a server just saved from Browse).
    let (address, known) = {
        let inner = shared.lock();
        let server = inner.server(server_id).ok_or("That server isn't in your list.")?;
        let listed = inner.statuses.get(&server.address).and_then(|(_, status)| status.edition);
        (server.address, server.edition.or(listed))
    };
    let edition = match known {
        Some(edition) => Some(edition),
        None if fclient_core::address::join_code_of(&address).is_some() => cfx::status(&shared.http, &address).await.edition,
        None => None,
    };
    let (scheme, restart) = {
        let mut inner = shared.lock();
        if let Some(edition) = edition {
            if learn_edition(&mut inner, &address, edition) {
                inner.save_account();
                inner.scheduler.trigger(Reason::Change, Instant::now());
            }
        }
        let wanted = edition.unwrap_or_else(|| inner.installs.edition_of(None));
        if edition.is_some() && inner.installs.get(wanted).is_none() {
            return Err(format!("This server runs on {}, which wasn't found on this PC. Install it, or choose its folder in Settings.", wanted.label()));
        }
        // Each client opens its own link (fivem:// or cfx://).
        let scheme = inner.installs.link_scheme(wanted).ok_or_else(|| match wanted {
            Edition::Legacy => "This server runs on FiveM Legacy, but join links open FiveM Enhanced on this PC. Start FiveM Legacy and join from its server list.".to_string(),
            Edition::Enhanced => "FiveM Enhanced's join links aren't set up on this PC yet. Start FiveM Enhanced once, then try again.".to_string(),
        })?;
        (scheme, may_close && inner.local.restart_on_join && inner.fivem.running)
    };
    if restart {
        tauri::async_runtime::spawn_blocking(process::close_all).await.map_err(err)?;
        let until = Instant::now() + Duration::from_secs(15);
        while process::state().running && Instant::now() < until {
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
    }
    apply_server_pack(&shared, server_id);
    apply_server_profile(&shared, server_id);
    {
        let mut inner = shared.lock();
        let events = inner.tracker.expect_join(server_id, Utc::now());
        inner.apply_tracker_events(events);
        inner.reconnect = None;
    }
    fivem::join(&address, scheme).map_err(err)?;
    engine::emit(app);
    Ok(())
}

/// Saves the edition the Cfx.re list gives a saved server: it's what the server runs, so it wins over a guess or an
/// old choice. True when something changed (the caller saves).
fn learn_edition(inner: &mut crate::state::Inner, address: &str, edition: Edition) -> bool {
    let Some(account) = inner.account_mut() else { return false };
    let Some(server) = account.servers.iter().find(|s| s.address == address && s.edition != Some(edition)).cloned() else { return false };
    account.put_server(fclient_core::protocol::ServerDoc { edition: Some(edition), ..server });
    true
}

/// The settings profile chosen for this server, applied only while FiveM is closed (it reads them when it starts).
fn apply_server_profile(shared: &Shared, server_id: Uuid) {
    let (wanted, targets) = {
        let inner = shared.lock();
        let Some(wanted) = inner.local.server_profiles.get(&server_id).cloned() else { return };
        let edition = edition_for(&inner, inner.account().and_then(|a| a.server(server_id)));
        let install = inner.installs.get(edition).or_else(|| inner.installs.preferred());
        (wanted, install.and_then(fclient_core::profiles::Targets::for_install))
    };
    let Some(targets) = targets else { return };
    if process::state().running {
        return;
    }
    let dir = fclient_core::store::data_dir();
    if let Err(e) = fclient_core::profiles::apply(&dir.join("profiles"), &targets, &wanted, &dir.join("backups")) {
        log::warn!("server profile not applied: {e}");
    }
}

/// The settings profile for a server (`None` = leave the settings as they are).
#[tauri::command]
pub fn set_server_profile(app: AppHandle, shared: State<Shared>, server_id: Uuid, profile_id: Option<String>) {
    let mut inner = shared.lock();
    match profile_id {
        Some(id) => inner.local.server_profiles.insert(server_id, id),
        None => inner.local.server_profiles.remove(&server_id),
    };
    inner.save_local();
    drop(inner);
    engine::emit(&app);
}

/// Watches a full server and tells you when a slot opens (checked every 20 s, for an hour at most).
#[tauri::command]
pub fn queue_watch(app: AppHandle, shared: State<Shared>, address: String, name: String) -> Result<()> {
    let address = fclient_core::address::normalize(&address).ok_or("That isn't a server address.")?.address;
    let mut inner = shared.lock();
    if !inner.queue.iter().any(|q| q.address == address) {
        inner.queue.push(crate::state::QueueWatch { address, name, since: Utc::now(), next_check: Instant::now() });
    }
    drop(inner);
    engine::emit(&app);
    Ok(())
}

#[tauri::command]
pub fn queue_unwatch(app: AppHandle, shared: State<Shared>, address: String) {
    let normalized = fclient_core::address::normalize(&address).map(|n| n.address).unwrap_or(address);
    shared.lock().queue.retain(|q| q.address != normalized);
    engine::emit(&app);
}

/// Stops a rejoin that is counting down.
#[tauri::command]
pub fn cancel_reconnect(app: AppHandle, shared: State<Shared>) {
    shared.lock().reconnect = None;
    engine::emit(&app);
}

/// The pack chosen for this server, applied only while FiveM is closed and only when it isn't on already. Skipped
/// where it can't show: Enhanced servers, and servers whose pure mode blocks every mod.
fn apply_server_pack(shared: &Shared, server_id: Uuid) {
    let inner = shared.lock();
    let (Some(wanted), Some(install)) = (inner.local.server_packs.get(&server_id).cloned(), inner.installs.legacy.clone()) else { return };
    if !policy_for(&inner, server_id).graphics_packs_work() || process::state().running {
        return;
    }
    let installer = Installer::new(install.app_folder(), &inner.data_dir);
    let library = Library::new(inner.data_dir.join("packs"));
    let current = installer.applied().map(|a| a.id);
    let result = match wanted.as_str() {
        "none" if current.is_some() => installer.restore(),
        "none" => Ok(()),
        id if current.as_deref() != Some(id) => installer.apply(&library, id).map(|_| ()),
        _ => Ok(()),
    };
    if let Err(e) = result {
        log::warn!("server pack not applied: {e}");
    }
}

/// The client a saved server is played on: what's known about it, else what this PC has.
fn edition_for(inner: &crate::state::Inner, server: Option<&fclient_core::protocol::ServerDoc>) -> Edition {
    server.and_then(|s| s.edition).unwrap_or_else(|| inner.installs.edition_of(None))
}

/// Which mods a saved server lets load, from its edition and its last known pure level.
fn policy_for(inner: &crate::state::Inner, server_id: Uuid) -> ModPolicy {
    let server = inner.account().and_then(|a| a.server(server_id));
    let pure = server.and_then(|s| inner.statuses.get(&s.address)).and_then(|(_, status)| status.pure_level);
    ModPolicy::of(pure, edition_for(inner, server))
}

/// A server's live status plus which mods it lets load (so the UI can say whether a graphics pack shows there).
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StatusView {
    #[serde(flatten)]
    status: ServerStatus,
    mod_policy: ModPolicy,
}

/// Live status for addresses (cached a minute). Cfx.re servers also tell their connect endpoints, which are stored
/// so friends on the same server under another address are recognised.
#[tauri::command]
pub async fn server_status(app: AppHandle, shared: State<'_, Shared>, addresses: Vec<String>) -> Result<HashMap<String, StatusView>> {
    let mut out = HashMap::new();
    let mut fetch = Vec::new();
    {
        let inner = shared.lock();
        for address in addresses.into_iter().take(100) {
            match inner.statuses.get(&address) {
                Some((at, status)) if at.elapsed() < STATUS_TTL => {
                    out.insert(address, status.clone());
                }
                _ => fetch.push(address),
            }
        }
    }
    let mut tasks = tokio::task::JoinSet::new();
    for address in fetch {
        let http = shared.http.clone();
        tasks.spawn(async move {
            let status = cfx::status(&http, &address).await;
            (address, status)
        });
    }
    let mut servers_changed = false;
    while let Some(Ok((address, status))) = tasks.join_next().await {
        let mut inner = shared.lock();
        if !status.endpoints.is_empty() {
            let joined = status.endpoints.join(",");
            if let Some(account) = inner.account_mut() {
                if let Some(server) = account.servers.iter().find(|s| s.address == address && s.endpoints.as_deref() != Some(joined.as_str())).cloned() {
                    account.put_server(fclient_core::protocol::ServerDoc { endpoints: Some(joined), ..server });
                    servers_changed = true;
                }
            }
        }
        if let Some(edition) = status.edition {
            servers_changed |= learn_edition(&mut inner, &address, edition);
        }
        inner.statuses.insert(address.clone(), (Instant::now(), status.clone()));
        out.insert(address, status);
    }
    if servers_changed {
        let mut inner = shared.lock();
        inner.save_account();
        inner.scheduler.trigger(Reason::Change, Instant::now());
        drop(inner);
        engine::emit(&app);
    }
    let inner = shared.lock();
    Ok(out
        .into_iter()
        .map(|(address, status)| {
            let server = inner.account().and_then(|a| a.server_by_address(&address));
            let mod_policy = status.mod_policy(edition_for(&inner, server));
            (address, StatusView { status, mod_policy })
        })
        .collect())
}

// ---------- servers ----------

#[tauri::command]
pub fn add_server(app: AppHandle, shared: State<Shared>, address: String, name: Option<String>, edition: Option<Edition>) -> Result<Uuid> {
    let mut inner = shared.lock();
    let normalized = fclient_core::address::normalize(&address).ok_or("That isn't a server address. Use a cfx.re/join link, a join code or ip:port.")?;
    let id = inner.server_for_address(&normalized.address, false, None, None).ok_or("Sign in first.")?;
    if let (Some(name), Some(account)) = (name.filter(|n| !n.trim().is_empty()), inner.account_mut()) {
        if let Some(server) = account.server(id).cloned() {
            account.put_server(fclient_core::protocol::ServerDoc { name: name.trim().chars().take(120).collect(), ..server });
        }
    }
    // From the Browse list, which knows whether the server runs Legacy or Enhanced.
    if let Some(edition) = edition {
        learn_edition(&mut inner, &normalized.address, edition);
    }
    inner.save_account();
    inner.scheduler.trigger(Reason::Change, Instant::now());
    drop(inner);
    engine::emit(&app);
    Ok(id)
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerPatch {
    name: Option<String>,
    is_pinned: Option<bool>,
    removed: Option<bool>,
}

/// Renames, pins or removes a server. Removed servers are hidden, never deleted (their playtime stays).
#[tauri::command]
pub fn update_server(app: AppHandle, shared: State<Shared>, id: Uuid, patch: ServerPatch) -> Result<()> {
    let mut inner = shared.lock();
    let account = inner.account_mut().ok_or("Sign in first.")?;
    let mut server = account.server(id).cloned().ok_or("That server isn't in your list.")?;
    if let Some(name) = patch.name.map(|n| n.trim().chars().take(120).collect::<String>()).filter(|n| !n.is_empty()) {
        server.name = name;
    }
    server.is_pinned = patch.is_pinned.unwrap_or(server.is_pinned);
    server.removed = patch.removed.unwrap_or(server.removed);
    account.put_server(server);
    inner.save_account();
    inner.scheduler.trigger(Reason::Change, Instant::now());
    drop(inner);
    engine::emit(&app);
    Ok(())
}

/// A Windows shortcut (`place`: "desktop" or "startMenu") that joins a saved server through FClient, with the server's
/// logo as its icon when it has one; without `server_id`, one that joins the server played last, named `name`.
/// Returns the shortcut's name.
#[tauri::command]
pub async fn create_shortcut(shared: State<'_, Shared>, server_id: Option<Uuid>, place: String, name: String) -> Result<String> {
    use fclient_core::shortcuts::{self, Place};
    let place = match place.as_str() {
        "desktop" => Place::Desktop,
        "startMenu" => Place::StartMenu,
        _ => return Err("Unknown place for a shortcut.".into()),
    };
    let (title, arguments, description, icon) = match server_id {
        Some(id) => {
            let (server, data_dir) = {
                let inner = shared.lock();
                let server = inner.account().and_then(|a| a.server(id)).filter(|s| !s.removed).cloned();
                (server.ok_or("That server isn't in your list.")?, inner.data_dir.clone())
            };
            let icon = server_icon(&shared.http, &data_dir, server.id, &server.address).await;
            (server.name.clone(), shortcuts::join_arguments(&server.address), format!("Join {} with FClient", server.name), icon)
        }
        None => (name, shortcuts::JOIN_LAST.to_string(), "Join the server you played last with FClient".to_string(), None),
    };
    let exe = std::env::current_exe().map_err(err)?;
    tauri::async_runtime::spawn_blocking(move || -> std::io::Result<String> {
        let folder = shortcuts::folder(place)?;
        let path = shortcuts::free_path(&folder, &title, |existing| shortcuts::is_same(existing, &exe, &arguments));
        shortcuts::create(&path, &exe, &arguments, &description, icon.as_deref())?;
        Ok(path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or(title))
    })
    .await
    .map_err(err)?
    .map_err(|e| format!("Couldn't make the shortcut: {e}"))
}

/// The server's logo from its Cfx.re listing as an .ico in FClient's data folder (None for servers without a listing
/// or logo, or a logo that isn't a small PNG or WebP: the shortcut then shows FClient's icon).
async fn server_icon(http: &fclient_core::reqwest::Client, data_dir: &Path, id: Uuid, address: &str) -> Option<PathBuf> {
    const MAX_BYTES: usize = 512 * 1024;
    fclient_core::address::join_code_of(address)?;
    // Only ever an address on Cfx.re's image host: cfx::status keeps no other.
    let url = cfx::status(http, address).await.icon_url?;
    let mut response = http.get(&url).send().await.ok()?.error_for_status().ok()?;
    let mut image = Vec::new();
    while let Some(chunk) = response.chunk().await.ok()? {
        if image.len() + chunk.len() > MAX_BYTES {
            return None;
        }
        image.extend_from_slice(&chunk);
    }
    let ico = fclient_core::shortcuts::icon_from_image(&image)?;
    let dir = data_dir.join("shortcut-icons");
    std::fs::create_dir_all(&dir).ok()?;
    let path = dir.join(format!("{id}.ico"));
    std::fs::write(&path, ico).ok()?;
    Some(path)
}

/// Says which client a server is for (FClient learns it by itself when you join from FiveM's own list).
#[tauri::command]
pub fn set_server_edition(app: AppHandle, shared: State<Shared>, id: Uuid, edition: Edition) -> Result<()> {
    let mut inner = shared.lock();
    let account = inner.account_mut().ok_or("Sign in first.")?;
    let server = account.server(id).cloned().ok_or("That server isn't in your list.")?;
    if server.edition == Some(edition) {
        return Ok(());
    }
    account.put_server(fclient_core::protocol::ServerDoc { edition: Some(edition), ..server });
    inner.save_account();
    inner.scheduler.trigger(Reason::Change, Instant::now());
    drop(inner);
    engine::emit(&app);
    Ok(())
}

// ---------- settings ----------

#[tauri::command]
pub fn set_settings(app: AppHandle, shared: State<Shared>, settings: SyncedSettings, local: LocalSettings) -> Result<()> {
    for folder in [&local.fivem_folder, &local.enhanced_folder, &local.gta_folder, &local.gta_enhanced_folder].into_iter().flatten() {
        if !on_this_pc(folder) {
            return Err(format!("{} isn't a folder on this PC. Choose one on your own drives.", folder.display()));
        }
    }
    // A picked game folder must hold the game: say so now instead of quietly searching elsewhere.
    for (picked, edition) in [(&local.gta_folder, Edition::Legacy), (&local.gta_enhanced_folder, Edition::Enhanced)] {
        if let Some(folder) = picked.as_deref().filter(|f| !gta::is_game_folder(f, edition)) {
            return Err(format!("{} isn't in {}. Choose the folder with {}.", gta::exe_name(edition), folder.display(), gta::exe_name(edition)));
        }
    }
    let mut inner = shared.lock();
    let folder_changed = inner.local.fivem_folder != local.fivem_folder
        || inner.local.enhanced_folder != local.enhanced_folder
        || inner.local.gta_folder != local.gta_folder
        || inner.local.gta_enhanced_folder != local.gta_enhanced_folder;
    let autostart_changed = inner.local.start_with_windows != local.start_with_windows;
    if inner.synced_settings() != settings {
        let account = inner.account_mut().ok_or("Sign in first.")?;
        account.set_settings(settings.to_map());
        inner.save_account();
        inner.scheduler.trigger(Reason::Change, Instant::now());
    }
    // Using FClient with or without an account isn't a setting the settings page changes.
    let offline = inner.local.offline;
    inner.local = LocalSettings { offline, overlay: local.overlay.clone().sanitized(), ..local };
    inner.save_local();
    let start_with_windows = inner.local.start_with_windows;
    drop(inner);
    crate::overlay::apply(&app);
    if folder_changed {
        engine::redetect(&app);
    }
    if autostart_changed {
        let autostart = app.autolaunch();
        let result = if start_with_windows { autostart.enable() } else { autostart.disable() };
        result.map_err(err)?;
    }
    engine::emit(&app);
    Ok(())
}

// ---------- friends (direct requests: rare user actions) ----------

async fn friends_changed(app: &AppHandle) {
    // The new friend list comes with a sync; run it now so the change shows at once.
    engine::sync(app, Reason::Change).await;
}

fn token(shared: &Shared) -> Result<String> {
    shared.lock().session.as_ref().map(|s| s.token.clone()).ok_or_else(|| "Sign in first.".into())
}

#[tauri::command]
pub async fn friend_request(app: AppHandle, shared: State<'_, Shared>, query: String) -> Result<FriendRequestResult> {
    let result = shared.api.friend_request(&token(&shared)?, query.trim()).await.map_err(err)?;
    friends_changed(&app).await;
    Ok(result)
}

#[tauri::command]
pub async fn accept_request(app: AppHandle, shared: State<'_, Shared>, id: String) -> Result<()> {
    shared.api.accept_request(&token(&shared)?, &id).await.map_err(err)?;
    friends_changed(&app).await;
    Ok(())
}

#[tauri::command]
pub async fn dismiss_request(app: AppHandle, shared: State<'_, Shared>, id: String) -> Result<()> {
    shared.api.dismiss_request(&token(&shared)?, &id).await.map_err(err)?;
    friends_changed(&app).await;
    Ok(())
}

#[tauri::command]
pub async fn remove_friend(app: AppHandle, shared: State<'_, Shared>, user_id: String) -> Result<()> {
    shared.api.remove_friend(&token(&shared)?, &user_id).await.map_err(err)?;
    friends_changed(&app).await;
    Ok(())
}

// ---------- graphics packs ----------

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PacksState {
    packs: Vec<Pack>,
    applied: Option<packs::Applied>,
    mods_enabled: bool,
    /// FiveM Legacy was found (packs go into its folder).
    fivem_found: bool,
    /// FiveM Enhanced was found. It can't load graphics mods while in early access, so packs never go there.
    enhanced_found: bool,
    /// Packs can only change while FiveM is closed.
    fivem_running: bool,
}

fn library(shared: &Shared) -> Library {
    Library::new(shared.lock().data_dir.join("packs"))
}

/// FiveM Legacy's app folder: the only client that loads graphics mods.
fn legacy_app_folder(inner: &crate::state::Inner) -> Result<PathBuf> {
    match (&inner.installs.legacy, &inner.installs.enhanced) {
        (Some(legacy), _) => Ok(legacy.app_folder()),
        (None, Some(_)) => Err("Graphics packs need FiveM Legacy: FiveM Enhanced can't load graphics mods while it's in early access.".into()),
        (None, None) => Err("FiveM wasn't found. Choose its folder in Settings.".into()),
    }
}

fn installer(shared: &Shared) -> Result<Installer> {
    let inner = shared.lock();
    Ok(Installer::new(legacy_app_folder(&inner)?, &inner.data_dir))
}

fn require_closed() -> Result<()> {
    if process::state().running {
        return Err("Close FiveM first: packs can only change while it's closed.".into());
    }
    Ok(())
}

#[tauri::command]
pub fn packs_state(shared: State<Shared>) -> PacksState {
    let installer = installer(&shared).ok();
    let (app_folder, enhanced_found, fivem_running) = {
        let inner = shared.lock();
        (legacy_app_folder(&inner).ok(), inner.installs.enhanced.is_some(), inner.fivem.running)
    };
    PacksState {
        packs: library(&shared).list(),
        applied: installer.as_ref().and_then(Installer::applied),
        mods_enabled: app_folder.as_deref().is_none_or(packs::mods_enabled),
        fivem_found: app_folder.is_some(),
        enhanced_found,
        fivem_running,
    }
}

/// Imports a pack from a .zip or folder (big packs take a while: runs off the UI thread).
#[tauri::command]
pub async fn pack_import(shared: State<'_, Shared>, path: PathBuf) -> Result<Pack> {
    let library = library(&shared);
    tauri::async_runtime::spawn_blocking(move || library.import(&path)).await.map_err(err)?.map_err(err)
}

#[tauri::command]
pub async fn pack_apply(shared: State<'_, Shared>, id: String) -> Result<()> {
    require_closed()?;
    let (library, installer) = (library(&shared), installer(&shared)?);
    tauri::async_runtime::spawn_blocking(move || installer.apply(&library, &id).map(|_| ())).await.map_err(err)?.map_err(err)
}

#[tauri::command]
pub async fn pack_restore(shared: State<'_, Shared>) -> Result<()> {
    require_closed()?;
    let installer = installer(&shared)?;
    tauri::async_runtime::spawn_blocking(move || installer.restore()).await.map_err(err)?.map_err(err)
}

#[tauri::command]
pub fn pack_remove(shared: State<Shared>, id: String) -> Result<()> {
    if installer(&shared).ok().and_then(|i| i.applied()).is_some_and(|a| a.id == id) {
        return Err("This pack is on. Take it off first.".into());
    }
    library(&shared).remove(&id).map_err(err)
}

#[tauri::command]
pub async fn pack_export(shared: State<'_, Shared>, id: String, path: PathBuf) -> Result<()> {
    export_target(&path)?;
    let library = library(&shared);
    tauri::async_runtime::spawn_blocking(move || library.export(&id, &path)).await.map_err(err)?.map_err(err)
}

/// Makes a pack of the mods installed by hand, so they can be switched and shared like any other pack.
#[tauri::command]
pub async fn pack_capture(shared: State<'_, Shared>, name: String, author: String, description: String) -> Result<Pack> {
    let app_folder = legacy_app_folder(&shared.lock())?;
    let library = library(&shared);
    let manifest = Manifest { format: 1, name, version: "1.0".into(), author, description, preview: None };
    tauri::async_runtime::spawn_blocking(move || library.capture(&app_folder, manifest)).await.map_err(err)?.map_err(err)
}

#[tauri::command]
pub fn set_mods_enabled(shared: State<Shared>, enabled: bool) -> Result<()> {
    require_closed()?;
    let app_folder = legacy_app_folder(&shared.lock())?;
    packs::set_mods_enabled(&app_folder, enabled).map_err(err)
}

/// The pack for a server (`None` = no preference, "none" = always without a pack).
#[tauri::command]
pub fn set_server_pack(app: AppHandle, shared: State<Shared>, server_id: Uuid, pack_id: Option<String>) {
    let mut inner = shared.lock();
    match pack_id {
        Some(id) => inner.local.server_packs.insert(server_id, id),
        None => inner.local.server_packs.remove(&server_id),
    };
    inner.save_local();
    drop(inner);
    engine::emit(&app);
}

/// The pack's preview picture as a data URL (the webview can't read files from the library directly).
#[tauri::command]
pub fn pack_preview(shared: State<Shared>, id: String) -> Option<String> {
    let pack = library(&shared).get(&id)?;
    let path = pack.preview_path?;
    let bytes = std::fs::read(&path).ok()?;
    if bytes.len() > 4 * 1024 * 1024 {
        return None;
    }
    let mime = match path.extension()?.to_str()?.to_ascii_lowercase().as_str() {
        "png" => "image/png",
        "webp" => "image/webp",
        _ => "image/jpeg",
    };
    Some(format!("data:{mime};base64,{}", base64(&bytes)))
}

fn base64(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = (u32::from(chunk[0]) << 16) | (u32::from(*chunk.get(1).unwrap_or(&0)) << 8) | u32::from(*chunk.get(2).unwrap_or(&0));
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(ALPHABET[((n >> (18 - 6 * i)) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// What the overlay's windows show besides the snapshot (they also get it as the "overlay" event).
#[tauri::command]
pub fn overlay_view(shared: State<Shared>) -> crate::overlay::View {
    crate::overlay::view(&shared.lock())
}

/// An overlay window's content size (logical pixels): the window gets that size, and shows if it should.
#[tauri::command]
pub async fn overlay_fit(app: AppHandle, window: tauri::WebviewWindow, width: f64, height: f64) {
    crate::overlay::fit(&app, window.label(), width, height);
}

/// Closes the overlay's panel and gives focus back to the game (Esc, the close button, after Join).
#[tauri::command]
pub async fn overlay_close_panel(app: AppHandle) {
    crate::overlay::close_panel(&app, true);
}

/// The panel's "Open FClient".
#[tauri::command]
pub async fn overlay_open_app(app: AppHandle) {
    crate::overlay::close_panel(&app, false);
    show_window(&app);
}

/// Shows the widget so it can be dragged into place (the settings' and the panel's "Move widget").
#[tauri::command]
pub async fn overlay_move_widget(app: AppHandle) {
    crate::overlay::close_panel(&app, false);
    crate::overlay::move_widget(&app);
}

/// The widget's "Done": remembers where it is.
#[tauri::command]
pub async fn overlay_move_done(app: AppHandle) {
    crate::overlay::move_done(&app);
}

#[tauri::command]
pub async fn overlay_reset_positions(app: AppHandle) {
    crate::overlay::reset_positions(&app);
}

/// A test notification from the settings, in the language the window shows.
#[tauri::command]
pub async fn overlay_test_toast(app: AppHandle, title: String, body: String) {
    let cut = |text: String, max: usize| text.chars().take(max).collect::<String>();
    crate::overlay::test_toast(&app, cut(title, 120), cut(body, 300));
}

/// A notification over the game was clicked away.
#[tauri::command]
pub async fn overlay_dismiss_toast(app: AppHandle) {
    crate::overlay::dismiss_toast(&app);
}

/// Quits the app (tray "Quit" and the UI's menu).
#[tauri::command]
pub async fn quit(app: AppHandle) {
    engine::quit(&app).await;
}

/// Shows the window (from the tray or a second start).
pub fn show_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
        return;
    }
    let built = tauri::WebviewWindowBuilder::new(app, "main", tauri::WebviewUrl::App("index.html".into()))
        .title("FClient")
        .inner_size(1200.0, 780.0)
        .min_inner_size(980.0, 640.0)
        .decorations(false)
        .shadow(true)
        .center()
        .build();
    if let Err(e) = built {
        log::error!("could not open the window: {e}");
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn base64_matches_the_standard() {
        assert_eq!(super::base64(b""), "");
        assert_eq!(super::base64(b"f"), "Zg==");
        assert_eq!(super::base64(b"fo"), "Zm8=");
        assert_eq!(super::base64(b"foo"), "Zm9v");
        assert_eq!(super::base64(b"foobar"), "Zm9vYmFy");
    }

    #[cfg(windows)]
    #[test]
    fn exports_are_zips_on_this_pc() {
        use std::path::Path;
        assert!(super::export_target(Path::new(r"C:\Users\me\Desktop\pack.ZIP")).is_ok());
        assert!(super::export_target(Path::new(r"C:\Users\me\Desktop\pack.exe")).is_err());
        assert!(super::export_target(Path::new(r"\\server\share\pack.zip")).is_err());
    }
}
