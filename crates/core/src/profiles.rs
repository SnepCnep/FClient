//! Settings profiles: snapshots of FiveM's settings files you can save, apply, export and import; quick graphics
//! presets; FiveM's update channel. Files are only written while FiveM is closed, after a backup.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use regex::Regex;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use uuid::Uuid;

use crate::fivem::FiveMInstall;

/// Where a profile's items live on this PC.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Targets {
    /// `%APPDATA%\CitizenFX` (fivem.cfg, gta5_settings.xml, kvs).
    pub citizen: PathBuf,
    /// The install's `FiveM.app` (CitizenFX.ini).
    pub app_folder: PathBuf,
}

/// Item ids: `fivemCfg` (fivem.cfg), `graphics` (gta5_settings.xml), `kvs` (folder), `citizenIni` (CitizenFX.ini).
pub const ITEMS: [&str; 4] = ["fivemCfg", "graphics", "kvs", "citizenIni"];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Profile {
    pub id: String,
    pub name: String,
    pub notes: String,
    pub created_at: DateTime<Utc>,
    pub items: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Preset {
    Low,
    Medium,
    High,
}

impl Targets {
    /// The settings places for an install: `%APPDATA%\CitizenFX` and its `CitizenFX.ini`. None for the current
    /// Enhanced client, which keeps its settings elsewhere (writing these files would change Legacy's settings).
    pub fn for_install(install: &FiveMInstall) -> Option<Targets> {
        if !install.uses_citizenfx() {
            return None;
        }
        let appdata = std::env::var_os("APPDATA").filter(|d| !d.is_empty())?;
        Some(Targets { citizen: PathBuf::from(appdata).join("CitizenFX"), app_folder: install.app_folder() })
    }

    /// Where an item lives, and the file or folder name it has inside a profile's `files` folder.
    fn item(&self, id: &str) -> Option<(PathBuf, &'static str)> {
        Some(match id {
            "fivemCfg" => (self.citizen.join("fivem.cfg"), "fivem.cfg"),
            "graphics" => (self.citizen.join("gta5_settings.xml"), "gta5_settings.xml"),
            "kvs" => (self.citizen.join("kvs"), "kvs"),
            "citizenIni" => (self.app_folder.join("CitizenFX.ini"), "CitizenFX.ini"),
            _ => return None,
        })
    }
}

const MAX_NAME: usize = 60;
const MAX_ZIP: u64 = 5 * 1024 * 1024;
/// The only entries an exported profile holds (kvs and CitizenFX.ini are specific to one PC).
const SHARED: [(&str, &str); 2] = [("fivemCfg", "fivem.cfg"), ("graphics", "gta5_settings.xml")];

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

/// Ids are folder names, so only plain ones are accepted.
fn profile_dir(dir: &Path, id: &str) -> Result<PathBuf, String> {
    if id.is_empty() || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
        return Err("That profile doesn't exist.".into());
    }
    Ok(dir.join(id))
}

fn read_profile(folder: &Path) -> Option<Profile> {
    serde_json::from_slice(&fs::read(folder.join("profile.json")).ok()?).ok()
}

fn copy_path(from: &Path, to: &Path) -> Result<(), String> {
    if from.is_dir() {
        fs::create_dir_all(to).map_err(err)?;
        for entry in fs::read_dir(from).map_err(err)?.flatten() {
            copy_path(&entry.path(), &to.join(entry.file_name()))?;
        }
    } else {
        if let Some(parent) = to.parent() {
            fs::create_dir_all(parent).map_err(err)?;
        }
        fs::copy(from, to).map_err(err)?;
    }
    Ok(())
}

fn remove_path(path: &Path) -> Result<(), String> {
    if path.is_dir() {
        fs::remove_dir_all(path).map_err(err)
    } else if path.exists() {
        fs::remove_file(path).map_err(err)
    } else {
        Ok(())
    }
}

/// A new `settings-<stamp>` folder in `backups`, with copies of `files`.
fn backup(backups: &Path, files: &[PathBuf]) -> Result<PathBuf, String> {
    let stamp = chrono::Local::now().format("settings-%Y-%m-%d_%H-%M-%S").to_string();
    let mut folder = backups.join(&stamp);
    let mut n = 2;
    while folder.exists() {
        folder = backups.join(format!("{stamp}-{n}"));
        n += 1;
    }
    fs::create_dir_all(&folder).map_err(err)?;
    for file in files.iter().filter(|f| f.exists()) {
        copy_path(file, &folder.join(file.file_name().unwrap_or_default()))?;
    }
    Ok(folder)
}

/// Sorted by name, broken folders skipped.
pub fn list(dir: &Path) -> Vec<Profile> {
    let mut all: Vec<Profile> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| read_profile(&e.path()))
        .collect();
    all.sort_by_key(|p| p.name.to_lowercase());
    all
}

/// Items present on this PC.
pub fn available(targets: &Targets) -> Vec<String> {
    ITEMS.iter().filter(|id| targets.item(id).is_some_and(|(p, _)| p.exists())).map(|id| id.to_string()).collect()
}

fn clean_name(name: &str) -> Result<String, String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("Give the profile a name.".into());
    }
    if name.chars().count() > MAX_NAME {
        return Err(format!("The name can have at most {MAX_NAME} characters."));
    }
    Ok(name.to_string())
}

/// `name`, or `name (2)`, `name (3)`… when taken.
fn unique_name(dir: &Path, name: &str) -> String {
    let taken: Vec<String> = list(dir).into_iter().map(|p| p.name.to_lowercase()).collect();
    let mut candidate = name.to_string();
    let mut n = 2;
    while taken.contains(&candidate.to_lowercase()) {
        candidate = format!("{name} ({n})");
        n += 1;
    }
    candidate
}

/// Creates the profile folder; `fill` puts the files into its `files` folder.
fn create(dir: &Path, name: &str, notes: &str, items: Vec<String>, fill: impl FnOnce(&Path) -> Result<(), String>) -> Result<Profile, String> {
    let profile = Profile {
        id: Uuid::new_v4().simple().to_string(),
        name: unique_name(dir, name),
        notes: notes.trim().to_string(),
        created_at: Utc::now(),
        items,
    };
    let folder = dir.join(&profile.id);
    let files = folder.join("files");
    let result = fs::create_dir_all(&files).map_err(err).and_then(|_| fill(&files)).and_then(|_| {
        let json = serde_json::to_vec_pretty(&profile).map_err(err)?;
        fs::write(folder.join("profile.json"), json).map_err(err)
    });
    if let Err(e) = result {
        let _ = fs::remove_dir_all(&folder);
        return Err(e);
    }
    Ok(profile)
}

pub fn save(dir: &Path, targets: &Targets, name: &str, notes: &str, items: &[String]) -> Result<Profile, String> {
    let name = clean_name(name)?;
    let mut chosen: Vec<(String, PathBuf, &'static str)> = Vec::new();
    for id in items {
        if let Some((path, file)) = targets.item(id) {
            if path.exists() && !chosen.iter().any(|(i, ..)| i == id) {
                chosen.push((id.clone(), path, file));
            }
        }
    }
    if chosen.is_empty() {
        return Err("None of those settings exist on this PC yet. Start FiveM once, then try again.".into());
    }
    let ids = chosen.iter().map(|(i, ..)| i.clone()).collect();
    create(dir, &name, notes, ids, |files| {
        for (_, path, file) in &chosen {
            copy_path(path, &files.join(file))?;
        }
        Ok(())
    })
}

/// Backs up the current files to a new folder in `backups` (returned), then writes the profile's.
pub fn apply(dir: &Path, targets: &Targets, id: &str, backups: &Path) -> Result<PathBuf, String> {
    let folder = profile_dir(dir, id)?;
    let profile = read_profile(&folder).ok_or("That profile doesn't exist.")?;
    let parts: Vec<(PathBuf, PathBuf)> = profile
        .items
        .iter()
        .filter_map(|i| targets.item(i))
        .map(|(path, file)| (folder.join("files").join(file), path))
        .filter(|(stored, _)| stored.exists())
        .collect();
    let backup_folder = backup(backups, &parts.iter().map(|(_, p)| p.clone()).collect::<Vec<_>>())?;
    for (stored, path) in parts {
        remove_path(&path).map_err(|e| format!("Couldn't replace {}: {e}", path.display()))?;
        copy_path(&stored, &path)?;
    }
    Ok(backup_folder)
}

pub fn delete(dir: &Path, id: &str) -> Result<(), String> {
    let folder = profile_dir(dir, id)?;
    if !folder.join("profile.json").is_file() {
        return Err("That profile doesn't exist.".into());
    }
    fs::remove_dir_all(folder).map_err(err)
}

/// A zip with `profile.json` and the shareable files only.
pub fn export_zip(dir: &Path, id: &str, to: &Path) -> Result<(), String> {
    let folder = profile_dir(dir, id)?;
    let mut profile = read_profile(&folder).ok_or("That profile doesn't exist.")?;
    let shared: Vec<(&str, &str)> =
        SHARED.iter().copied().filter(|(i, f)| profile.items.iter().any(|x| x == i) && folder.join("files").join(f).is_file()).collect();
    if shared.is_empty() {
        return Err("This profile has no keybinds or graphics settings to share.".into());
    }
    profile.items = shared.iter().map(|(i, _)| i.to_string()).collect();
    let options = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    let mut zip = zip::ZipWriter::new(File::create(to).map_err(err)?);
    zip.start_file("profile.json", options).map_err(err)?;
    zip.write_all(&serde_json::to_vec_pretty(&profile).map_err(err)?).map_err(err)?;
    for (_, file) in shared {
        zip.start_file(format!("files/{file}"), options).map_err(err)?;
        zip.write_all(&fs::read(folder.join("files").join(file)).map_err(err)?).map_err(err)?;
    }
    zip.finish().map_err(err)?;
    Ok(())
}

#[derive(Deserialize)]
struct Manifest {
    #[serde(default)]
    name: String,
    #[serde(default)]
    notes: String,
}

/// Reads a shared profile into a new one. Only three entries are ever read, by exact name; it is not applied.
pub fn import_zip(dir: &Path, from: &Path) -> Result<Profile, String> {
    let bad = || "That isn't a settings profile from FClient.".to_string();
    if fs::metadata(from).map_err(err)?.len() > MAX_ZIP {
        return Err("That file is too big to be a settings profile.".into());
    }
    let mut zip = zip::ZipArchive::new(File::open(from).map_err(err)?).map_err(|_| bad())?;
    let mut budget = MAX_ZIP;
    let mut read = |name: &str| -> Result<Option<Vec<u8>>, String> {
        let Ok(entry) = zip.by_name(name) else { return Ok(None) };
        let mut data = Vec::new();
        entry.take(budget + 1).read_to_end(&mut data).map_err(|_| bad())?;
        if data.len() as u64 > budget {
            return Err("That file is too big to be a settings profile.".into());
        }
        budget -= data.len() as u64;
        Ok(Some(data))
    };
    let manifest: Manifest = serde_json::from_slice(&read("profile.json")?.ok_or_else(bad)?).map_err(|_| bad())?;
    let mut found: Vec<(&str, &str, Vec<u8>)> = Vec::new();
    for (item, file) in SHARED {
        if let Some(data) = read(&format!("files/{file}"))? {
            found.push((item, file, data));
        }
    }
    if found.is_empty() {
        return Err(bad());
    }
    let name: String = manifest.name.trim().chars().take(MAX_NAME).collect();
    let name = if name.trim().is_empty() {
        from.file_stem().map(|s| s.to_string_lossy().chars().take(MAX_NAME).collect()).unwrap_or_else(|| "Imported profile".into())
    } else {
        name.trim().to_string()
    };
    let mut notes: String = manifest.notes.chars().take(1000).collect();
    // FiveM runs fivem.cfg as console commands when it starts: from someone else's profile only settings and
    // keybinds come along, never a line that connects, quits or runs other files.
    for (item, _, data) in &mut found {
        if *item == "fivemCfg" {
            let (safe, dropped) = safe_fivem_cfg(data);
            *data = safe;
            if dropped > 0 {
                notes = format!("{notes}\n(FClient left out {dropped} line(s) of fivem.cfg that would run commands.)").trim().to_string();
            }
        }
    }
    let items = found.iter().map(|(i, ..)| i.to_string()).collect();
    create(dir, &name, &notes, items, |files| {
        for (_, file, data) in &found {
            fs::write(files.join(file), data).map_err(err)?;
        }
        Ok(())
    })
}

/// Commands a bound key may never run from an imported profile.
const BIND_DENIED: &[&str] = &[
    "connect", "disconnect", "reconnect", "quit", "exit", "exec", "execute", "alias", "wait", "vstr", "cmd", "set", "seta",
    "sets", "setr", "toggle", "loadlevel", "bind", "rbind", "unbind", "unbindall", "nui_devtools",
];

/// The lines of a fivem.cfg that only set a setting or bind a key to a plain command: `set(a) name value`,
/// `(r)bind device key "command"`, `unbind device key`, comments and blank lines. Returns them and how many lines
/// were left out. A line with `;`, a control character (a lone `\r` too) or anything but plain ASCII goes whole,
/// comments included: FiveM may read those as two commands.
fn safe_fivem_cfg(data: &[u8]) -> (Vec<u8>, usize) {
    let text = String::from_utf8_lossy(data);
    let name = |s: &str| !s.is_empty() && s.len() <= 64 && s.chars().all(|c| c.is_ascii_alphanumeric() || "_.:-".contains(c));
    let mut kept = Vec::new();
    let mut dropped = 0;
    for line in text.lines() {
        let trimmed = line.trim();
        let words: Vec<&str> = trimmed.split_whitespace().collect();
        let plain = !line.chars().any(|c| c == ';' || !(c == '\t' || (' '..='~').contains(&c)));
        let safe = plain
            && (trimmed.is_empty()
                || trimmed.starts_with("//")
                || trimmed.starts_with('#')
                || match words.first().map(|w| w.to_ascii_lowercase()).as_deref() {
                    Some("set" | "seta") => words.len() >= 2 && name(words[1]),
                    Some("unbind") => words.len() == 3,
                    Some("bind" | "rbind") if words.len() >= 4 => {
                        let command = words[3..].join(" ");
                        let first = command.trim_matches('"').trim_start_matches(['+', '-']).split_whitespace().next().unwrap_or("").to_ascii_lowercase();
                        name(&first) && !BIND_DENIED.contains(&first.as_str())
                    }
                    _ => false,
                });
        if safe {
            kept.push(line);
        } else {
            dropped += 1;
        }
    }
    let mut out = kept.join("\r\n");
    if !out.is_empty() {
        out.push_str("\r\n");
    }
    (out.into_bytes(), dropped)
}

/// Values for the `<graphics>` element, in v1's table (a few like quality, plus the fixed ones).
fn preset_values(preset: Preset) -> Vec<(&'static str, &'static str)> {
    let pick = |low, medium, high| match preset {
        Preset::Low => low,
        Preset::Medium => medium,
        Preset::High => high,
    };
    let q = pick("0", "1", "2");
    let on = pick("false", "true", "true");
    let density = pick("0.500000", "0.750000", "1.000000");
    let mut v = vec![];
    for name in ["TextureQuality", "ShaderQuality", "ShadowQuality", "ReflectionQuality", "ParticleQuality", "WaterQuality", "GrassQuality", "PostFX", "Tessellation", "SSAO", "Shadow_SoftShadows"] {
        v.push((name, q));
    }
    v.push(("AnisotropicFiltering", pick("4", "8", "16")));
    v.push(("LodScale", pick("0.000000", "0.500000", "1.000000")));
    v.push(("PedLodBias", pick("0.000000", "0.200000", "0.200000")));
    for name in ["CityDensity", "PedVarietyMultiplier", "VehicleVarietyMultiplier"] {
        v.push((name, density));
    }
    for name in ["Shadow_ParticleShadows", "Reflection_MipBlur", "Lighting_FogVolumes"] {
        v.push((name, on));
    }
    v.extend([("UltraShadows_Enabled", "false"), ("Shadow_LongShadows", "false"), ("MSAA", "0"), ("FXAA_Enabled", "true")]);
    v
}

/// The byte range of what's inside `<graphics>…</graphics>`.
fn graphics_range(xml: &str) -> Option<(usize, usize)> {
    let open = Regex::new(r"<graphics\s*>").ok()?.find(xml)?.end();
    let close = xml[open..].find("</graphics>")? + open;
    Some((open, close))
}

fn value_regex(name: &str) -> Regex {
    Regex::new(&format!(r#"(<{}\s[^>]*?\bvalue\s*=\s*")([^"]*)(")"#, regex::escape(name))).expect("valid pattern")
}

fn graphics_file(targets: &Targets) -> PathBuf {
    targets.citizen.join("gta5_settings.xml")
}

/// The preset gta5_settings.xml matches now, if any.
pub fn current_preset(targets: &Targets) -> Option<Preset> {
    let xml = fs::read_to_string(graphics_file(targets)).ok()?;
    let (start, end) = graphics_range(&xml)?;
    let inner = &xml[start..end];
    [Preset::Low, Preset::Medium, Preset::High].into_iter().find(|&preset| {
        preset_values(preset).iter().all(|(name, want)| {
            let Some(caps) = value_regex(name).captures(inner) else { return false };
            let have = caps[2].trim();
            match (have.parse::<f64>(), want.parse::<f64>()) {
                (Ok(a), Ok(b)) => (a - b).abs() < 1e-6,
                _ => have.eq_ignore_ascii_case(want),
            }
        })
    })
}

/// Backs up gta5_settings.xml, then changes only the preset's values inside `<graphics>`.
pub fn apply_preset(targets: &Targets, preset: Preset, backups: &Path) -> Result<PathBuf, String> {
    let file = graphics_file(targets);
    if !file.is_file() {
        return Err("FiveM's graphics settings don't exist yet. Start FiveM once, then try again.".into());
    }
    let xml = String::from_utf8(fs::read(&file).map_err(err)?).map_err(|_| "FiveM's graphics settings file is damaged.".to_string())?;
    let (start, end) = graphics_range(&xml).ok_or("FiveM's graphics settings file has an unknown format.")?;
    let mut inner = xml[start..end].to_string();
    for (name, value) in preset_values(preset) {
        inner = value_regex(name).replace(&inner, |c: &regex::Captures| format!("{}{}{}", &c[1], value, &c[3])).into_owned();
    }
    let backup_folder = backup(backups, std::slice::from_ref(&file))?;
    fs::write(&file, format!("{}{}{}", &xml[..start], inner, &xml[end..])).map_err(err)?;
    Ok(backup_folder)
}

fn ini_file(targets: &Targets) -> PathBuf {
    targets.app_folder.join("CitizenFX.ini")
}

fn channel_key(line: &str) -> bool {
    line.split('=').next().is_some_and(|k| line.contains('=') && k.trim().eq_ignore_ascii_case("UpdateChannel"))
}

/// `UpdateChannel=` from CitizenFX.ini (`production`, `beta`, `canary` or anything else); None when unset.
pub fn channel(targets: &Targets) -> Option<String> {
    let text = fs::read_to_string(ini_file(targets)).ok()?;
    let line = text.lines().find(|l| channel_key(l))?;
    Some(line.split_once('=')?.1.trim().to_string()).filter(|v| !v.is_empty())
}

pub fn set_channel(targets: &Targets, channel: &str, backups: &Path) -> Result<PathBuf, String> {
    if !["production", "beta", "canary"].contains(&channel) {
        return Err("Pick production, beta or canary.".into());
    }
    let file = ini_file(targets);
    if !file.is_file() {
        return Err("FiveM isn't set up on this PC yet. Start FiveM once, then try again.".into());
    }
    let text = String::from_utf8(fs::read(&file).map_err(err)?).map_err(|_| "CitizenFX.ini couldn't be read.".to_string())?;
    let eol = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let entry = format!("UpdateChannel={channel}");
    let mut lines: Vec<String> = text.split_inclusive('\n').map(String::from).collect();
    let ending = |l: &str| if l.ends_with("\r\n") { "\r\n" } else if l.ends_with('\n') { "\n" } else { "" };
    if let Some(i) = lines.iter().position(|l| channel_key(l)) {
        let end = ending(&lines[i]);
        lines[i] = format!("{entry}{end}");
    } else if let Some(i) = lines.iter().position(|l| l.trim().eq_ignore_ascii_case("[Game]")) {
        if ending(&lines[i]).is_empty() {
            lines[i].push_str(eol);
        }
        lines.insert(i + 1, format!("{entry}{eol}"));
    } else {
        if lines.last().is_some_and(|l| ending(l).is_empty()) {
            lines.last_mut().expect("checked").push_str(eol);
        }
        lines.push(format!("[Game]{eol}"));
        lines.push(format!("{entry}{eol}"));
    }
    let backup_folder = backup(backups, std::slice::from_ref(&file))?;
    fs::write(&file, lines.concat()).map_err(err)?;
    Ok(backup_folder)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    struct Env {
        _root: TempDir,
        dir: PathBuf,
        backups: PathBuf,
        t: Targets,
    }

    fn env() -> Env {
        let root = tempfile::tempdir().unwrap();
        let t = Targets { citizen: root.path().join("CitizenFX"), app_folder: root.path().join("FiveM.app") };
        fs::create_dir_all(t.citizen.join("kvs")).unwrap();
        fs::create_dir_all(&t.app_folder).unwrap();
        Env { dir: root.path().join("profiles"), backups: root.path().join("backups"), t, _root: root }
    }

    fn items(ids: &[&str]) -> Vec<String> {
        ids.iter().map(|s| s.to_string()).collect()
    }

    const XML: &str = "<?xml version=\"1.0\"?>\r\n<Settings>\r\n  <graphics>\r\n    <TextureQuality value=\"2\"/>\r\n    <LodScale value=\"1.000000\"/>\r\n    <MSAA value=\"4\" />\r\n  </graphics>\r\n  <video>\r\n    <VSync value=\"1\"/>\r\n    <TextureQuality value=\"9\"/>\r\n  </video>\r\n</Settings>\r\n";

    #[test]
    fn save_list_and_duplicate_names() {
        let e = env();
        fs::write(e.t.citizen.join("fivem.cfg"), "a").unwrap();
        assert_eq!(available(&e.t), items(&["fivemCfg", "kvs"]));
        assert!(save(&e.dir, &e.t, "  ", "", &items(&["fivemCfg"])).is_err());
        assert!(save(&e.dir, &e.t, &"x".repeat(61), "", &items(&["fivemCfg"])).is_err());
        assert!(save(&e.dir, &e.t, "N", "", &items(&["graphics"])).is_err());
        let a = save(&e.dir, &e.t, " Zed ", "", &items(&["fivemCfg", "nope"])).unwrap();
        let b = save(&e.dir, &e.t, "zed", "", &items(&["fivemCfg"])).unwrap();
        save(&e.dir, &e.t, "alpha", "", &items(&["fivemCfg"])).unwrap();
        assert_eq!((a.name.as_str(), b.name.as_str()), ("Zed", "zed (2)"));
        assert_eq!(a.items, items(&["fivemCfg"]));
        let names: Vec<String> = list(&e.dir).into_iter().map(|p| p.name).collect();
        assert_eq!(names, ["alpha", "Zed", "zed (2)"]);
        fs::create_dir_all(e.dir.join("broken")).unwrap();
        assert_eq!(list(&e.dir).len(), 3);
        delete(&e.dir, &a.id).unwrap();
        assert_eq!(list(&e.dir).len(), 2);
        assert!(delete(&e.dir, "..").is_err());
    }

    #[test]
    fn apply_backs_up_and_replaces_kvs() {
        let e = env();
        fs::write(e.t.citizen.join("fivem.cfg"), "old").unwrap();
        fs::write(e.t.citizen.join("kvs").join("a"), "1").unwrap();
        let p = save(&e.dir, &e.t, "p", "", &items(&["fivemCfg", "kvs"])).unwrap();
        fs::write(e.t.citizen.join("fivem.cfg"), "new").unwrap();
        fs::write(e.t.citizen.join("kvs").join("extra"), "2").unwrap();
        let backup = apply(&e.dir, &e.t, &p.id, &e.backups).unwrap();
        assert!(backup.starts_with(&e.backups));
        assert_eq!(fs::read_to_string(backup.join("fivem.cfg")).unwrap(), "new");
        assert!(backup.join("kvs").join("extra").exists());
        assert_eq!(fs::read_to_string(e.t.citizen.join("fivem.cfg")).unwrap(), "old");
        assert!(e.t.citizen.join("kvs").join("a").exists());
        assert!(!e.t.citizen.join("kvs").join("extra").exists());
    }

    #[test]
    fn export_import_round_trip() {
        let e = env();
        fs::write(e.t.citizen.join("fivem.cfg"), "seta a 1\r\n").unwrap();
        fs::write(e.t.citizen.join("gta5_settings.xml"), XML).unwrap();
        let p = save(&e.dir, &e.t, "Mine", "hi", &items(&["fivemCfg", "graphics", "kvs"])).unwrap();
        let zip_path = e.backups.join("p.zip");
        fs::create_dir_all(&e.backups).unwrap();
        export_zip(&e.dir, &p.id, &zip_path).unwrap();
        let names: Vec<String> = {
            let z = zip::ZipArchive::new(File::open(&zip_path).unwrap()).unwrap();
            let mut n: Vec<String> = z.file_names().map(|name| name.unwrap().into_owned()).collect();
            n.sort();
            n
        };
        assert_eq!(names, ["files/fivem.cfg", "files/gta5_settings.xml", "profile.json"]);
        let q = import_zip(&e.dir, &zip_path).unwrap();
        assert_eq!((q.name.as_str(), q.notes.as_str()), ("Mine (2)", "hi"));
        assert_eq!(q.items, items(&["fivemCfg", "graphics"]));
        assert_ne!(q.id, p.id);
        assert_eq!(fs::read_to_string(e.dir.join(&q.id).join("files").join("fivem.cfg")).unwrap(), "seta a 1\r\n");
        let only_kvs = save(&e.dir, &e.t, "k", "", &items(&["kvs"])).unwrap();
        assert!(export_zip(&e.dir, &only_kvs.id, &e.backups.join("k.zip")).is_err());
    }

    fn make_zip(path: &Path, entries: &[(&str, Vec<u8>)]) {
        let options = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        let mut z = zip::ZipWriter::new(File::create(path).unwrap());
        for (name, data) in entries {
            z.start_file(*name, options).unwrap();
            z.write_all(data).unwrap();
        }
        z.finish().unwrap();
    }

    #[test]
    fn import_ignores_extra_paths_and_refuses_big_zips() {
        let e = env();
        fs::create_dir_all(&e.backups).unwrap();
        let z = e.backups.join("x.zip");
        make_zip(&z, &[("profile.json", br#"{"name":"Shared"}"#.to_vec()), ("files/fivem.cfg", b"c".to_vec()), ("../evil.txt", b"x".to_vec()), ("files/kvs/a", b"x".to_vec())]);
        let p = import_zip(&e.dir, &z).unwrap();
        assert_eq!(p.items, items(&["fivemCfg"]));
        let files: Vec<_> = fs::read_dir(e.dir.join(&p.id).join("files")).unwrap().flatten().collect();
        assert_eq!(files.len(), 1);
        assert!(!e.backups.join("evil.txt").exists() && !e.dir.join("evil.txt").exists());

        make_zip(&z, &[("profile.json", b"{}".to_vec()), ("files/fivem.cfg", vec![0; 6 * 1024 * 1024])]);
        assert!(fs::metadata(&z).unwrap().len() < MAX_ZIP);
        assert!(import_zip(&e.dir, &z).is_err());
        fs::write(&z, vec![1u8; 6 * 1024 * 1024]).unwrap();
        assert!(import_zip(&e.dir, &z).is_err());
        make_zip(&z, &[("profile.json", b"{}".to_vec())]);
        assert!(import_zip(&e.dir, &z).is_err());
        assert_eq!(list(&e.dir).len(), 1);
    }

    #[test]
    fn preset_edits_only_graphics_and_keeps_bytes() {
        let e = env();
        let file = e.t.citizen.join("gta5_settings.xml");
        assert!(apply_preset(&e.t, Preset::Low, &e.backups).is_err());
        fs::write(&file, XML).unwrap();
        assert_eq!(current_preset(&e.t), None);
        let backup = apply_preset(&e.t, Preset::Low, &e.backups).unwrap();
        assert_eq!(fs::read_to_string(backup.join("gta5_settings.xml")).unwrap(), XML);
        let now = fs::read_to_string(&file).unwrap();
        let expected = XML.replace("TextureQuality value=\"2\"", "TextureQuality value=\"0\"").replace("1.000000", "0.000000").replace("MSAA value=\"4\"", "MSAA value=\"0\"");
        assert_eq!(now, expected);
        assert!(now.contains("<TextureQuality value=\"9\"/>"));
        assert!(!now.contains("CityDensity"));
        // Missing elements stay missing, so a full match needs a file that has them all.
        let full: String = preset_values(Preset::High).iter().map(|(n, v)| format!("<{n} value=\"{v}\"/>")).collect();
        fs::write(&file, format!("<Settings><graphics>{full}</graphics></Settings>")).unwrap();
        assert_eq!(current_preset(&e.t), Some(Preset::High));
        apply_preset(&e.t, Preset::Medium, &e.backups).unwrap();
        assert_eq!(current_preset(&e.t), Some(Preset::Medium));
    }

    #[test]
    fn channel_read_replace_add() {
        let e = env();
        let ini = e.t.app_folder.join("CitizenFX.ini");
        assert_eq!(channel(&e.t), None);
        assert!(set_channel(&e.t, "beta", &e.backups).is_err());
        fs::write(&ini, "[Game]\r\nIVPath=C:\\x\r\nUpdateChannel=production\r\n[Other]\r\nA=1").unwrap();
        assert_eq!(channel(&e.t).as_deref(), Some("production"));
        assert!(set_channel(&e.t, "nightly", &e.backups).is_err());
        let backup = set_channel(&e.t, "canary", &e.backups).unwrap();
        assert!(fs::read_to_string(backup.join("CitizenFX.ini")).unwrap().contains("production"));
        assert_eq!(fs::read_to_string(&ini).unwrap(), "[Game]\r\nIVPath=C:\\x\r\nUpdateChannel=canary\r\n[Other]\r\nA=1");
        fs::write(&ini, "[Game]\nIVPath=1\n").unwrap();
        set_channel(&e.t, "beta", &e.backups).unwrap();
        assert_eq!(fs::read_to_string(&ini).unwrap(), "[Game]\nUpdateChannel=beta\nIVPath=1\n");
        fs::write(&ini, "[Other]\r\nA=1").unwrap();
        set_channel(&e.t, "beta", &e.backups).unwrap();
        assert_eq!(fs::read_to_string(&ini).unwrap(), "[Other]\r\nA=1\r\n[Game]\r\nUpdateChannel=beta\r\n");
        assert_eq!(channel(&e.t).as_deref(), Some("beta"));
    }

    #[test]
    fn imported_fivem_cfg_keeps_only_settings_and_plain_binds() {
        let cfg = concat!(
            "// keys\n",
            "seta profile_fpsLimit 120\n",
            "bind keyboard F1 \"+openmenu\"\n",
            "rbind keyboard F2 \"emotes\"\n",
            "unbind keyboard F3\n",
            "bind keyboard F4 \"connect evil.example:30120\"\n",
            "bind keyboard F5 \"quit\"\n",
            "seta x 1; quit\n",
            "exec other.cfg\n",
            "connect evil.example\n",
            "bind keyboard F6 \"+a; connect evil\"\n",
            // Hidden in a comment, behind a lone carriage return, or in a bind that binds again.
            "# note; connect evil.example:30120\n",
            "// note; quit\n",
            "seta a b\rconnect evil.example\n",
            "// c\rquit\n",
            "bind keyboard F7 bind keyboard F8 connect\n",
            "bind keyboard F9 \"nui_devtools\"\n",
            "seta name caf\u{e9}\n",
        );
        let (safe, dropped) = safe_fivem_cfg(cfg.as_bytes());
        assert_eq!(
            String::from_utf8(safe).unwrap(),
            "// keys\r\nseta profile_fpsLimit 120\r\nbind keyboard F1 \"+openmenu\"\r\nrbind keyboard F2 \"emotes\"\r\nunbind keyboard F3\r\n"
        );
        assert_eq!(dropped, 13);
    }
}
