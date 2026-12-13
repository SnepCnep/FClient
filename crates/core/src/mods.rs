//! Mods one by one, for FiveM Legacy (FiveM Enhanced loads no graphics mods while it's in early access):
//!
//! - **Mod files**: each top-level file or folder in `FiveM.app\mods` (game files) and `FiveM.app\plugins`. Turning one
//!   off moves it to `FiveM.app\fclient-off\<mods|plugins>\…`, where FiveM doesn't look (the same drive, so it's a
//!   rename); removing one moves it to FClient's backups. Nothing is deleted.
//! - **NaturalVision Evolved**: recognised by its file names. Installed from the player's own download (NVE is paid, so
//!   FClient never downloads it), with every file it replaces backed up first.
//! - **ReShade**: `plugins\dxgi.dll`, where FiveM loads it from. Turning it off renames only that dll. [`connect`]
//!   writes `ReShade.ini` so ReShade finds every shader and texture folder in `plugins` and the chosen preset, and says
//!   which effects the preset uses that aren't there.
//!
//! Only files are read and moved, and only while FiveM is closed (the caller checks).

use crate::packs::{self, PackError};
use chrono::Utc;
use regex::Regex;
use serde::Serialize;
use std::collections::BTreeSet;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::LazyLock;

/// Where turned-off mods wait, inside FiveM.app (FiveM only reads `mods` and `plugins`).
pub const OFF_DIR: &str = "fclient-off";
const ROOTS: [&str; 2] = ["mods", "plugins"];
/// Folders a mod download may bring, laid out like FiveM.app.
const INSTALL_ROOTS: [&str; 3] = ["mods", "plugins", "citizen"];
const RESHADE_DLL: &str = "dxgi.dll";
const RESHADE_OFF: &str = "dxgi.dll.off";
const RESHADE_INI: &str = "ReShade.ini";
const RESHADE_LOG: &str = "ReShade.log";
const SHADERS_DIR: &str = "reshade-shaders";
/// What a ReShade download may put in `reshade-shaders`.
const SHADER_FILES: [&str; 9] = ["fx", "fxh", "png", "jpg", "jpeg", "dds", "bmp", "tga", "txt"];
const MAX_DLL: u64 = 64 * 1024 * 1024;
const MAX_RESHADE_BYTES: u64 = 1024 * 1024 * 1024;
/// One shader or texture: each is read into memory before it is written.
const MAX_SHADER_FILE: u64 = 64 * 1024 * 1024;
const MAX_PRESET: u64 = 1024 * 1024;
/// How deep and how much of `plugins` the ReShade scan reads.
const SCAN_DEPTH: usize = 8;
const SCAN_ENTRIES: usize = 50_000;

static NVE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)(^|[^a-z])nve([^a-z]|$)|naturalvision").unwrap());
static LOG_VERSION: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"ReShade version '([0-9][0-9.]*)'").unwrap());

#[derive(Debug, thiserror::Error)]
pub enum ModError {
    #[error("{0}")]
    Io(#[from] io::Error),
    #[error(transparent)]
    Pack(#[from] PackError),
    #[error("That mod wasn't found. It may have been moved or removed.")]
    NotFound,
    #[error("\"{0}\" is there twice (on and off). Remove one of them first.")]
    Both(String),
    #[error("{0}")]
    Message(String),
}

fn message(text: &str) -> ModError {
    ModError::Message(text.to_string())
}

/// Names used by NVE's FiveM files ("NVE", "NaturalVision"), not words that merely contain "nve".
pub fn is_nve(path: &str) -> bool {
    NVE.is_match(path)
}

// ---------- mod files ----------

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModItem {
    /// `mods/<name>` or `plugins/<name>`: its place while it's on, and its id.
    pub id: String,
    pub root: &'static str,
    pub name: String,
    pub enabled: bool,
    pub folder: bool,
    pub files: u64,
    pub bytes: u64,
    /// Part of NaturalVision Evolved (by its file names).
    pub nve: bool,
}

/// ReShade's own files in `plugins` (its dll, settings, log, shaders and presets): managed on the ReShade card.
fn is_reshade_part(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    matches!(lower.as_str(), "dxgi.dll" | "dxgi.dll.off" | "reshade-shaders")
        || lower.starts_with("reshade")
        || lower.ends_with(".ini")
        || lower.ends_with(".log")
}

/// Every mod in `mods` and `plugins`, on and off (ReShade's own files excepted).
pub fn list(app: &Path) -> Vec<ModItem> {
    let mut items = Vec::new();
    for root in ROOTS {
        for (dir, enabled) in [(app.join(root), true), (app.join(OFF_DIR).join(root), false)] {
            let Ok(entries) = fs::read_dir(&dir) else { continue };
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().to_string();
                if root == "plugins" && is_reshade_part(&name) {
                    continue;
                }
                items.extend(describe(root, &name, &entry.path(), enabled));
            }
        }
    }
    items.sort_by_cached_key(|i| (i.root, i.name.to_lowercase(), !i.enabled));
    items
}

fn describe(root: &'static str, name: &str, path: &Path, enabled: bool) -> Option<ModItem> {
    let meta = fs::symlink_metadata(path).ok()?;
    let (folder, files, bytes, nve) = if meta.is_dir() {
        let all = packs::walk(path).ok()?;
        let bytes = all.iter().filter_map(|f| f.metadata().ok()).map(|m| m.len()).sum();
        let nve = is_nve(name) || all.iter().take(2000).any(|f| f.strip_prefix(path).is_ok_and(|r| is_nve(&r.to_string_lossy())));
        (true, all.len() as u64, bytes, nve)
    } else if meta.is_file() {
        (false, 1, meta.len(), is_nve(name))
    } else {
        return None; // Links are left alone.
    };
    Some(ModItem { id: format!("{root}/{name}"), root, name: name.to_string(), enabled, folder, files, bytes, nve })
}

/// The mod ids a graphics pack's files fall under (its `written` list, relative to FiveM.app): those are the pack's,
/// managed with the pack.
pub fn pack_ids(written: &[String]) -> BTreeSet<String> {
    written
        .iter()
        .filter_map(|w| {
            let w = w.replace('\\', "/");
            let mut parts = w.split('/');
            let (root, top) = (parts.next()?, parts.next()?);
            ROOTS.contains(&root).then(|| format!("{root}/{top}"))
        })
        .collect()
}

/// `mods/<name>` or `plugins/<name>`, with `name` a single plain file or folder name.
fn parse_id(id: &str) -> Option<(&'static str, &str)> {
    let (root, name) = id.split_once('/')?;
    let root = ROOTS.into_iter().find(|r| *r == root)?;
    let mut parts = Path::new(name).components();
    matches!((parts.next(), parts.next()), (Some(Component::Normal(_)), None)).then_some((root, name))
}

fn exists(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok()
}

/// Turns one mod on or off by moving it between its folder and `fclient-off`.
pub fn set_enabled(app: &Path, id: &str, enabled: bool) -> Result<(), ModError> {
    let (root, name) = parse_id(id).ok_or(ModError::NotFound)?;
    let on = app.join(root).join(name);
    let off = app.join(OFF_DIR).join(root).join(name);
    let (from, to) = if enabled { (off, on) } else { (on, off) };
    if !exists(&from) {
        return if exists(&to) { Ok(()) } else { Err(ModError::NotFound) };
    }
    if exists(&to) {
        return Err(ModError::Both(name.to_string()));
    }
    move_path(&from, &to)?;
    Ok(())
}

/// Moves a mod (on, off or both) to a new backup folder, which is returned.
pub fn remove(app: &Path, id: &str, backups: &Path) -> Result<PathBuf, ModError> {
    let (root, name) = parse_id(id).ok_or(ModError::NotFound)?;
    let backup = backup_dir(backups, "removed");
    let mut moved = false;
    for (from, to) in [
        (app.join(root).join(name), backup.join(root).join(name)),
        (app.join(OFF_DIR).join(root).join(name), backup.join(OFF_DIR).join(root).join(name)),
    ] {
        if exists(&from) {
            move_path(&from, &to)?;
            moved = true;
        }
    }
    if moved { Ok(backup) } else { Err(ModError::NotFound) }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Installed {
    pub files: usize,
    /// Where the files it replaced went, if it replaced any.
    pub backup: Option<PathBuf>,
    /// It was (part of) NaturalVision Evolved.
    pub nve: bool,
    /// It brought ReShade presets or settings (worth connecting ReShade again).
    pub reshade: bool,
}

/// Removes a temporary folder when dropped.
struct TempDir(PathBuf);
impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Installs a mod: a `.rpf` file into `mods`, or a `.zip`/folder laid out like FiveM.app (`mods`, `plugins`,
/// `citizen`, as NVE's FiveM download is) or holding `.rpf` files. The files it replaces, and an older copy of it
/// that is turned off, are backed up first.
pub fn install(app: &Path, source: &Path, backups: &Path) -> Result<Installed, ModError> {
    let is = |ext: &str| source.extension().is_some_and(|e| e.eq_ignore_ascii_case(ext));
    let _staging;
    // (file to copy, where it goes relative to FiveM.app)
    let plan: Vec<(PathBuf, PathBuf)> = if source.is_file() && is("rpf") {
        let name = source.file_name().ok_or_else(|| message("That file has no name."))?;
        vec![(source.to_path_buf(), Path::new("mods").join(name))]
    } else {
        let folder = if source.is_file() && is("zip") {
            let staging = TempDir(std::env::temp_dir().join(format!("fclient-mod-{}", uuid::Uuid::new_v4())));
            fs::create_dir_all(&staging.0)?;
            packs::extract_zip(source, &staging.0)?;
            let folder = staging.0.clone();
            _staging = staging;
            folder
        } else if source.is_dir() {
            source.to_path_buf()
        } else {
            return Err(message("Choose a .rpf file, a .zip, or a folder with the mod."));
        };
        plan_folder(&folder)?
    };
    if plan.is_empty() {
        return Err(message("No mods were found in it: no .rpf files and no mods or plugins folder."));
    }
    for (_, relative) in &plan {
        packs::check_file_name(relative)?;
    }

    let backup = backup_dir(backups, "install");
    let mut backed_up = false;
    // An older copy that is turned off would come back next to the new one: it goes to the backup.
    let tops: BTreeSet<(String, String)> = plan.iter().filter_map(|(_, r)| top_of(r)).collect();
    for (root, top) in &tops {
        let off = app.join(OFF_DIR).join(root).join(top);
        if exists(&off) {
            move_path(&off, &backup.join(OFF_DIR).join(root).join(top))?;
            backed_up = true;
        }
    }
    for (file, relative) in &plan {
        let target = app.join(relative);
        if exists(&target) {
            move_path(&target, &backup.join(relative))?;
            backed_up = true;
        }
        fs::create_dir_all(target.parent().expect("has a parent"))?;
        fs::copy(file, &target)?;
    }
    let text = |r: &PathBuf| r.to_string_lossy().to_string();
    Ok(Installed {
        files: plan.len(),
        backup: backed_up.then_some(backup),
        nve: plan.iter().any(|(_, r)| is_nve(&text(r))),
        reshade: plan.iter().any(|(_, r)| r.starts_with("plugins") && r.extension().is_some_and(|e| e.eq_ignore_ascii_case("ini"))),
    })
}

/// What a folder installs: its `mods`/`plugins`/`citizen` folders (found a few levels down too), else every `.rpf`
/// file in it, each into `mods`.
fn plan_folder(folder: &Path) -> Result<Vec<(PathBuf, PathBuf)>, ModError> {
    let mut plan = Vec::new();
    if let Some(root) = packs::find_content_root(folder) {
        for name in INSTALL_ROOTS {
            let from = root.join(name);
            if !from.is_dir() {
                continue;
            }
            for file in packs::walk(&from)? {
                let relative = file.strip_prefix(&from).map_err(|_| message("A path in it isn't allowed."))?;
                plan.push((file.clone(), Path::new(name).join(relative)));
            }
        }
    } else {
        for file in packs::walk(folder)? {
            if file.extension().is_some_and(|e| e.eq_ignore_ascii_case("rpf")) {
                let name = file.file_name().expect("a file has a name");
                plan.push((file.clone(), Path::new("mods").join(name)));
            }
        }
    }
    Ok(plan)
}

/// `mods/NVE/x.rpf` → (`mods`, `NVE`).
fn top_of(relative: &Path) -> Option<(String, String)> {
    let mut parts = relative.components();
    let root = parts.next()?.as_os_str().to_string_lossy().to_string();
    let top = parts.next()?.as_os_str().to_string_lossy().to_string();
    ROOTS.contains(&root.as_str()).then_some((root, top))
}

// ---------- NaturalVision Evolved ----------

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Nve {
    pub installed: bool,
    /// At least part of it is on.
    pub enabled: bool,
    /// Some parts are on and others off.
    pub partly: bool,
    pub files: u64,
    pub bytes: u64,
}

/// NVE's state from the mod list.
pub fn nve(items: &[ModItem]) -> Nve {
    let parts: Vec<&ModItem> = items.iter().filter(|i| i.nve).collect();
    let on = parts.iter().filter(|i| i.enabled).count();
    Nve {
        installed: !parts.is_empty(),
        enabled: on > 0,
        partly: on > 0 && on < parts.len(),
        files: parts.iter().map(|i| i.files).sum(),
        bytes: parts.iter().map(|i| i.bytes).sum(),
    }
}

/// Turns every part of NVE on or off, except the ids in `leave` (a graphics pack's). Returns how many parts moved.
pub fn set_nve_enabled(app: &Path, enabled: bool, leave: &BTreeSet<String>) -> Result<usize, ModError> {
    let mut moved = 0;
    for item in list(app).into_iter().filter(|i| i.nve && i.enabled != enabled && !leave.contains(&i.id)) {
        set_enabled(app, &item.id, enabled)?;
        moved += 1;
    }
    Ok(moved)
}

// ---------- ReShade ----------

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReShade {
    pub installed: bool,
    pub enabled: bool,
    /// From ReShade.log, once FiveM has run with it.
    pub version: Option<String>,
    /// Preset files in `plugins`, relative with `/`.
    pub presets: Vec<String>,
    pub active_preset: Option<String>,
    /// `.fx` effect files in `plugins`.
    pub effects: usize,
    /// ReShade.ini points at every shader folder (and at a preset, when there are any).
    pub connected: bool,
    /// Effects the active preset uses that aren't in `plugins`.
    pub missing: Vec<String>,
    /// The "full add-on support" build, which ReShade makes for single-player games (its add-ons can run any code).
    /// FiveM should use the regular build.
    pub full_addons: bool,
}

/// Marks of ReShade's two builds: the regular one says its add-on support is limited; the add-on build loads modules.
const LIMITED_ADDONS: &[u8] = b"only limited add-on functionality";
const LOADS_ADDONS: &[u8] = b"Loading add-on module";

/// Whether `dll` is ReShade's full add-on build. Unknown or unreadable files count as the regular build.
fn has_full_addons(dll: &Path) -> bool {
    let small = fs::metadata(dll).is_ok_and(|m| m.len() <= 64 * 1024 * 1024);
    let Some(bytes) = small.then(|| fs::read(dll).ok()).flatten() else { return false };
    let contains = |needle: &[u8]| bytes.windows(needle.len()).any(|w| w == needle);
    contains(LOADS_ADDONS) && !contains(LIMITED_ADDONS)
}

/// What `plugins` holds for ReShade.
struct Scan {
    shader_roots: Vec<PathBuf>,
    texture_roots: Vec<PathBuf>,
    /// Lower-case `.fx` file names.
    effects: BTreeSet<String>,
    presets: Vec<PathBuf>,
}

fn scan(plugins: &Path) -> Scan {
    let (mut fx_dirs, mut texture_dirs, mut effects, mut presets) = (BTreeSet::new(), BTreeSet::new(), BTreeSet::new(), Vec::new());
    let mut stack = vec![(plugins.to_path_buf(), 0usize)];
    let mut seen = 0;
    while let Some((dir, depth)) = stack.pop() {
        let Ok(entries) = fs::read_dir(&dir) else { continue };
        for entry in entries.flatten() {
            seen += 1;
            if seen > SCAN_ENTRIES {
                break;
            }
            let Ok(kind) = entry.file_type() else { continue };
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().to_lowercase();
            if kind.is_dir() {
                if name == "textures" {
                    texture_dirs.insert(path.clone());
                }
                if depth < SCAN_DEPTH {
                    stack.push((path, depth + 1));
                }
            } else if kind.is_file() {
                if name.ends_with(".fx") {
                    effects.insert(name);
                    fx_dirs.insert(dir.clone());
                } else if name.ends_with(".fxh") {
                    fx_dirs.insert(dir.clone());
                } else if name.ends_with(".ini") && name != "reshade.ini" && depth <= 3 && !inside(&path, plugins, SHADERS_DIR) && is_preset(&path) {
                    presets.push(path);
                }
            }
        }
    }
    let shader_roots = top_most(fx_dirs.iter().cloned());
    let texture_roots = top_most(texture_dirs.into_iter().chain(shader_roots.iter().cloned()));
    presets.sort_by_cached_key(|p| p.to_string_lossy().to_lowercase());
    Scan { shader_roots, texture_roots, effects, presets }
}

/// The folders that aren't inside another one of them (ReShade searches them with `**`, sub-folders included).
fn top_most(dirs: impl Iterator<Item = PathBuf>) -> Vec<PathBuf> {
    let mut sorted: Vec<PathBuf> = dirs.collect();
    sorted.sort_by_cached_key(|p| lower(p));
    sorted.dedup_by_key(|p| lower(p));
    let mut kept: Vec<PathBuf> = Vec::new();
    for dir in sorted {
        if !kept.iter().any(|k| lower(&dir).starts_with(lower(k))) {
            kept.push(dir);
        }
    }
    kept
}

fn lower(path: &Path) -> PathBuf {
    PathBuf::from(path.to_string_lossy().to_lowercase())
}

fn inside(path: &Path, base: &Path, folder: &str) -> bool {
    path.strip_prefix(base).is_ok_and(|r| r.components().any(|c| c.as_os_str().eq_ignore_ascii_case(folder)))
}

/// A ReShade preset lists its techniques.
fn is_preset(path: &Path) -> bool {
    read_text(path, MAX_PRESET).is_some_and(|text| text.lines().any(|l| starts_with_key(l, "Techniques") || starts_with_key(l, "TechniqueSorting")))
}

fn starts_with_key(line: &str, key: &str) -> bool {
    line.split_once('=').is_some_and(|(k, _)| k.trim().eq_ignore_ascii_case(key))
}

/// A text file (at most `max` bytes), without a byte order mark.
fn read_text(path: &Path, max: u64) -> Option<String> {
    let mut bytes = Vec::new();
    File::open(path).ok()?.take(max).read_to_end(&mut bytes).ok()?;
    let text = String::from_utf8_lossy(&bytes).into_owned();
    Some(text.strip_prefix('\u{feff}').map(String::from).unwrap_or(text))
}

/// The `.fx` files a preset's techniques come from (`Techniques=Name@File.fx,…`), lower case.
fn preset_effects(preset: &Path) -> BTreeSet<String> {
    let Some(text) = read_text(preset, MAX_PRESET) else { return BTreeSet::new() };
    let Some(line) = text.lines().find(|l| starts_with_key(l, "Techniques")) else { return BTreeSet::new() };
    let value = line.split_once('=').map(|(_, v)| v).unwrap_or_default();
    value.split(',').filter_map(|t| t.split_once('@')).map(|(_, file)| file.trim().to_lowercase()).filter(|f| !f.is_empty()).collect()
}

fn missing_effects(preset: &Path, effects: &BTreeSet<String>) -> Vec<String> {
    preset_effects(preset).into_iter().filter(|e| !effects.contains(e)).collect()
}

/// A path from ReShade.ini: absolute, or relative to `plugins` (where ReShade.ini sits).
fn resolve(plugins: &Path, value: &str) -> PathBuf {
    let value = value.trim().trim_matches('"');
    let path = Path::new(value);
    if path.is_absolute() {
        return path.to_path_buf();
    }
    let rest = value.strip_prefix(".\\").or_else(|| value.strip_prefix("./")).unwrap_or(value);
    plugins.join(rest)
}

fn relative_name(plugins: &Path, path: &Path) -> String {
    let relative = path.strip_prefix(plugins).unwrap_or(path);
    relative.components().map(|c| c.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/")
}

fn active_preset(plugins: &Path, ini: &str, presets: &[PathBuf]) -> Option<PathBuf> {
    let value = ini_get(ini, "GENERAL", "PresetPath").filter(|v| !v.trim().is_empty())?;
    let wanted = lower(&resolve(plugins, &value));
    presets.iter().find(|p| lower(p) == wanted).cloned()
}

/// The folders an ini list (`EffectSearchPaths`) names: (folder, searched with sub-folders).
fn search_paths(plugins: &Path, ini: &str, key: &str) -> Vec<(PathBuf, bool)> {
    let Some(value) = ini_get(ini, "GENERAL", key) else { return Vec::new() };
    value
        .split(',')
        .filter(|v| !v.trim().is_empty())
        .map(|v| {
            let v = v.trim();
            let recursive = v.ends_with("**");
            let v = v.trim_end_matches('*').trim_end_matches(['\\', '/']);
            (lower(&resolve(plugins, v)), recursive)
        })
        .collect()
}

fn covered(dir: &Path, paths: &[(PathBuf, bool)]) -> bool {
    let dir = lower(dir);
    paths.iter().any(|(p, recursive)| dir == *p || (*recursive && dir.starts_with(p)))
}

/// ReShade's state in FiveM's `plugins` folder.
pub fn reshade(app: &Path) -> ReShade {
    let plugins = app.join("plugins");
    let on = plugins.join(RESHADE_DLL).is_file();
    let installed = on || plugins.join(RESHADE_OFF).is_file();
    if !installed && !plugins.is_dir() {
        return ReShade::default();
    }
    let scan = scan(&plugins);
    let ini = read_text(&plugins.join(RESHADE_INI), MAX_PRESET).unwrap_or_default();
    let active = active_preset(&plugins, &ini, &scan.presets);
    let effect_paths = search_paths(&plugins, &ini, "EffectSearchPaths");
    let version = read_text(&plugins.join(RESHADE_LOG), 16 * 1024).and_then(|log| LOG_VERSION.captures(&log).map(|c| c[1].to_string()));
    ReShade {
        installed,
        enabled: on,
        version,
        presets: scan.presets.iter().map(|p| relative_name(&plugins, p)).collect(),
        connected: installed
            && !scan.shader_roots.is_empty()
            && scan.shader_roots.iter().all(|r| covered(r, &effect_paths))
            && (scan.presets.is_empty() || active.is_some()),
        missing: active.as_deref().map(|p| missing_effects(p, &scan.effects)).unwrap_or_default(),
        active_preset: active.as_deref().map(|p| relative_name(&plugins, p)),
        effects: scan.effects.len(),
        full_addons: has_full_addons(&plugins.join(if on { RESHADE_DLL } else { RESHADE_OFF })),
    }
}

/// Turns ReShade on or off by renaming only its dll.
pub fn set_reshade_enabled(app: &Path, enabled: bool) -> Result<(), ModError> {
    let plugins = app.join("plugins");
    let (on, off) = (plugins.join(RESHADE_DLL), plugins.join(RESHADE_OFF));
    let (from, to) = if enabled { (off, on) } else { (on, off) };
    if !from.is_file() {
        return if to.is_file() { Ok(()) } else { Err(message("ReShade isn't installed.")) };
    }
    if to.is_file() {
        return Err(ModError::Both(RESHADE_DLL.to_string()));
    }
    fs::rename(&from, &to)?;
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Connected {
    pub preset: Option<String>,
    pub shader_folders: usize,
    pub texture_folders: usize,
    pub effects: usize,
    pub missing: Vec<String>,
    /// The previous ReShade.ini, if there was one.
    pub backup: Option<PathBuf>,
}

/// The "auto connector": writes ReShade.ini so ReShade searches every shader and texture folder in `plugins` (with
/// sub-folders) and uses `preset` (relative to `plugins`), else the preset it already uses, else NVE's, else the
/// first one. Other settings in the file stay; the old file is backed up.
pub fn connect(app: &Path, preset: Option<&str>, backups: &Path) -> Result<Connected, ModError> {
    let plugins = app.join("plugins");
    if !plugins.join(RESHADE_DLL).is_file() && !plugins.join(RESHADE_OFF).is_file() {
        return Err(message("Install ReShade first."));
    }
    let scan = scan(&plugins);
    let ini_path = plugins.join(RESHADE_INI);
    let original = read_text(&ini_path, MAX_PRESET);
    let mut ini = original.clone().unwrap_or_default();

    let chosen = match preset {
        Some(wanted) => Some(
            scan.presets
                .iter()
                .find(|p| relative_name(&plugins, p).eq_ignore_ascii_case(wanted))
                .cloned()
                .ok_or_else(|| message("That preset isn't in the plugins folder anymore."))?,
        ),
        None => active_preset(&plugins, &ini, &scan.presets)
            .or_else(|| scan.presets.iter().find(|p| is_nve(&relative_name(&plugins, p))).cloned())
            .or_else(|| scan.presets.first().cloned()),
    };

    // Where ReShade puts its own shaders, also when none are there yet.
    let default_root = plugins.join(SHADERS_DIR);
    let list = |dirs: &[PathBuf], fallback: PathBuf| {
        let dirs = if dirs.is_empty() { vec![fallback] } else { dirs.to_vec() };
        dirs.iter().map(|d| format!("{}\\**", d.display())).collect::<Vec<_>>().join(",")
    };
    ini = set_ini(&ini, "GENERAL", "EffectSearchPaths", &list(&scan.shader_roots, default_root.join("Shaders")));
    ini = set_ini(&ini, "GENERAL", "TextureSearchPaths", &list(&scan.texture_roots, default_root.join("Textures")));
    if let Some(chosen) = &chosen {
        ini = set_ini(&ini, "GENERAL", "PresetPath", &chosen.display().to_string());
    }

    let backup = match &original {
        Some(text) => {
            let dir = backup_dir(backups, "reshade-ini");
            fs::create_dir_all(&dir)?;
            fs::write(dir.join(RESHADE_INI), text)?;
            Some(dir)
        }
        None => None,
    };
    fs::create_dir_all(&plugins)?;
    fs::write(&ini_path, ini)?;
    Ok(Connected {
        preset: chosen.as_deref().map(|p| relative_name(&plugins, p)),
        shader_folders: scan.shader_roots.len(),
        texture_folders: scan.texture_roots.len(),
        effects: scan.effects.len(),
        missing: chosen.as_deref().map(|p| missing_effects(p, &scan.effects)).unwrap_or_default(),
        backup,
    })
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReShadeInstalled {
    /// ReShade itself (the dll) was installed or updated.
    pub dll: bool,
    pub shader_files: usize,
    pub presets: usize,
    pub backup: Option<PathBuf>,
}

/// Where a file from a ReShade download goes in `plugins`.
#[derive(Debug, PartialEq)]
enum Part {
    /// ReShade64.dll (or a dxgi.dll): becomes `dxgi.dll`.
    Dll { preferred: bool },
    /// Under `reshade-shaders\Shaders` or `\Textures`.
    Shader(PathBuf),
    /// A preset next to the dll or at the top.
    Preset(String),
}

fn part_of(relative: &Path) -> Option<Part> {
    let names: Vec<String> = relative.components().map(|c| match c {
        Component::Normal(n) => Some(n.to_string_lossy().to_string()),
        _ => None,
    }).collect::<Option<_>>()?;
    if !names.iter().all(|n| packs::plain_name(n)) {
        return None;
    }
    let file = names.last()?.clone();
    let lower = file.to_ascii_lowercase();
    if lower == "reshade64.dll" || lower == "dxgi.dll" {
        return Some(Part::Dll { preferred: lower == "reshade64.dll" });
    }
    if let Some(at) = names.iter().position(|n| n.eq_ignore_ascii_case("shaders") || n.eq_ignore_ascii_case("textures")) {
        let ext_ok = Path::new(&lower).extension().is_some_and(|e| SHADER_FILES.iter().any(|x| e == *x));
        if at + 1 >= names.len() || !ext_ok {
            return None;
        }
        let kind = if names[at].eq_ignore_ascii_case("shaders") { "Shaders" } else { "Textures" };
        let mut target = Path::new(SHADERS_DIR).join(kind);
        for name in &names[at + 1..] {
            target.push(name);
        }
        return Some(Part::Shader(target));
    }
    (lower.ends_with(".ini") && lower != "reshade.ini" && names.len() <= 2).then_some(Part::Preset(file))
}

/// The dll is a 64-bit Windows dll (FiveM is 64-bit; ReShade's setup carries both).
fn is_64bit_dll(bytes: &[u8]) -> bool {
    if bytes.len() < 0x40 || &bytes[..2] != b"MZ" {
        return false;
    }
    let pe = u32::from_le_bytes([bytes[0x3c], bytes[0x3d], bytes[0x3e], bytes[0x3f]]) as usize;
    bytes.get(pe..pe + 6).is_some_and(|h| &h[..4] == b"PE\0\0" && u16::from_le_bytes([h[4], h[5]]) == 0x8664)
}

/// Installs or updates ReShade from its setup `.exe` (which carries its files as a zip), `ReShade64.dll`, a `.zip`, or
/// a folder; shaders (`Shaders`/`Textures` folders, e.g. the reshade-shaders download) and presets that come with it
/// are added too. A download with only shaders adds just those. Replaced files are backed up first.
pub fn install_reshade(app: &Path, source: &Path, backups: &Path) -> Result<ReShadeInstalled, ModError> {
    let plugins = app.join("plugins");
    // (relative source path, part) plus a way to read each file.
    let mut files: Vec<(PathBuf, Part)> = Vec::new();
    let mut zip: Option<zip::ZipArchive<File>> = None;
    let lower_name = source.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();

    if source.is_dir() {
        for file in packs::walk(source)? {
            let relative = file.strip_prefix(source).map_err(|_| message("A path in it isn't allowed."))?.to_path_buf();
            if let Some(part) = part_of(&relative) {
                files.push((file, part));
            }
        }
    } else if source.is_file() && lower_name.ends_with(".dll") {
        files.push((source.to_path_buf(), Part::Dll { preferred: true }));
    } else if source.is_file() {
        let archive = zip::ZipArchive::new(File::open(source)?).map_err(|_| {
            message("That file can't be opened. Choose ReShade's setup .exe, ReShade64.dll, or a .zip with ReShade or shaders.")
        })?;
        for i in 0..archive.len() {
            let Some(Ok(name)) = archive.name_for_index(i) else { continue };
            let name = name.into_owned();
            let Some(relative) = Path::new(&name).components().all(|c| matches!(c, Component::Normal(_))).then(|| PathBuf::from(&name)) else { continue };
            if name.ends_with('/') {
                continue;
            }
            if let Some(part) = part_of(&relative) {
                files.push((relative, part));
            }
        }
        zip = Some(archive);
    } else {
        return Err(message("Choose ReShade's setup .exe, ReShade64.dll, or a .zip or folder with ReShade or shaders."));
    }

    // One dll: ReShade64.dll before a dxgi.dll.
    let dll_at = files.iter().position(|(_, p)| *p == Part::Dll { preferred: true }).or_else(|| files.iter().position(|(_, p)| matches!(p, Part::Dll { .. })));
    let shader_count = files.iter().filter(|(_, p)| matches!(p, Part::Shader(_))).count();
    if dll_at.is_none() && shader_count == 0 {
        return Err(message("Neither ReShade64.dll nor shaders were found in it. Download ReShade from reshade.me and choose its setup .exe."));
    }

    let mut read = |source_path: &Path, max: u64| -> Result<Vec<u8>, ModError> {
        let mut bytes = Vec::new();
        match zip.as_mut() {
            Some(archive) => {
                let name = source_path.to_string_lossy().replace('\\', "/");
                archive.by_name(&name).map_err(PackError::from)?.take(max + 1).read_to_end(&mut bytes)?;
            }
            None => {
                File::open(source_path)?.take(max + 1).read_to_end(&mut bytes)?;
            }
        }
        if bytes.len() as u64 > max {
            return Err(message("A file in it is too big."));
        }
        Ok(bytes)
    };

    let dll_bytes = match dll_at {
        Some(at) => {
            let bytes = read(&files[at].0, MAX_DLL)?;
            if !is_64bit_dll(&bytes) {
                return Err(message("That isn't the 64-bit ReShade (ReShade64.dll), which FiveM needs."));
            }
            Some(bytes)
        }
        None => None,
    };

    let backup = backup_dir(backups, "reshade");
    let mut backed_up = false;
    // Installing the dll turns ReShade on: a turned-off dll goes to the backup.
    let off = plugins.join(RESHADE_OFF);
    if dll_bytes.is_some() && off.is_file() {
        move_path(&off, &backup.join("plugins").join(RESHADE_OFF))?;
        backed_up = true;
    }
    let mut put = |relative: &Path, bytes: &[u8]| -> Result<(), ModError> {
        let target = plugins.join(relative);
        if exists(&target) {
            move_path(&target, &backup.join("plugins").join(relative))?;
            backed_up = true;
        }
        fs::create_dir_all(target.parent().expect("has a parent"))?;
        File::create(&target)?.write_all(bytes)?;
        Ok(())
    };

    let dll = dll_bytes.is_some();
    if let Some(bytes) = &dll_bytes {
        put(Path::new(RESHADE_DLL), bytes)?;
    }
    let (mut shader_files, mut presets, mut total) = (0, 0, 0u64);
    for (source_path, part) in &files {
        match part {
            Part::Shader(target) => {
                let left = MAX_RESHADE_BYTES - total;
                let bytes = read(source_path, MAX_SHADER_FILE.min(left))?;
                total += bytes.len() as u64;
                put(target, &bytes)?;
                shader_files += 1;
            }
            Part::Preset(name) => {
                let bytes = read(source_path, MAX_PRESET)?;
                let text = String::from_utf8_lossy(&bytes);
                if text.lines().any(|l| starts_with_key(l, "Techniques")) {
                    put(Path::new(name), &bytes)?;
                    presets += 1;
                }
            }
            Part::Dll { .. } => {}
        }
    }
    Ok(ReShadeInstalled { dll, shader_files, presets, backup: backed_up.then_some(backup) })
}

/// Moves ReShade (dll, settings, log and shaders) to a new backup folder, which is returned. Presets stay.
pub fn remove_reshade(app: &Path, backups: &Path) -> Result<PathBuf, ModError> {
    let plugins = app.join("plugins");
    let backup = backup_dir(backups, "reshade-removed");
    let mut moved = false;
    for name in [RESHADE_DLL, RESHADE_OFF, RESHADE_INI, RESHADE_LOG, SHADERS_DIR] {
        let from = plugins.join(name);
        if exists(&from) {
            move_path(&from, &backup.join("plugins").join(name))?;
            moved = true;
        }
    }
    if moved { Ok(backup) } else { Err(message("ReShade isn't installed.")) }
}

// ---------- ini ----------

/// `key` in `[section]`, if set.
fn ini_get(text: &str, section: &str, key: &str) -> Option<String> {
    let mut in_section = false;
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') {
            in_section = trimmed.eq_ignore_ascii_case(&format!("[{section}]"));
        } else if in_section {
            if let Some((k, v)) = trimmed.split_once('=') {
                if k.trim().eq_ignore_ascii_case(key) {
                    return Some(v.trim().to_string());
                }
            }
        }
    }
    None
}

/// Sets `key` in `[section]` (adding the section or the line when missing); everything else stays as it was.
fn set_ini(text: &str, section: &str, key: &str, value: &str) -> String {
    let newline = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let mut lines: Vec<String> = text.lines().map(String::from).collect();
    let header = format!("[{section}]");
    let start = match lines.iter().position(|l| l.trim().eq_ignore_ascii_case(&header)) {
        Some(at) => at,
        None => {
            lines.insert(0, header);
            0
        }
    };
    let end = lines[start + 1..].iter().position(|l| l.trim_start().starts_with('[')).map_or(lines.len(), |at| start + 1 + at);
    match lines[start + 1..end].iter().position(|l| starts_with_key(l, key)) {
        // The key keeps how the file spells it.
        Some(at) => {
            let line = &mut lines[start + 1 + at];
            let name = line.split_once('=').map(|(k, _)| k.trim().to_string()).unwrap_or_else(|| key.to_string());
            *line = format!("{name}={value}");
        }
        None => {
            let entry = format!("{key}={value}");
            // At the end of the section, before its trailing blank lines.
            let mut at = end;
            while at > start + 1 && lines[at - 1].trim().is_empty() {
                at -= 1;
            }
            lines.insert(at, entry);
        }
    }
    let mut out = lines.join(newline);
    out.push_str(newline);
    out
}

// ---------- files ----------

fn backup_dir(backups: &Path, what: &str) -> PathBuf {
    let stamp = Utc::now().format("%Y%m%d-%H%M%S");
    let mut dir = backups.join(format!("mods-{stamp}-{what}"));
    let mut n = 2;
    while dir.exists() {
        dir = backups.join(format!("mods-{stamp}-{what}-{n}"));
        n += 1;
    }
    dir
}

/// The move went to another drive, which a rename can't do.
fn crosses_drives(e: &io::Error) -> bool {
    // ERROR_NOT_SAME_DEVICE on Windows, EXDEV elsewhere.
    e.raw_os_error() == Some(if cfg!(windows) { 17 } else { 18 })
}

/// Moves a file or folder: a rename on the same drive, else a copy and then a delete.
fn move_path(from: &Path, to: &Path) -> io::Result<()> {
    if let Some(parent) = to.parent() {
        fs::create_dir_all(parent)?;
    }
    match fs::rename(from, to) {
        Err(e) if crosses_drives(&e) && from.is_dir() => {
            for file in packs::walk(from)? {
                let target = to.join(file.strip_prefix(from).expect("walked from here"));
                fs::create_dir_all(target.parent().expect("has a parent"))?;
                fs::copy(&file, &target)?;
            }
            fs::remove_dir_all(from)
        }
        Err(e) if crosses_drives(&e) => {
            fs::copy(from, to)?;
            fs::remove_file(from)
        }
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn write(path: &Path, text: &str) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn ids(items: &[ModItem]) -> Vec<(&str, bool)> {
        items.iter().map(|i| (i.id.as_str(), i.enabled)).collect()
    }

    /// A tiny 64-bit (or 32-bit) PE image: enough for the dll check.
    fn dll(bits64: bool) -> Vec<u8> {
        let mut bytes = vec![0u8; 0x50];
        bytes[..2].copy_from_slice(b"MZ");
        bytes[0x3c] = 0x40;
        bytes[0x40..0x44].copy_from_slice(b"PE\0\0");
        let machine: u16 = if bits64 { 0x8664 } else { 0x14c };
        bytes[0x44..0x46].copy_from_slice(&machine.to_le_bytes());
        bytes
    }

    fn zip_of(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut out = Cursor::new(Vec::new());
        {
            let mut writer = zip::ZipWriter::new(&mut out);
            for (name, bytes) in entries {
                writer.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
                writer.write_all(bytes).unwrap();
            }
            writer.finish().unwrap();
        }
        out.into_inner()
    }

    #[test]
    fn lists_mods_on_and_off_and_moves_them() {
        let dir = tempfile::tempdir().unwrap();
        let app = dir.path();
        write(&app.join("mods/NVE/nve_main.rpf"), "x");
        write(&app.join("mods/cars.rpf"), "xx");
        write(&app.join("plugins/dxgi.dll"), "dll");
        write(&app.join("plugins/ReShade.ini"), "");
        write(&app.join("plugins/My Preset.ini"), "Techniques=");
        write(&app.join("plugins/reshade-shaders/Shaders/a.fx"), "");
        write(&app.join("plugins/fps.asi"), "a");

        let items = list(app);
        assert_eq!(ids(&items), [("mods/cars.rpf", true), ("mods/NVE", true), ("plugins/fps.asi", true)], "ReShade's files are on its own card");
        let nve_folder = items.iter().find(|i| i.id == "mods/NVE").unwrap();
        assert!(nve_folder.nve && nve_folder.folder && nve_folder.files == 1);
        assert!(!items.iter().find(|i| i.id == "mods/cars.rpf").unwrap().nve);

        set_enabled(app, "mods/cars.rpf", false).unwrap();
        assert!(app.join("fclient-off/mods/cars.rpf").is_file() && !app.join("mods/cars.rpf").exists());
        assert_eq!(ids(&list(app))[0], ("mods/cars.rpf", false));
        set_enabled(app, "mods/cars.rpf", false).unwrap(); // Already off: nothing to do.
        set_enabled(app, "mods/cars.rpf", true).unwrap();
        assert!(app.join("mods/cars.rpf").is_file());

        write(&app.join("fclient-off/mods/cars.rpf"), "old");
        assert!(matches!(set_enabled(app, "mods/cars.rpf", false), Err(ModError::Both(_))));
        for bad in ["../x", "mods/../x", "mods/a/b", "other/x", "mods/", "mods"] {
            assert!(matches!(set_enabled(app, bad, false), Err(ModError::NotFound)), "{bad}");
        }

        let backups = dir.path().join("backups");
        let backup = remove(app, "mods/cars.rpf", &backups).unwrap();
        assert!(backup.join("mods/cars.rpf").is_file() && backup.join("fclient-off/mods/cars.rpf").is_file());
        assert!(!app.join("mods/cars.rpf").exists());
    }

    #[test]
    fn nve_goes_off_and_on_as_a_whole() {
        let dir = tempfile::tempdir().unwrap();
        let app = dir.path();
        write(&app.join("mods/NaturalVision/a.rpf"), "x");
        write(&app.join("mods/nve_extra.rpf"), "x");
        write(&app.join("mods/convenience.rpf"), "x"); // "nve" inside a word isn't NVE.
        assert_eq!(nve(&list(app)), Nve { installed: true, enabled: true, partly: false, files: 2, bytes: 2 });
        // A graphics pack's part stays as it is.
        let pack = pack_ids(&["mods\\nve_extra.rpf".to_string(), "citizen/x.ini".to_string()]);
        assert_eq!(pack, BTreeSet::from(["mods/nve_extra.rpf".to_string()]));
        assert_eq!(set_nve_enabled(app, false, &pack).unwrap(), 1);
        assert!(app.join("mods/nve_extra.rpf").is_file());
        assert_eq!(set_nve_enabled(app, false, &BTreeSet::new()).unwrap(), 1);
        let state = nve(&list(app));
        assert!(state.installed && !state.enabled);
        assert!(app.join("mods/convenience.rpf").is_file());
        set_enabled(app, "mods/nve_extra.rpf", true).unwrap();
        assert!(nve(&list(app)).partly);
    }

    #[test]
    fn installs_a_mod_download_with_backups() {
        let dir = tempfile::tempdir().unwrap();
        let (app, backups) = (dir.path().join("FiveM.app"), dir.path().join("backups"));
        write(&app.join("mods/NVE/main.rpf"), "old");
        write(&app.join("fclient-off/mods/NVE/stale.rpf"), "older");
        let download = dir.path().join("download");
        write(&download.join("NVE FiveM/mods/NVE/main.rpf"), "new");
        write(&download.join("NVE FiveM/plugins/NVE Preset.ini"), "Techniques=A@a.fx");
        write(&download.join("NVE FiveM/readme.txt"), "hi");

        let done = install(&app, &download, &backups).unwrap();
        assert_eq!((done.files, done.nve, done.reshade), (2, true, true));
        assert_eq!(fs::read_to_string(app.join("mods/NVE/main.rpf")).unwrap(), "new");
        let backup = done.backup.unwrap();
        assert_eq!(fs::read_to_string(backup.join("mods/NVE/main.rpf")).unwrap(), "old");
        assert!(backup.join("fclient-off/mods/NVE/stale.rpf").is_file() && !app.join("fclient-off/mods/NVE").exists());

        // A single .rpf, and a .zip of loose .rpf files.
        let rpf = dir.path().join("car.rpf");
        write(&rpf, "car");
        assert_eq!(install(&app, &rpf, &backups).unwrap().files, 1);
        assert!(app.join("mods/car.rpf").is_file());
        let zipped = dir.path().join("pack.zip");
        fs::write(&zipped, zip_of(&[("Pack/one.rpf", b"1"), ("Pack/two.rpf", b"2"), ("Pack/info.txt", b"x")])).unwrap();
        let done = install(&app, &zipped, &backups).unwrap();
        assert_eq!((done.files, done.backup), (2, None));
        assert!(app.join("mods/one.rpf").is_file() && app.join("mods/two.rpf").is_file());

        // Programs that have nothing to do with mods are refused.
        let bad = dir.path().join("bad");
        write(&bad.join("mods/x.rpf"), "x");
        write(&bad.join("mods/setup.exe"), "x");
        assert!(install(&app, &bad, &backups).is_err());
        let empty = dir.path().join("empty");
        write(&empty.join("readme.txt"), "x");
        assert!(install(&app, &empty, &backups).is_err());
    }

    #[test]
    fn installs_reshade_from_its_setup_a_dll_or_shaders() {
        let dir = tempfile::tempdir().unwrap();
        let (app, backups) = (dir.path().join("FiveM.app"), dir.path().join("backups"));
        // The setup .exe: a program with a zip after it.
        let mut setup = b"MZ this is the installer program".to_vec();
        setup.extend(zip_of(&[("ReShade32.dll", &dll(false)), ("ReShade64.dll", &dll(true))]));
        let exe = dir.path().join("ReShade_Setup_6.4.1.exe");
        fs::write(&exe, setup).unwrap();
        let done = install_reshade(&app, &exe, &backups).unwrap();
        assert!(done.dll && done.backup.is_none());
        assert_eq!(fs::read(app.join("plugins/dxgi.dll")).unwrap(), dll(true));

        // Shaders only (the reshade-shaders download): added next to it; a second install backs up what it replaces.
        let shaders = dir.path().join("reshade-shaders-slim.zip");
        fs::write(
            &shaders,
            zip_of(&[("reshade-shaders-slim/Shaders/SMAA.fx", b"fx"), ("reshade-shaders-slim/Textures/lut.png", b"png"), ("reshade-shaders-slim/README.md", b"x")]),
        )
        .unwrap();
        let done = install_reshade(&app, &shaders, &backups).unwrap();
        assert_eq!((done.dll, done.shader_files), (false, 2));
        assert!(app.join("plugins/reshade-shaders/Shaders/SMAA.fx").is_file() && app.join("plugins/reshade-shaders/Textures/lut.png").is_file());

        // A turned-off ReShade is turned on by installing a dll.
        set_reshade_enabled(&app, false).unwrap();
        let file = dir.path().join("ReShade64.dll");
        fs::write(&file, dll(true)).unwrap();
        let done = install_reshade(&app, &file, &backups).unwrap();
        assert!(done.backup.unwrap().join("plugins/dxgi.dll.off").is_file());
        assert!(reshade(&app).enabled);

        let only32 = dir.path().join("ReShade32-only.zip");
        fs::write(&only32, zip_of(&[("dxgi.dll", &dll(false))])).unwrap();
        assert!(install_reshade(&app, &only32, &backups).is_err(), "FiveM needs the 64-bit dll");
        let junk = dir.path().join("notes.txt");
        fs::write(&junk, "x").unwrap();
        assert!(install_reshade(&app, &junk, &backups).is_err());
    }

    #[test]
    fn connect_points_reshade_at_every_shader_folder_and_a_preset() {
        let dir = tempfile::tempdir().unwrap();
        let (app, backups) = (dir.path().join("FiveM.app"), dir.path().join("backups"));
        let plugins = app.join("plugins");
        fs::create_dir_all(&plugins).unwrap();
        fs::write(plugins.join("dxgi.dll"), dll(true)).unwrap();
        write(&plugins.join("reshade-shaders/Shaders/a.fx"), "");
        write(&plugins.join("reshade-shaders/Shaders/Sub/helper.fxh"), "");
        write(&plugins.join("reshade-shaders/Textures/t.png"), "");
        write(&plugins.join("NVE/Shaders/b.fx"), "");
        write(&plugins.join("Mine.ini"), "Techniques=A@a.fx,C@c.fx\nTechniqueSorting=A@a.fx\n");
        write(&plugins.join("NVE/NVE Preset.ini"), "Techniques=B@b.fx\n");
        write(&plugins.join("notes.ini"), "[Something]\nx=1\n"); // Not a preset.
        write(&plugins.join("ReShade.ini"), "[GENERAL]\nPresetPath=.\\gone.ini\n\n[INPUT]\nKeyOverlay=36,0,0,0\n");
        write(&plugins.join("ReShade.log"), "11:00:00 [12345] | INFO | Initializing crosire's ReShade version '6.4.1.2011' (64-bit)\n");

        let before = reshade(&app);
        assert_eq!((before.installed, before.enabled, before.connected), (true, true, false));
        assert_eq!(before.version.as_deref(), Some("6.4.1.2011"));
        assert_eq!(before.presets, ["Mine.ini", "NVE/NVE Preset.ini"]);
        assert_eq!(before.active_preset, None, "the preset it pointed at is gone");

        let done = connect(&app, None, &backups).unwrap();
        assert_eq!(done.preset.as_deref(), Some("NVE/NVE Preset.ini"), "NVE's preset when none is chosen");
        assert_eq!((done.shader_folders, done.effects, done.missing.len()), (2, 2, 0));
        assert!(done.backup.unwrap().join("ReShade.ini").is_file());
        let ini = fs::read_to_string(plugins.join("ReShade.ini")).unwrap();
        assert!(ini.contains("KeyOverlay=36,0,0,0"), "other settings stay");
        let effects = ini_get(&ini, "GENERAL", "EffectSearchPaths").unwrap();
        assert!(effects.contains(&format!("{}\\**", plugins.join("NVE").join("Shaders").display())));
        assert!(effects.contains(&format!("{}\\**", plugins.join("reshade-shaders").join("Shaders").display())));
        assert!(ini_get(&ini, "GENERAL", "TextureSearchPaths").unwrap().contains("Textures"));

        let after = reshade(&app);
        assert!(after.connected);
        assert_eq!(after.active_preset.as_deref(), Some("NVE/NVE Preset.ini"));

        let done = connect(&app, Some("Mine.ini"), &backups).unwrap();
        assert_eq!(done.missing, ["c.fx"], "the preset needs an effect that isn't there");
        assert_eq!(reshade(&app).missing, ["c.fx"]);
        assert!(connect(&app, Some("Nope.ini"), &backups).is_err());

        set_reshade_enabled(&app, false).unwrap();
        assert!(plugins.join("dxgi.dll.off").is_file() && !reshade(&app).enabled);
        let backup = remove_reshade(&app, &backups).unwrap();
        assert!(backup.join("plugins/dxgi.dll.off").is_file() && backup.join("plugins/reshade-shaders/Shaders/a.fx").is_file());
        assert!(plugins.join("Mine.ini").is_file(), "presets stay");
        assert!(!reshade(&app).installed);
        assert!(connect(&app, None, &backups).is_err());
    }

    #[test]
    fn ini_lines_are_set_in_place() {
        assert_eq!(set_ini("", "GENERAL", "PresetPath", "a.ini"), "[GENERAL]\nPresetPath=a.ini\n");
        let text = "[GENERAL]\r\nPresetPath=old.ini\r\nNoReload=0\r\n\r\n[INPUT]\r\nKey=1\r\n";
        assert_eq!(set_ini(text, "general", "presetpath", "new.ini"), "[GENERAL]\r\nPresetPath=new.ini\r\nNoReload=0\r\n\r\n[INPUT]\r\nKey=1\r\n");
        assert_eq!(
            set_ini("[GENERAL]\nNoReload=0\n\n[INPUT]\nKey=1\n", "GENERAL", "EffectSearchPaths", "x"),
            "[GENERAL]\nNoReload=0\nEffectSearchPaths=x\n\n[INPUT]\nKey=1\n"
        );
        assert_eq!(set_ini("[INPUT]\nKey=1\n", "GENERAL", "A", "1"), "[GENERAL]\nA=1\n[INPUT]\nKey=1\n");
        assert_eq!(ini_get("[INPUT]\nPresetPath=no\n[GENERAL]\nPresetPath = yes \n", "GENERAL", "PresetPath").as_deref(), Some("yes"));
    }

    #[test]
    fn reshade_names_with_windows_tricks_are_skipped() {
        assert!(matches!(part_of(Path::new("reshade-shaders/Shaders/Bloom.fx")), Some(Part::Shader(_))));
        for bad in ["Shaders/a.dll:x.png", "Shaders/x.fx.", "Textures/nul.png", "evil:stream.ini"] {
            assert!(part_of(Path::new(bad)).is_none(), "{bad}");
        }
    }

    #[test]
    fn tells_reshades_add_on_build_apart() {
        let dir = tempfile::tempdir().unwrap();
        let app = dir.path().join("FiveM.app");
        let with = |marks: &[&[u8]]| {
            let mut bytes = dll(true);
            for mark in marks {
                bytes.extend_from_slice(b"\0junk\0");
                bytes.extend_from_slice(mark);
            }
            bytes
        };
        // Both marks are in ReShade 6.8.0 (checked against the official downloads).
        let regular = with(&[b"Skipped loading add-on from '%s' because this build of ReShade has only limited add-on functionality."]);
        let full = with(&[b"Loading add-on module \"%s\" ..."]);

        fs::create_dir_all(app.join("plugins")).unwrap();
        fs::write(app.join("plugins/dxgi.dll"), &regular).unwrap();
        assert!(!reshade(&app).full_addons);
        fs::write(app.join("plugins/dxgi.dll"), &full).unwrap();
        assert!(reshade(&app).full_addons);
        // Also while it's switched off.
        fs::rename(app.join("plugins/dxgi.dll"), app.join("plugins/dxgi.dll.off")).unwrap();
        assert!(reshade(&app).full_addons);
        // Something else (or a future build without either mark) gets no warning.
        fs::write(app.join("plugins/dxgi.dll.off"), dll(true)).unwrap();
        assert!(!reshade(&app).full_addons);
    }
}
