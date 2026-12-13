//! The Mods page: mod files one by one, NaturalVision Evolved and ReShade, for FiveM Legacy. Every change needs FiveM
//! closed, mods switched on (the Packs page switch) and leaves a graphics pack's own files to the Packs page.

use crate::state::Shared;
use fclient_core::fivem::process;
use fclient_core::mods::{self, Connected, Installed, ModItem, Nve, ReShade, ReShadeInstalled};
use fclient_core::packs::{self, Installer};
use serde::Serialize;
use std::collections::BTreeSet;
use std::path::PathBuf;
use tauri::State;

type Result<T> = std::result::Result<T, String>;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModView {
    #[serde(flatten)]
    pub item: ModItem,
    /// The graphics pack it came with: managed on the Packs page.
    pub pack: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModsState {
    /// FiveM Legacy's FiveM.app folder.
    pub app_folder: Option<PathBuf>,
    /// Only FiveM Enhanced is installed (it loads no mods while it's in early access).
    pub enhanced_only: bool,
    pub fivem_running: bool,
    /// Mods aren't switched off on the Packs page.
    pub mods_on: bool,
    pub items: Vec<ModView>,
    pub nve: Nve,
    pub reshade: ReShade,
    /// ReShade came with this graphics pack: managed on the Packs page.
    pub reshade_pack: Option<String>,
}

/// What the commands need, copied out so the lock isn't held during file work.
struct Target {
    app: PathBuf,
    backups: PathBuf,
    /// The applied graphics pack: its name and the mod ids its files fall under.
    pack: Option<(String, BTreeSet<String>)>,
}

fn target(shared: &Shared) -> Result<Target> {
    let inner = shared.lock();
    let Some(legacy) = &inner.installs.legacy else {
        return Err(if inner.installs.enhanced.is_some() {
            "Mods need FiveM Legacy: FiveM Enhanced can't load mods while it's in early access.".into()
        } else {
            "FiveM wasn't found. Choose its folder in Settings.".into()
        });
    };
    let app = legacy.app_folder();
    let pack = Installer::new(&app, &inner.data_dir).applied().map(|a| (a.name, mods::pack_ids(&a.written)));
    Ok(Target { app, backups: inner.data_dir.join("backups"), pack })
}

/// Like `target`, for changes: FiveM closed and mods switched on.
fn target_for_change(shared: &Shared) -> Result<Target> {
    let t = target(shared)?;
    if process::state().running {
        return Err("Close FiveM first: mods can only change while it's closed.".into());
    }
    if !packs::mods_enabled(&t.app) {
        return Err("All mods are switched off. Switch them on on the Graphics packs page first.".into());
    }
    Ok(t)
}

impl Target {
    fn pack_of(&self, id: &str) -> Option<&str> {
        self.pack.as_ref().filter(|(_, ids)| ids.contains(id)).map(|(name, _)| name.as_str())
    }

    fn not_from_pack(&self, id: &str) -> Result<()> {
        match self.pack_of(id) {
            Some(name) => Err(format!("This came with the graphics pack \"{name}\". Change it on the Graphics packs page.")),
            None => Ok(()),
        }
    }
}

async fn blocking<T: Send + 'static>(work: impl FnOnce() -> Result<T> + Send + 'static) -> Result<T> {
    tauri::async_runtime::spawn_blocking(work).await.map_err(|e| e.to_string())?
}

fn err(e: impl ToString) -> String {
    e.to_string()
}

#[tauri::command]
pub async fn mods_state(shared: State<'_, Shared>) -> Result<ModsState> {
    let (enhanced_only, running) = {
        let inner = shared.lock();
        (inner.installs.legacy.is_none() && inner.installs.enhanced.is_some(), inner.fivem.running)
    };
    let target = target(&shared).ok();
    let Some(t) = target else {
        return Ok(ModsState { enhanced_only, fivem_running: running, mods_on: true, ..Default::default() });
    };
    blocking(move || {
        let items: Vec<ModItem> = mods::list(&t.app);
        let reshade_pack = t.pack_of("plugins/dxgi.dll").map(String::from);
        Ok(ModsState {
            mods_on: packs::mods_enabled(&t.app),
            nve: mods::nve(&items),
            reshade: mods::reshade(&t.app),
            items: items.into_iter().map(|item| ModView { pack: t.pack_of(&item.id).map(String::from), item }).collect(),
            reshade_pack,
            enhanced_only,
            fivem_running: running,
            app_folder: Some(t.app),
        })
    })
    .await
}

#[tauri::command]
pub async fn mod_set_enabled(shared: State<'_, Shared>, id: String, enabled: bool) -> Result<()> {
    let t = target_for_change(&shared)?;
    t.not_from_pack(&id)?;
    blocking(move || mods::set_enabled(&t.app, &id, enabled).map_err(err)).await
}

/// Moves a mod to FClient's backups; returns that folder.
#[tauri::command]
pub async fn mod_remove(shared: State<'_, Shared>, id: String) -> Result<PathBuf> {
    let t = target_for_change(&shared)?;
    t.not_from_pack(&id)?;
    blocking(move || mods::remove(&t.app, &id, &t.backups).map_err(err)).await
}

/// Installs a mod from a .rpf, .zip or folder the player chose (NVE included: FClient never downloads it).
#[tauri::command]
pub async fn mod_install(shared: State<'_, Shared>, path: PathBuf) -> Result<Installed> {
    let t = target_for_change(&shared)?;
    blocking(move || mods::install(&t.app, &path, &t.backups).map_err(err)).await
}

/// Turns NVE on or off as a whole; returns how many parts moved.
#[tauri::command]
pub async fn nve_set_enabled(shared: State<'_, Shared>, enabled: bool) -> Result<usize> {
    let t = target_for_change(&shared)?;
    blocking(move || {
        let leave = t.pack.as_ref().map(|(_, ids)| ids.clone()).unwrap_or_default();
        mods::set_nve_enabled(&t.app, enabled, &leave).map_err(err)
    })
    .await
}

fn reshade_not_from_pack(t: &Target) -> Result<()> {
    t.not_from_pack("plugins/dxgi.dll")
}

/// Installs or updates ReShade (its setup .exe, ReShade64.dll, a .zip or folder) or adds shaders, then connects it.
#[tauri::command]
pub async fn reshade_install(shared: State<'_, Shared>, path: PathBuf) -> Result<(ReShadeInstalled, Option<Connected>)> {
    let t = target_for_change(&shared)?;
    reshade_not_from_pack(&t)?;
    blocking(move || {
        let installed = mods::install_reshade(&t.app, &path, &t.backups).map_err(err)?;
        // New shaders or presets: point ReShade.ini at them straight away.
        let connected = mods::connect(&t.app, None, &t.backups).ok();
        Ok((installed, connected))
    })
    .await
}

#[tauri::command]
pub async fn reshade_set_enabled(shared: State<'_, Shared>, enabled: bool) -> Result<()> {
    let t = target_for_change(&shared)?;
    reshade_not_from_pack(&t)?;
    blocking(move || mods::set_reshade_enabled(&t.app, enabled).map_err(err)).await
}

/// The auto connector: points ReShade.ini at every shader folder and at `preset` (or the best one).
#[tauri::command]
pub async fn reshade_connect(shared: State<'_, Shared>, preset: Option<String>) -> Result<Connected> {
    let t = target_for_change(&shared)?;
    blocking(move || mods::connect(&t.app, preset.as_deref(), &t.backups).map_err(err)).await
}

/// Moves ReShade to FClient's backups (presets stay); returns that folder.
#[tauri::command]
pub async fn reshade_remove(shared: State<'_, Shared>) -> Result<PathBuf> {
    let t = target_for_change(&shared)?;
    reshade_not_from_pack(&t)?;
    blocking(move || mods::remove_reshade(&t.app, &t.backups).map_err(err)).await
}
