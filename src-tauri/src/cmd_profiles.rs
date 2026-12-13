//! Settings profiles, graphics presets and FiveM's update channel. Every write needs FiveM closed.

use crate::state::Shared;
use fclient_core::fivem::Edition;
use fclient_core::profiles::{self, Preset, Profile, Targets};
use fclient_core::store::data_dir;
use serde::Serialize;
use std::path::PathBuf;
use tauri::State;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfilesState {
    pub profiles: Vec<Profile>,
    /// Item ids present on this PC.
    pub available: Vec<String>,
    pub preset: Option<Preset>,
    pub channel: Option<String>,
    pub fivem_found: bool,
    pub fivem_running: bool,
}

/// What the commands need from the shared state, copied so the lock isn't held during file work.
struct Pick {
    targets: Option<Targets>,
    running: bool,
    /// Why `targets` is None.
    why: &'static str,
}

const NOT_FOUND: &str = "FiveM wasn't found on this PC.";
const OWN_SETTINGS: &str = "FiveM Enhanced keeps its settings in its own place, so profiles and presets only work with FiveM Legacy for now.";

fn pick(shared: &Shared, edition: Option<Edition>) -> Pick {
    let inner = shared.lock();
    let install = edition.and_then(|e| inner.installs.get(e)).or_else(|| inner.installs.preferred());
    let why = if install.is_some() { OWN_SETTINGS } else { NOT_FOUND };
    Pick { targets: install.and_then(Targets::for_install), running: inner.fivem.running, why }
}

/// Like `pick`, for commands that write FiveM's files: FiveM must be closed and an install found.
fn pick_for_write(shared: &Shared, edition: Option<Edition>) -> Result<Targets, String> {
    let p = pick(shared, edition);
    if p.running {
        return Err("Close FiveM first: it reads these files when it starts.".into());
    }
    p.targets.ok_or_else(|| p.why.to_string())
}

async fn blocking<T: Send + 'static>(work: impl FnOnce() -> Result<T, String> + Send + 'static) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(work).await.map_err(|e| e.to_string())?
}

fn profiles_dir() -> PathBuf {
    data_dir().join("profiles")
}

fn backups_dir() -> PathBuf {
    data_dir().join("backups")
}

#[tauri::command]
pub fn profiles_state(shared: State<'_, Shared>, edition: Option<Edition>) -> ProfilesState {
    let p = pick(&shared, edition);
    let targets = p.targets.as_ref();
    ProfilesState {
        profiles: profiles::list(&profiles_dir()),
        available: targets.map(profiles::available).unwrap_or_default(),
        preset: targets.and_then(profiles::current_preset),
        channel: targets.and_then(profiles::channel),
        fivem_found: targets.is_some(),
        fivem_running: p.running,
    }
}

#[tauri::command]
pub async fn profile_save(shared: State<'_, Shared>, edition: Option<Edition>, name: String, notes: String, items: Vec<String>) -> Result<Profile, String> {
    let p = pick(&shared, edition);
    let targets = p.targets.ok_or(p.why)?;
    blocking(move || profiles::save(&profiles_dir(), &targets, &name, &notes, &items)).await
}

/// Returns the backup folder.
#[tauri::command]
pub async fn profile_apply(shared: State<'_, Shared>, edition: Option<Edition>, id: String) -> Result<PathBuf, String> {
    let targets = pick_for_write(&shared, edition)?;
    blocking(move || profiles::apply(&profiles_dir(), &targets, &id, &backups_dir())).await
}

#[tauri::command]
pub fn profile_delete(id: String) -> Result<(), String> {
    profiles::delete(&profiles_dir(), &id)
}

#[tauri::command]
pub async fn profile_export(id: String, path: PathBuf) -> Result<(), String> {
    crate::commands::export_target(&path)?;
    blocking(move || profiles::export_zip(&profiles_dir(), &id, &path)).await
}

#[tauri::command]
pub async fn profile_import(path: PathBuf) -> Result<Profile, String> {
    blocking(move || profiles::import_zip(&profiles_dir(), &path)).await
}

/// Returns the backup folder.
#[tauri::command]
pub async fn graphics_preset(shared: State<'_, Shared>, edition: Option<Edition>, preset: Preset) -> Result<PathBuf, String> {
    let targets = pick_for_write(&shared, edition)?;
    blocking(move || profiles::apply_preset(&targets, preset, &backups_dir())).await
}

/// Returns the backup folder.
#[tauri::command]
pub async fn set_update_channel(shared: State<'_, Shared>, edition: Option<Edition>, channel: String) -> Result<PathBuf, String> {
    let targets = pick_for_write(&shared, edition)?;
    blocking(move || profiles::set_channel(&targets, &channel, &backups_dir())).await
}
