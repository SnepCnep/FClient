//! Graphics packs: visual mods (NVE-style game files in `mods`, ReShade in `plugins`, settings in `citizen`) kept
//! in a library and applied to FiveM with one click, switched, or taken off again with everything restored.
//!
//! Only files are copied. Nothing runs inside FiveM and nothing happens while it runs (the caller checks).
//!
//! A pack is a folder or `.zip` with any of `mods/`, `plugins/`, `citizen/` (laid out like `FiveM.app`) and an
//! optional `fclient-pack.json` manifest. See docs/graphics-packs.md.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Component, Path, PathBuf};
use uuid::Uuid;

pub const MANIFEST: &str = "fclient-pack.json";
/// The FiveM.app folders a pack may write to.
pub const ROOTS: [&str; 3] = ["mods", "plugins", "citizen"];
const MAX_FILES: usize = 50_000;
/// Big texture packs run into several GB.
const MAX_BYTES: u64 = 40 * 1024 * 1024 * 1024;
/// Files at least this big are hard-linked instead of copied when possible (FiveM only reads them).
const LINK_FROM_BYTES: u64 = 4 * 1024 * 1024;
const SEARCH_DEPTH: usize = 4;
/// Never part of a graphics pack: programs, scripts and shortcuts Windows would run.
const BLOCKED: &[&str] = &[
    "exe", "com", "scr", "pif", "cpl", "msi", "msp", "msc", "bat", "cmd", "ps1", "psm1", "psd1", "vb", "vbs", "vbe",
    "js", "jse", "ws", "wsf", "wsh", "wsc", "sct", "hta", "jar", "reg", "lnk", "url", "scf", "inf", "sys", "drv",
    "ocx", "application", "appref-ms", "gadget", "xbap", "settingcontent-ms", "library-ms", "searchconnector-ms", "xll",
    "appx", "appxbundle", "msix", "msixbundle", "diagcab", "py", "pyw", "pyz", "pyc", "chm", "hlp", "ps1xml", "ps2",
    "ps2xml", "psc1", "psc2", "msh", "msh1", "msh2", "mshxml", "msh1xml", "msh2xml", "mof", "iso", "img", "vhd", "vhdx",
];
/// FiveM's own code and pages live in `citizen`: a pack may only change game data there.
const CITIZEN_DATA: &[&str] = &[
    "dat", "xml", "meta", "ymt", "ytd", "ydr", "ydd", "yft", "ybn", "ycd", "ypt", "ytyp", "ymap", "ynv", "gfx", "rpf",
    "dds", "png", "jpg", "jpeg", "txt", "ini", "awc", "rel", "nametable", "ide",
];
/// Names Windows treats as devices, whatever the extension.
const DEVICE_NAMES: &[&str] = &[
    "con", "prn", "aux", "nul", "com1", "com2", "com3", "com4", "com5", "com6", "com7", "com8", "com9", "lpt1", "lpt2",
    "lpt3", "lpt4", "lpt5", "lpt6", "lpt7", "lpt8", "lpt9",
];
/// Code FiveM can load (ReShade's dxgi.dll): allowed, but the user is told.
const PROGRAMS: [&str; 2] = ["dll", "asi"];

#[derive(Debug, thiserror::Error)]
pub enum PackError {
    #[error("{0}")]
    Io(#[from] io::Error),
    #[error("That .zip file can't be opened ({0}). Download it again, or unpack it and choose the folder.")]
    Zip(#[from] zip::result::ZipError),
    #[error("No \"mods\", \"plugins\" or \"citizen\" folder was found in it. Make sure it's a FiveM graphics pack.")]
    NoContent,
    #[error("The pack contains a path that isn't allowed: {0}")]
    UnsafePath(String),
    #[error("It contains a file FClient won't install (programs, scripts and code aren't allowed here): {0}")]
    Blocked(String),
    #[error("The pack is too big (max {} GB, {} files).", MAX_BYTES / 1024 / 1024 / 1024, MAX_FILES)]
    TooBig,
    #[error("This zip unpacks to far more than its own size (or more than it says), which real packs never do. FClient didn't open it.")]
    Bomb,
    #[error("There isn't enough free disk space: it needs about {0:.1} GB, plus some room to spare.")]
    NoRoom(f64),
    #[error("There's no pack with that id.")]
    NotFound,
    #[error("Graphics mods are turned off. Turn them on first.")]
    ModsOff,
    #[error("A manifest is invalid: {0}")]
    Manifest(#[from] serde_json::Error),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Manifest {
    #[serde(default = "format_one")]
    pub format: u32,
    pub name: String,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub description: String,
    /// A picture in the pack's root (jpg/png/webp).
    #[serde(default)]
    pub preview: Option<String>,
}

fn format_one() -> u32 {
    1
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Pack {
    pub id: String,
    pub manifest: Manifest,
    pub files: usize,
    pub bytes: u64,
    /// Has DLL/ASI files (ReShade and the like): code FiveM loads. Only install packs you trust.
    pub has_programs: bool,
    pub has_reshade: bool,
    /// Has files in `mods` (game files such as .rpf).
    pub has_game_files: bool,
    pub touches_citizen: bool,
    pub preview_path: Option<PathBuf>,
}

/// The packs on this PC: `<data>\packs\<id>\`.
pub struct Library {
    root: PathBuf,
}

impl Library {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    pub fn list(&self) -> Vec<Pack> {
        let Ok(entries) = fs::read_dir(&self.root) else { return vec![] };
        let mut packs: Vec<Pack> = entries
            .flatten()
            .filter(|e| e.path().is_dir() && !e.file_name().to_string_lossy().starts_with('.'))
            .filter_map(|e| describe(&e.path()).ok())
            .collect();
        packs.sort_by_key(|a| a.manifest.name.to_lowercase());
        packs
    }

    pub fn get(&self, id: &str) -> Option<Pack> {
        if !is_safe_id(id) {
            return None;
        }
        describe(&self.root.join(id)).ok()
    }

    /// Adds a pack from a `.zip` or a folder. Checked completely before anything lands in the library.
    pub fn import(&self, source: &Path) -> Result<Pack, PackError> {
        let staging = self.root.join(format!(".staging-{}", Uuid::new_v4().simple()));
        let result = self.import_into(source, &staging);
        let _ = fs::remove_dir_all(&staging);
        result
    }

    fn import_into(&self, source: &Path, staging: &Path) -> Result<Pack, PackError> {
        fs::create_dir_all(staging)?;
        let is_zip = source.is_file() && source.extension().is_some_and(|e| e.eq_ignore_ascii_case("zip"));
        if is_zip {
            extract_zip(source, staging)?;
        } else if source.is_dir() {
            copy_tree_checked(source, staging)?;
        } else {
            return Err(PackError::NoContent);
        }

        let content = find_content_root(staging).ok_or(PackError::NoContent)?;
        let fallback = source.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "Graphics pack".into());
        let manifest = read_manifest(&content)?.unwrap_or(Manifest {
            format: 1,
            name: fallback,
            version: String::new(),
            author: String::new(),
            description: String::new(),
            preview: None,
        });
        self.store(&content, manifest)
    }

    /// Makes a pack of the mods installed in FiveM.app right now (e.g. NVE installed by hand), so it can be
    /// switched on and off like any other pack, or exported and shared. `citizen` isn't captured: it holds FiveM's
    /// own files too.
    pub fn capture(&self, app_folder: &Path, manifest: Manifest) -> Result<Pack, PackError> {
        let staging = self.root.join(format!(".staging-{}", Uuid::new_v4().simple()));
        let result = (|| {
            for root in ["mods", "plugins"] {
                let from = app_folder.join(root);
                if from.is_dir() {
                    copy_tree_checked(&from, &staging.join(root))?;
                }
            }
            if !ROOTS.iter().any(|r| staging.join(r).is_dir()) {
                return Err(PackError::NoContent);
            }
            self.store(&staging, manifest)
        })();
        let _ = fs::remove_dir_all(&staging);
        result
    }

    /// Moves checked content into the library under a new id.
    fn store(&self, content: &Path, mut manifest: Manifest) -> Result<Pack, PackError> {
        manifest.name = manifest.name.trim().chars().take(80).collect();
        if manifest.name.is_empty() {
            manifest.name = "Graphics pack".into();
        }
        let id = self.unique_id(&slug(&manifest.name));
        let target = self.root.join(&id);
        fs::create_dir_all(&target)?;
        for root in ROOTS {
            if content.join(root).is_dir() {
                fs::rename(content.join(root), target.join(root))?;
            }
        }
        // The preview picture comes along when it's a plain picture file next to the manifest.
        manifest.preview = manifest.preview.filter(|p| is_preview_name(p) && content.join(p).is_file());
        if let Some(preview) = &manifest.preview {
            fs::rename(content.join(preview), target.join(preview))?;
        }
        fs::write(target.join(MANIFEST), serde_json::to_vec_pretty(&manifest)?)?;
        describe(&target)
    }

    pub fn remove(&self, id: &str) -> Result<(), PackError> {
        if !is_safe_id(id) || !self.root.join(id).is_dir() {
            return Err(PackError::NotFound);
        }
        fs::remove_dir_all(self.root.join(id))?;
        Ok(())
    }

    /// Writes the pack as a `.zip` anyone can import (manifest, preview and content).
    pub fn export(&self, id: &str, destination: &Path) -> Result<(), PackError> {
        let pack = self.get(id).ok_or(PackError::NotFound)?;
        let dir = self.root.join(&pack.id);
        let mut zip = zip::ZipWriter::new(File::create(destination)?);
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated)
            .large_file(true);
        for file in walk(&dir)? {
            let relative = file.strip_prefix(&dir).map_err(|_| PackError::UnsafePath(file.display().to_string()))?;
            let name = relative.components().map(|c| c.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/");
            zip.start_file(name, options)?;
            io::copy(&mut File::open(&file)?, &mut zip)?;
        }
        zip.finish()?.flush()?;
        Ok(())
    }

    fn unique_id(&self, base: &str) -> String {
        let mut id = base.to_string();
        let mut n = 2;
        while self.root.join(&id).exists() {
            id = format!("{base}-{n}");
            n += 1;
        }
        id
    }
}

/// What's applied to FiveM.app, so it can be undone exactly.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Applied {
    pub id: String,
    pub name: String,
    pub applied_at: DateTime<Utc>,
    /// Files the pack wrote (relative to FiveM.app).
    pub written: Vec<String>,
    /// Files that were there before and were saved to `backup_dir` first.
    pub backed_up: Vec<String>,
    pub backup_dir: PathBuf,
}

/// Puts packs into FiveM.app and takes them out again.
pub struct Installer {
    app_folder: PathBuf,
    state_file: PathBuf,
    backups: PathBuf,
}

impl Installer {
    pub fn new(app_folder: impl Into<PathBuf>, data_dir: &Path) -> Self {
        Self { app_folder: app_folder.into(), state_file: data_dir.join("applied-pack.json"), backups: data_dir.join("pack-backups") }
    }

    pub fn applied(&self) -> Option<Applied> {
        serde_json::from_slice(&fs::read(&self.state_file).ok()?).ok()
    }

    /// Applies `pack` (taking off the one that's on first). FiveM must be closed.
    pub fn apply(&self, library: &Library, id: &str) -> Result<Applied, PackError> {
        let pack = library.get(id).ok_or(PackError::NotFound)?;
        if !mods_enabled(&self.app_folder) {
            return Err(PackError::ModsOff);
        }
        if self.applied().is_some() {
            self.restore()?;
        }

        let source = library.root.join(&pack.id);
        let files: Vec<String> = ROOTS
            .iter()
            .filter(|r| source.join(r).is_dir())
            .map(|r| walk(&source.join(r)))
            .collect::<io::Result<Vec<_>>>()?
            .into_iter()
            .flatten()
            .map(|f| relative_string(&source, &f))
            .collect::<Result<_, _>>()?;

        // 1. Save what would be overwritten. 2. Record the plan. 3. Copy. A crash in step 3 can still be undone.
        let backup_dir = self.backups.join(format!("{}-{}", Utc::now().format("%Y%m%d-%H%M%S"), pack.id));
        let mut backed_up = Vec::new();
        for relative in &files {
            let target = self.app_folder.join(relative);
            if target.is_file() {
                let saved = backup_dir.join(relative);
                fs::create_dir_all(saved.parent().expect("has a parent"))?;
                fs::copy(&target, &saved)?;
                backed_up.push(relative.clone());
            }
        }
        let applied = Applied {
            id: pack.id.clone(),
            name: pack.manifest.name.clone(),
            applied_at: Utc::now(),
            written: files.clone(),
            backed_up,
            backup_dir,
        };
        crate::store::save(&self.state_file, &applied)?;

        for relative in &files {
            let target = self.app_folder.join(relative);
            fs::create_dir_all(target.parent().expect("has a parent"))?;
            place(&source.join(relative), &target)?;
        }
        Ok(applied)
    }

    /// Takes the applied pack off: removes its files and puts back what they replaced. FiveM must be closed.
    pub fn restore(&self) -> Result<(), PackError> {
        let Some(applied) = self.applied() else { return Ok(()) };
        if !mods_enabled(&self.app_folder) {
            return Err(PackError::ModsOff);
        }
        for relative in &applied.written {
            check_relative(relative)?;
            let target = self.app_folder.join(relative);
            if target.is_file() {
                fs::remove_file(&target)?;
            }
        }
        for relative in &applied.backed_up {
            check_relative(relative)?;
            let saved = applied.backup_dir.join(relative);
            let target = self.app_folder.join(relative);
            if saved.is_file() {
                fs::create_dir_all(target.parent().expect("has a parent"))?;
                fs::copy(&saved, &target)?;
            }
        }
        remove_empty_dirs(&self.app_folder, &applied.written);
        fs::remove_file(&self.state_file)?;
        let _ = fs::remove_dir_all(&applied.backup_dir);
        Ok(())
    }
}

// ---------- graphics mods on/off (renaming the folders, as v1 did; nothing is deleted) ----------

const OFF: &str = ".off";

/// FiveM loads mods (the folders have their normal names).
pub fn mods_enabled(app_folder: &Path) -> bool {
    let off = ["mods", "plugins"].iter().any(|n| app_folder.join(format!("{n}{OFF}")).is_dir());
    let on_has_files = ["mods", "plugins"].iter().any(|n| has_files(&app_folder.join(n)));
    !off || on_has_files
}

/// Turns loading of graphics mods on or off by renaming `mods` and `plugins`. FiveM must be closed.
pub fn set_mods_enabled(app_folder: &Path, enabled: bool) -> io::Result<()> {
    for name in ["mods", "plugins"] {
        let (on, off) = (app_folder.join(name), app_folder.join(format!("{name}{OFF}")));
        let (from, to) = if enabled { (off, on) } else { (on, off) };
        if !from.is_dir() {
            continue;
        }
        if has_files(&to) {
            return Err(io::Error::other(format!(
                "Both \"{}\" and \"{}\" exist in FiveM.app. Move the files you want into one of them first.",
                from.file_name().unwrap_or_default().to_string_lossy(),
                to.file_name().unwrap_or_default().to_string_lossy()
            )));
        }
        if to.is_dir() {
            fs::remove_dir_all(&to)?; // An empty leftover.
        }
        fs::rename(&from, &to)?;
    }
    Ok(())
}

// ---------- helpers ----------

fn describe(dir: &Path) -> Result<Pack, PackError> {
    let manifest = read_manifest(dir)?.ok_or(PackError::NoContent)?;
    let mut pack = Pack {
        id: dir.file_name().map(|n| n.to_string_lossy().to_string()).ok_or(PackError::NotFound)?,
        preview_path: manifest.preview.as_ref().map(|p| dir.join(p)).filter(|p| p.is_file()),
        manifest,
        files: 0,
        bytes: 0,
        has_programs: false,
        has_reshade: false,
        has_game_files: false,
        touches_citizen: false,
    };
    for root in ROOTS {
        let folder = dir.join(root);
        if !folder.is_dir() {
            continue;
        }
        for file in walk(&folder)? {
            pack.files += 1;
            pack.bytes += file.metadata().map(|m| m.len()).unwrap_or(0);
            let name = file.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
            pack.has_programs |= extension_in(&file, &PROGRAMS);
            pack.has_reshade |= root == "plugins" && (name == "dxgi.dll" || name == "d3d11.dll" || name.starts_with("reshade"));
            pack.has_game_files |= root == "mods";
            pack.touches_citizen |= root == "citizen";
        }
    }
    Ok(pack)
}

fn read_manifest(dir: &Path) -> Result<Option<Manifest>, PackError> {
    match fs::read(dir.join(MANIFEST)) {
        Ok(bytes) => Ok(Some(serde_json::from_slice(&bytes)?)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}

/// The folder holding `mods`/`plugins`/`citizen`: the top, or one a few levels down (zips often wrap a folder).
pub(crate) fn find_content_root(top: &Path) -> Option<PathBuf> {
    let mut queue = vec![(top.to_path_buf(), 0)];
    while !queue.is_empty() {
        let (dir, depth) = queue.remove(0);
        if ROOTS.iter().any(|r| dir.join(r).is_dir()) {
            return Some(dir);
        }
        if depth < SEARCH_DEPTH {
            let mut children: Vec<_> = fs::read_dir(&dir).ok()?.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
            children.sort();
            queue.extend(children.into_iter().map(|c| (c, depth + 1)));
        }
    }
    None
}

/// Big zips that unpack to more than this many times their size aren't packs (game files hardly compress).
const MAX_RATIO: u64 = 100;
const RATIO_FROM_BYTES: u64 = 1024 * 1024 * 1024;
/// Left free on the drive after unpacking, for Windows and FiveM.
const ROOM_LEFT: u64 = 2 * 1024 * 1024 * 1024;

fn looks_like_bomb(unpacked: u64, packed: u64) -> bool {
    unpacked > RATIO_FROM_BYTES && unpacked / packed.max(1) > MAX_RATIO
}

/// Refuses when the drive holding `dir` can't take `bytes` more and still keep some room.
fn check_room(dir: &Path, bytes: u64) -> Result<(), PackError> {
    match crate::drives::free_space(dir) {
        Some(free) if bytes.saturating_add(ROOM_LEFT) > free => Err(PackError::NoRoom(bytes as f64 / 1024f64.powi(3))),
        _ => Ok(()),
    }
}

pub(crate) fn extract_zip(source: &Path, staging: &Path) -> Result<(), PackError> {
    let mut archive = zip::ZipArchive::new(File::open(source)?)?;
    if archive.len() > MAX_FILES {
        return Err(PackError::TooBig);
    }
    // What the zip says it unpacks to. Checked against the drive and the zip's own size before anything is written,
    // and what's really written may not go past it (sizes can lie).
    let limit = archive.decompressed_size().map_or(MAX_BYTES, |size| u64::try_from(size).unwrap_or(u64::MAX));
    if limit > MAX_BYTES {
        return Err(PackError::TooBig);
    }
    if looks_like_bomb(limit, source.metadata()?.len()) {
        return Err(PackError::Bomb);
    }
    check_room(staging, limit)?;
    let mut total: u64 = 0;
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i)?;
        let name = entry.name()?.to_string();
        let relative = entry.enclosed_name().ok_or_else(|| PackError::UnsafePath(name.clone()))?;
        if entry.is_dir() {
            continue;
        }
        check_file_name(&relative)?;
        let target = staging.join(&relative);
        fs::create_dir_all(target.parent().expect("has a parent"))?;
        // The declared size can lie (zip bombs): count what's actually written.
        let left = limit.saturating_sub(total);
        let written = io::copy(&mut (&mut entry).take(left + 1), &mut File::create(&target)?)?;
        total += written;
        if total > limit {
            return Err(PackError::Bomb);
        }
    }
    Ok(())
}

fn copy_tree_checked(from: &Path, to: &Path) -> Result<(), PackError> {
    let files = walk(from)?;
    if files.len() > MAX_FILES {
        return Err(PackError::TooBig);
    }
    // Everything is checked (names, size, room on the drive) before anything is copied.
    let mut total = 0;
    for file in &files {
        let relative = file.strip_prefix(from).map_err(|_| PackError::UnsafePath(file.display().to_string()))?;
        check_file_name(relative)?;
        total += file.metadata()?.len();
        if total > MAX_BYTES {
            return Err(PackError::TooBig);
        }
    }
    fs::create_dir_all(to)?;
    check_room(to, total)?;
    for file in files {
        let relative = file.strip_prefix(from).map_err(|_| PackError::UnsafePath(file.display().to_string()))?;
        let target = to.join(relative);
        fs::create_dir_all(target.parent().expect("has a parent"))?;
        fs::copy(&file, &target)?;
    }
    Ok(())
}

/// Every file under `dir` (symlinks are not followed).
pub(crate) fn walk(dir: &Path) -> io::Result<Vec<PathBuf>> {
    let mut files = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(current) = stack.pop() {
        for entry in fs::read_dir(&current)? {
            let entry = entry?;
            let kind = entry.file_type()?;
            if kind.is_dir() {
                stack.push(entry.path());
            } else if kind.is_file() {
                files.push(entry.path());
            }
        }
    }
    files.sort();
    Ok(files)
}

/// Large files are hard-linked when the library and FiveM are on the same drive (no second copy of several GB);
/// small ones (ReShade writes its .ini) are copied.
fn place(source: &Path, target: &Path) -> io::Result<()> {
    if target.exists() {
        fs::remove_file(target)?;
    }
    if source.metadata()?.len() >= LINK_FROM_BYTES && fs::hard_link(source, target).is_ok() {
        return Ok(());
    }
    fs::copy(source, target).map(|_| ())
}

fn relative_string(base: &Path, file: &Path) -> Result<String, PackError> {
    let relative = file.strip_prefix(base).map_err(|_| PackError::UnsafePath(file.display().to_string()))?;
    let text = relative.components().map(|c| c.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/");
    check_relative(&text)?;
    Ok(text)
}

/// A path inside FiveM.app that a pack may touch: under mods/plugins/citizen, no `..`, no drive or root.
fn check_relative(relative: &str) -> Result<(), PackError> {
    let path = Path::new(relative);
    let mut components = path.components();
    let first_ok = matches!(components.next(), Some(Component::Normal(c)) if ROOTS.iter().any(|r| c.eq_ignore_ascii_case(r)));
    if !first_ok || !components.all(|c| matches!(c, Component::Normal(_))) {
        return Err(PackError::UnsafePath(relative.to_string()));
    }
    check_file_name(path)
}

pub(crate) fn check_file_name(path: &Path) -> Result<(), PackError> {
    let (mut in_citizen, mut in_plugins) = (false, false);
    for component in path.components() {
        let Component::Normal(part) = component else { return Err(PackError::UnsafePath(path.display().to_string())) };
        let part = part.to_string_lossy();
        if !plain_name(&part) {
            return Err(PackError::UnsafePath(path.display().to_string()));
        }
        in_citizen |= part.eq_ignore_ascii_case("citizen");
        in_plugins |= part.eq_ignore_ascii_case("plugins");
    }
    let blocked = extension_in(path, BLOCKED)
        || (in_citizen && !extension_in(path, CITIZEN_DATA))
        // Code FiveM loads (ReShade's dxgi.dll) only where FiveM loads it from.
        || (!in_plugins && extension_in(path, &PROGRAMS));
    if blocked {
        return Err(PackError::Blocked(path.display().to_string()));
    }
    Ok(())
}

/// A file or folder name Windows stores as written: no trailing dot or space (`setup.exe.` would become
/// `setup.exe`), no `:` (a hidden stream), no device name, nothing Windows can't have in a name.
pub(crate) fn plain_name(part: &str) -> bool {
    let stem = part.split('.').next().unwrap_or("").trim_end().to_ascii_lowercase();
    !part.is_empty()
        && !part.ends_with(['.', ' '])
        && !part.chars().any(|c| c.is_control() || matches!(c, ':' | '<' | '>' | '"' | '|' | '?' | '*' | '\\'))
        && !DEVICE_NAMES.contains(&stem.as_str())
}

pub(crate) fn extension_in(path: &Path, list: &[&str]) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| list.iter().any(|x| e.eq_ignore_ascii_case(x)))
}

pub(crate) fn has_files(dir: &Path) -> bool {
    walk(dir).is_ok_and(|f| !f.is_empty())
}

fn remove_empty_dirs(app_folder: &Path, written: &[String]) {
    let mut dirs: HashSet<PathBuf> = HashSet::new();
    for relative in written {
        let mut path = Path::new(relative).parent();
        while let Some(p) = path.filter(|p| !p.as_os_str().is_empty()) {
            dirs.insert(p.to_path_buf());
            path = p.parent();
        }
    }
    let mut dirs: Vec<_> = dirs.into_iter().collect();
    dirs.sort_by_key(|d| std::cmp::Reverse(d.components().count()));
    for dir in dirs {
        if dir.components().count() > 1 {
            let _ = fs::remove_dir(app_folder.join(dir)); // Only succeeds when empty.
        }
    }
}

fn is_preview_name(name: &str) -> bool {
    let path = Path::new(name);
    path.components().count() == 1 && extension_in(path, &["jpg", "jpeg", "png", "webp"])
}

fn is_safe_id(id: &str) -> bool {
    !id.is_empty() && !id.starts_with('.') && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

fn slug(name: &str) -> String {
    let mut slug = String::new();
    for c in name.to_lowercase().chars() {
        if c.is_ascii_alphanumeric() {
            slug.push(c);
        } else if !slug.ends_with('-') && !slug.is_empty() {
            slug.push('-');
        }
    }
    let slug = slug.trim_end_matches('-').chars().take(40).collect::<String>();
    if slug.is_empty() { "pack".into() } else { slug }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(path: &Path, text: &str) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    /// A FiveM.app with one original file that a pack will replace.
    fn fivem() -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let app = dir.path().join("FiveM.app");
        write(&app.join("citizen/common/data/visualsettings.dat"), "original");
        (dir, app)
    }

    fn sample_pack(dir: &Path) -> PathBuf {
        let source = dir.join("Sunset Grade v1");
        write(&source.join("inner/mods/sunset.rpf"), "rpf");
        write(&source.join("inner/plugins/dxgi.dll"), "reshade");
        write(&source.join("inner/plugins/ReShade.ini"), "[GENERAL]");
        write(&source.join("inner/citizen/common/data/visualsettings.dat"), "sunset");
        write(&source.join("inner/fclient-pack.json"), r#"{ "name": "Sunset Grade", "author": "Amy", "preview": "preview.png" }"#);
        write(&source.join("inner/preview.png"), "png");
        source
    }

    #[test]
    fn imports_a_folder_with_its_manifest() {
        let dir = tempfile::tempdir().unwrap();
        let library = Library::new(dir.path().join("packs"));
        let pack = library.import(&sample_pack(dir.path())).unwrap();
        assert_eq!(pack.id, "sunset-grade");
        assert_eq!(pack.manifest.author, "Amy");
        assert_eq!(pack.files, 4);
        assert!(pack.has_programs && pack.has_reshade && pack.has_game_files && pack.touches_citizen);
        assert!(pack.preview_path.is_some());
        // Same name again: a new id, never overwritten.
        assert_eq!(library.import(&sample_pack(dir.path())).unwrap().id, "sunset-grade-2");
        assert_eq!(library.list().len(), 2);
    }

    #[test]
    fn apply_switch_and_restore_put_everything_back() {
        let (dir, app) = fivem();
        let library = Library::new(dir.path().join("packs"));
        let pack = library.import(&sample_pack(dir.path())).unwrap();
        let other_source = dir.path().join("Other");
        write(&other_source.join("mods/other.rpf"), "other");
        let other = library.import(&other_source).unwrap();
        let installer = Installer::new(&app, dir.path());

        let applied = installer.apply(&library, &pack.id).unwrap();
        assert_eq!(applied.backed_up, vec!["citizen/common/data/visualsettings.dat"]);
        assert_eq!(fs::read_to_string(app.join("citizen/common/data/visualsettings.dat")).unwrap(), "sunset");
        assert!(app.join("plugins/dxgi.dll").is_file());

        // Switching takes the first one off completely.
        installer.apply(&library, &other.id).unwrap();
        assert!(!app.join("plugins/dxgi.dll").exists());
        assert!(!app.join("mods/sunset.rpf").exists());
        assert_eq!(fs::read_to_string(app.join("citizen/common/data/visualsettings.dat")).unwrap(), "original");
        assert!(app.join("mods/other.rpf").is_file());

        installer.restore().unwrap();
        assert!(installer.applied().is_none());
        assert!(!app.join("mods/other.rpf").exists());
        assert!(app.join("mods").read_dir().unwrap().next().is_none(), "nothing of the packs is left");
        assert_eq!(fs::read_to_string(app.join("citizen/common/data/visualsettings.dat")).unwrap(), "original");
    }

    #[test]
    fn zip_bombs_and_full_drives_are_refused_up_front() {
        assert!(!looks_like_bomb(500 * 1024 * 1024, 1024), "small packs aren't judged on their ratio");
        assert!(!looks_like_bomb(8 * 1024 * 1024 * 1024, 3 * 1024 * 1024 * 1024), "a real texture pack");
        assert!(looks_like_bomb(40 * 1024 * 1024 * 1024, 40 * 1024 * 1024));
        let dir = tempfile::tempdir().unwrap();
        assert!(check_room(dir.path(), 1024).is_ok());
        assert!(matches!(check_room(dir.path(), u64::MAX / 2), Err(PackError::NoRoom(_))));
    }

    #[test]
    fn programs_and_escaping_paths_are_refused() {
        let dir = tempfile::tempdir().unwrap();
        let library = Library::new(dir.path().join("packs"));
        let bad = dir.path().join("bad");
        write(&bad.join("mods/x.rpf"), "x");
        write(&bad.join("mods/setup.exe"), "MZ");
        assert!(matches!(library.import(&bad), Err(PackError::Blocked(_))));
        assert!(library.list().is_empty(), "nothing lands in the library");

        assert!(check_relative("mods/../../Windows/x.dll").is_err());
        assert!(check_relative("C:/Windows/x.dll").is_err());
        assert!(check_relative("data/x.dat").is_err());
        assert!(check_relative("plugins/reshade-shaders/x.fx").is_ok());

        // Tricks Windows would turn into a program, a hidden stream or a device.
        for bad in ["mods/setup.exe.", "mods/setup.exe ", "mods/x.rpf:evil.exe", "mods/nul.rpf", "mods/CON", "mods/a?.rpf"] {
            assert!(check_relative(bad).is_err(), "{bad}");
        }
        for blocked in ["mods/help.hta", "mods/go.lnk", "plugins/x.jar", "mods/tweak.reg", "mods/x.PS1"] {
            assert!(matches!(check_relative(blocked), Err(PackError::Blocked(_))), "{blocked}");
        }
        // Code or pages in FiveM's own folder, even ReShade-style; programs outside plugins.
        for code in [
            "citizen/dxgi.dll", "citizen/common/x.asi", "citizen/scripting/lua/x.lua", "citizen/ui/app.html",
            "citizen/x.json", "citizen/x.wasm", "citizen/noextension", "mods/x.dll", "mods/x.settingcontent-ms",
            "plugins/x.library-ms", "mods/x.chm",
        ] {
            assert!(matches!(check_relative(code), Err(PackError::Blocked(_))), "{code}");
        }
        assert!(check_relative("citizen/common/data/visualsettings.dat").is_ok());
        assert!(check_relative("citizen/common/data/timecycle/w_sunny.xml").is_ok());
        assert!(check_relative("plugins/dxgi.dll").is_ok());
        assert!(check_relative("plugins/x.asi").is_ok());
        assert!(check_relative("mods/console.rpf").is_ok(), "only the exact device name");
    }

    #[test]
    fn zip_round_trip_and_zip_slip() {
        let dir = tempfile::tempdir().unwrap();
        let library = Library::new(dir.path().join("packs"));
        let pack = library.import(&sample_pack(dir.path())).unwrap();
        let zip_path = dir.path().join("export.zip");
        library.export(&pack.id, &zip_path).unwrap();
        library.remove(&pack.id).unwrap();
        let again = library.import(&zip_path).unwrap();
        assert_eq!(again.manifest.name, "Sunset Grade");
        assert_eq!(again.files, 4);

        let evil = dir.path().join("evil.zip");
        let mut zip = zip::ZipWriter::new(File::create(&evil).unwrap());
        zip.start_file("../../escape.txt", zip::write::SimpleFileOptions::default()).unwrap();
        zip.write_all(b"x").unwrap();
        zip.finish().unwrap();
        assert!(matches!(library.import(&evil), Err(PackError::UnsafePath(_))));
        assert!(!dir.path().join("escape.txt").exists());
    }

    #[test]
    fn capture_turns_installed_mods_into_a_pack() {
        let (dir, app) = fivem();
        write(&app.join("mods/nve.rpf"), "nve");
        let library = Library::new(dir.path().join("packs"));
        let manifest = Manifest { format: 1, name: "My NVE".into(), version: String::new(), author: "me".into(), description: String::new(), preview: None };
        let pack = library.capture(&app, manifest).unwrap();
        assert_eq!((pack.id.as_str(), pack.files), ("my-nve", 1));
        assert!(app.join("mods/nve.rpf").is_file(), "capturing doesn't move anything out of FiveM");
    }

    #[test]
    fn mods_off_and_on_by_renaming() {
        let (_dir, app) = fivem();
        write(&app.join("mods/x.rpf"), "x");
        assert!(mods_enabled(&app));
        set_mods_enabled(&app, false).unwrap();
        assert!(!mods_enabled(&app) && app.join("mods.off/x.rpf").is_file());
        set_mods_enabled(&app, true).unwrap();
        assert!(mods_enabled(&app) && app.join("mods/x.rpf").is_file());
    }

    #[test]
    fn slugs_and_ids() {
        assert_eq!(slug("  Sunset Grade (v2)!"), "sunset-grade-v2");
        assert_eq!(slug("ÆØÅ"), "pack");
        assert!(!is_safe_id("../x"));
        assert!(is_safe_id("sunset-grade-2"));
    }
}
