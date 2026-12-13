//! The Tools page: cache cleaner, crash helper, disk usage, opening FiveM's folders.

use crate::state::Shared;
use fclient_core::fivem::Edition;
use fclient_core::maintenance::{self, CacheFolder, CleanResult, CrashReport, Usage};
use std::path::{Path, PathBuf};
use tauri::State;

/// The `FiveM.app` folder of the chosen edition (or the preferred install).
fn app_folder(shared: &Shared, edition: Option<Edition>) -> Result<PathBuf, String> {
    let inner = shared.lock();
    edition
        .and_then(|e| inner.installs.get(e))
        .or_else(|| inner.installs.preferred())
        .map(|install| install.app_folder())
        .ok_or_else(|| "FiveM wasn't found on this PC.".to_string())
}

async fn blocking<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(work).await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn tools_cache(shared: State<'_, Shared>, edition: Option<Edition>) -> Result<Vec<CacheFolder>, String> {
    let app = app_folder(&shared, edition)?;
    blocking(move || maintenance::cache_folders(&app)).await
}

#[tauri::command]
pub async fn tools_clean(shared: State<'_, Shared>, edition: Option<Edition>, ids: Vec<String>) -> Result<CleanResult, String> {
    if shared.lock().fivem.running {
        return Err("Close FiveM first: it's using these files.".into());
    }
    let app = app_folder(&shared, edition)?;
    blocking(move || maintenance::clean(&app, &ids)).await
}

#[tauri::command]
pub async fn tools_crashes(shared: State<'_, Shared>, edition: Option<Edition>) -> Result<CrashReport, String> {
    let app = app_folder(&shared, edition)?;
    blocking(move || maintenance::crashes(&app, chrono::Utc::now())).await
}

#[tauri::command]
pub async fn tools_disk(shared: State<'_, Shared>, edition: Option<Edition>) -> Result<Vec<Usage>, String> {
    let app = app_folder(&shared, edition)?;
    blocking(move || maintenance::disk_usage(&app, &fclient_core::store::data_dir())).await
}

/// Opens a folder in Explorer: only an existing folder inside a FiveM install, a GTA V folder or FClient's data folder.
#[tauri::command]
pub fn open_folder(shared: State<'_, Shared>, path: PathBuf) -> Result<(), String> {
    const REFUSED: &str = "That folder can't be opened from here.";
    let mut allowed = vec![fclient_core::store::data_dir()];
    {
        let inner = shared.lock();
        allowed.extend([inner.installs.legacy.as_ref(), inner.installs.enhanced.as_ref()].into_iter().flatten().flat_map(|i| i.roots()));
        allowed.extend([inner.games.legacy.as_ref(), inner.games.enhanced.as_ref()].into_iter().flatten().map(|g| g.path.clone()));
    }
    if !path.is_dir() {
        return Err(REFUSED.into());
    }
    let canonical = path.canonicalize().map_err(|_| REFUSED.to_string())?;
    let inside = |root: &Path| root.canonicalize().is_ok_and(|root| canonical.starts_with(root));
    if !allowed.iter().any(|root| inside(root)) {
        return Err(REFUSED.into());
    }
    tauri_plugin_opener::open_path(canonical, None::<&str>).map_err(|e| e.to_string())
}
