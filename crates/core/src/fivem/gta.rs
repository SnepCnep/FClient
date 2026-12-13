//! Where GTA V itself is installed, for both games: GTA V Legacy (`GTA5.exe`) and GTA V Enhanced
//! (`GTA5_Enhanced.exe`). Only reads: FiveM's own setting, what the launchers recorded (Rockstar Games, Steam and Epic
//! Games, in the registry and their install lists) and a few usual folders on each drive. A folder only counts when
//! the game's exe is in it, so a stale record never wins.

use super::{Edition, FiveMInstall};
use serde::Serialize;
use std::path::{Path, PathBuf};

/// How a game folder was found (shown next to it in Settings).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Source {
    /// The user picked it.
    Chosen,
    /// FiveM's own setting (`IVPath` in `CitizenFX.ini`, `gamepath` in Enhanced's `config.toml`).
    Fivem,
    /// The Rockstar Games Launcher's record (also where Steam and Epic installs are noted).
    Rockstar,
    Steam,
    Epic,
    /// A usual install folder.
    Folder,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GameFolder {
    pub path: PathBuf,
    pub source: Source,
}

/// Both games, as found.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Games {
    pub legacy: Option<GameFolder>,
    pub enhanced: Option<GameFolder>,
}

impl Games {
    /// Looks for both games. `chosen_*`: what the user picked in Settings; `installs`: the FiveM clients, whose own
    /// settings say where their game is.
    pub fn detect(chosen_legacy: Option<&Path>, chosen_enhanced: Option<&Path>, installs: &super::Installs) -> Self {
        Self {
            legacy: find(Edition::Legacy, chosen_legacy, installs.legacy.as_ref()),
            enhanced: find(Edition::Enhanced, chosen_enhanced, installs.enhanced.as_ref()),
        }
    }

    pub fn get(&self, edition: Edition) -> Option<&GameFolder> {
        match edition {
            Edition::Legacy => self.legacy.as_ref(),
            Edition::Enhanced => self.enhanced.as_ref(),
        }
    }
}

/// The game's exe, which makes a folder count.
pub fn exe_name(edition: Edition) -> &'static str {
    match edition {
        Edition::Legacy => "GTA5.exe",
        Edition::Enhanced => "GTA5_Enhanced.exe",
    }
}

/// `folder` holds this game.
pub fn is_game_folder(folder: &Path, edition: Edition) -> bool {
    folder.join(exe_name(edition)).is_file()
}

/// Finds one game: the folder the user chose, then FiveM's setting, the launchers' records and the usual folders.
pub fn find(edition: Edition, chosen: Option<&Path>, install: Option<&FiveMInstall>) -> Option<GameFolder> {
    let mut candidates: Vec<(PathBuf, Source)> = Vec::new();
    candidates.extend(chosen.map(|p| (p.to_path_buf(), Source::Chosen)));
    if let Some(path) = install.and_then(fivem_setting) {
        candidates.push((path, Source::Fivem));
    }
    candidates.extend(platform::registry_folders().into_iter().map(|p| (p, Source::Rockstar)));
    candidates.extend(platform::steam_folders(edition).into_iter().map(|p| (p, Source::Steam)));
    candidates.extend(epic_folders().into_iter().map(|p| (p, Source::Epic)));
    candidates.extend(usual_folders(edition, &platform::drives()).into_iter().map(|p| (p, Source::Folder)));
    pick(edition, candidates)
}

/// The first candidate that holds the game.
fn pick(edition: Edition, candidates: impl IntoIterator<Item = (PathBuf, Source)>) -> Option<GameFolder> {
    candidates.into_iter().find(|(path, _)| is_game_folder(path, edition)).map(|(path, source)| GameFolder { path: tidy(path), source })
}

/// Windows separators (Enhanced's `config.toml` writes `D:/Games/…`).
fn tidy(path: PathBuf) -> PathBuf {
    if cfg!(windows) { PathBuf::from(path.to_string_lossy().replace('/', "\\")) } else { path }
}

/// Where the FiveM client says its game is.
fn fivem_setting(install: &FiveMInstall) -> Option<PathBuf> {
    let file = install.config_file();
    let text = std::fs::read_to_string(&file).ok()?;
    let is_toml = file.extension().is_some_and(|e| e.eq_ignore_ascii_case("toml"));
    if is_toml { gamepath_from_toml(&text) } else { ivpath_from_ini(&text) }
}

/// `IVPath=D:\Games\GTAV` in `CitizenFX.ini`.
fn ivpath_from_ini(text: &str) -> Option<PathBuf> {
    text.lines()
        .filter_map(|line| line.trim().split_once('='))
        .find(|(key, _)| key.trim().eq_ignore_ascii_case("IVPath"))
        .map(|(_, value)| value.trim().trim_matches('"'))
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
}

/// `gamepath = "D:/Games/GTAVEnhanced"` under `[gta5enhanced]` in Enhanced's `config.toml` (a basic string, so `\\`
/// and `\"` are the only escapes a path has).
fn gamepath_from_toml(text: &str) -> Option<PathBuf> {
    let mut section = String::new();
    for line in text.lines().map(str::trim) {
        if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            section = name.trim().to_ascii_lowercase();
            continue;
        }
        let Some((key, value)) = line.split_once('=') else { continue };
        if section != "gta5enhanced" || !key.trim().eq_ignore_ascii_case("gamepath") {
            continue;
        }
        let value = value.trim();
        let path = if let Some(inner) = value.strip_prefix('\'').and_then(|v| v.strip_suffix('\'')) {
            inner.to_string()
        } else {
            value.strip_prefix('"')?.strip_suffix('"')?.replace(r"\\", "\\").replace("\\\"", "\"")
        };
        return (!path.trim().is_empty()).then(|| PathBuf::from(path.trim()));
    }
    None
}

/// Where Epic Games installed things: `InstallLocation` from each of its install records.
fn epic_folders() -> Vec<PathBuf> {
    let Some(data) = std::env::var_os("ProgramData").filter(|d| !d.is_empty()) else { return vec![] };
    let manifests = PathBuf::from(data).join(r"Epic\EpicGamesLauncher\Data\Manifests");
    let Ok(entries) = std::fs::read_dir(manifests) else { return vec![] };
    entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("item")))
        .filter_map(|p| std::fs::read_to_string(p).ok())
        .filter_map(|text| epic_location(&text))
        .collect()
}

fn epic_location(json: &str) -> Option<PathBuf> {
    let value: serde_json::Value = serde_json::from_str(json).ok()?;
    value["InstallLocation"].as_str().filter(|s| !s.trim().is_empty()).map(PathBuf::from)
}

/// The library folders in Steam's `libraryfolders.vdf` (`"path"  "D:\\SteamLibrary"`).
fn steam_libraries(vdf: &str) -> Vec<PathBuf> {
    vdf.lines()
        .filter_map(|line| {
            let mut quoted = line.split('"').skip(1).step_by(2);
            let key = quoted.next()?;
            let value = quoted.next()?;
            key.eq_ignore_ascii_case("path").then(|| PathBuf::from(value.replace(r"\\", "\\")))
        })
        .collect()
}

/// The folder names each game gets from Steam (`steamapps\common\…`).
fn steam_names(edition: Edition) -> &'static [&'static str] {
    match edition {
        Edition::Legacy => &["Grand Theft Auto V", "Grand Theft Auto V Legacy"],
        Edition::Enhanced => &["Grand Theft Auto V Enhanced"],
    }
}

/// Usual install folders under each drive (Rockstar Games Launcher, Epic Games, Steam libraries, a "Games" folder).
fn usual_folders(edition: Edition, drives: &[PathBuf]) -> Vec<PathBuf> {
    let names: &[&str] = match edition {
        Edition::Legacy => &[
            r"Program Files\Rockstar Games\Grand Theft Auto V",
            r"Program Files\Rockstar Games\Grand Theft Auto V Legacy",
            r"Program Files\Epic Games\GTAV",
            r"Epic Games\GTAV",
            r"Games\Epic Games\GTAV",
            r"Games\Rockstar Games\Grand Theft Auto V",
            r"Games\Grand Theft Auto V",
            r"Games\GTAV",
            r"Rockstar Games\Grand Theft Auto V",
            r"Program Files (x86)\Steam\steamapps\common\Grand Theft Auto V",
            r"SteamLibrary\steamapps\common\Grand Theft Auto V",
            r"Steam\steamapps\common\Grand Theft Auto V",
        ],
        Edition::Enhanced => &[
            r"Program Files\Rockstar Games\Grand Theft Auto V Enhanced",
            r"Program Files\Epic Games\GTAVEnhanced",
            r"Epic Games\GTAVEnhanced",
            r"Games\Epic Games\GTAVEnhanced",
            r"Games\Rockstar Games\Grand Theft Auto V Enhanced",
            r"Games\Grand Theft Auto V Enhanced",
            r"Games\GTAVEnhanced",
            r"Rockstar Games\Grand Theft Auto V Enhanced",
            r"Program Files (x86)\Steam\steamapps\common\Grand Theft Auto V Enhanced",
            r"SteamLibrary\steamapps\common\Grand Theft Auto V Enhanced",
            r"Steam\steamapps\common\Grand Theft Auto V Enhanced",
        ],
    };
    drives.iter().flat_map(|drive| names.iter().map(move |name| drive.join(name))).collect()
}

#[cfg(windows)]
mod platform {
    use super::{steam_libraries, steam_names, Edition};
    use std::path::PathBuf;
    use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
    use winreg::RegKey;

    /// Every `InstallFolder*` value under `Rockstar Games` (the launcher writes `InstallFolder`; Steam and Epic installs
    /// get `InstallFolderSteam` / `InstallFolderEpic`), for every title: which game a folder holds is checked later.
    pub fn registry_folders() -> Vec<PathBuf> {
        let mut out = Vec::new();
        for path in [r"SOFTWARE\WOW6432Node\Rockstar Games", r"SOFTWARE\Rockstar Games"] {
            let Ok(rockstar) = RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey(path) else { continue };
            for title in rockstar.enum_keys().flatten() {
                let Ok(key) = rockstar.open_subkey(&title) else { continue };
                for (name, _) in key.enum_values().flatten() {
                    if name.to_ascii_lowercase().starts_with("installfolder") {
                        if let Ok(folder) = key.get_value::<String, _>(&name) {
                            out.push(PathBuf::from(folder.trim()));
                        }
                    }
                }
            }
        }
        out
    }

    /// The game's folder in each Steam library.
    pub fn steam_folders(edition: Edition) -> Vec<PathBuf> {
        let Some(steam) = RegKey::predef(HKEY_CURRENT_USER)
            .open_subkey(r"Software\Valve\Steam")
            .ok()
            .and_then(|k| k.get_value::<String, _>("SteamPath").ok())
            .map(PathBuf::from)
        else {
            return vec![];
        };
        let mut libraries = vec![steam.clone()];
        if let Ok(vdf) = std::fs::read_to_string(steam.join(r"steamapps\libraryfolders.vdf")) {
            libraries.extend(steam_libraries(&vdf));
        }
        libraries
            .iter()
            .flat_map(|library| steam_names(edition).iter().map(move |name| library.join("steamapps").join("common").join(name)))
            .collect()
    }

    /// The drives that exist (C: to Z:).
    pub fn drives() -> Vec<PathBuf> {
        (b'C'..=b'Z').map(|letter| PathBuf::from(format!("{}:\\", letter as char))).filter(|d| d.is_dir()).collect()
    }
}

#[cfg(not(windows))]
mod platform {
    use super::Edition;
    use std::path::PathBuf;
    pub fn registry_folders() -> Vec<PathBuf> {
        vec![]
    }
    pub fn steam_folders(_: Edition) -> Vec<PathBuf> {
        vec![]
    }
    pub fn drives() -> Vec<PathBuf> {
        vec![]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn game(dir: &Path, edition: Edition) {
        fs::create_dir_all(dir).unwrap();
        fs::write(dir.join(exe_name(edition)), b"").unwrap();
    }

    #[test]
    fn reads_fivems_own_settings() {
        let ini = "[Game]\r\nIVPath=D:\\Games\\Epic Games\\GTAV\r\nUpdateChannel=production\r\n";
        assert_eq!(ivpath_from_ini(ini), Some(PathBuf::from(r"D:\Games\Epic Games\GTAV")));
        assert_eq!(ivpath_from_ini("[Game]\nUpdateChannel=beta\n"), None);

        let toml = "[launcher]\ngamepath = \"wrong\"\n\n[gta5enhanced]\ngamepath = \"D:/Games/Epic Games/GTAVEnhanced\"\n";
        assert_eq!(gamepath_from_toml(toml), Some(PathBuf::from("D:/Games/Epic Games/GTAVEnhanced")));
        assert_eq!(gamepath_from_toml("[gta5enhanced]\ngamepath = \"C:\\\\Games\\\\GTA\"\n"), Some(PathBuf::from(r"C:\Games\GTA")));
        assert_eq!(gamepath_from_toml("[gta5enhanced]\ngamepath = 'E:\\GTA V'\n"), Some(PathBuf::from(r"E:\GTA V")));
        assert_eq!(gamepath_from_toml("[gta5enhanced]\nother = 1\n"), None);
    }

    #[test]
    fn reads_launcher_records() {
        let item = r#"{ "DisplayName": "Grand Theft Auto V Enhanced", "InstallLocation": "D:\\Games\\Epic Games\\GTAVEnhanced" }"#;
        assert_eq!(epic_location(item), Some(PathBuf::from(r"D:\Games\Epic Games\GTAVEnhanced")));
        assert_eq!(epic_location("not json"), None);

        let vdf = "\"libraryfolders\"\n{\n\t\"0\"\n\t{\n\t\t\"path\"\t\t\"C:\\\\Program Files (x86)\\\\Steam\"\n\t}\n\t\"1\"\n\t{\n\t\t\"path\"\t\t\"E:\\\\SteamLibrary\"\n\t\t\"label\"\t\t\"\"\n\t}\n}\n";
        assert_eq!(steam_libraries(vdf), vec![PathBuf::from(r"C:\Program Files (x86)\Steam"), PathBuf::from(r"E:\SteamLibrary")]);
    }

    #[test]
    fn only_a_folder_with_the_right_exe_counts() {
        let root = tempfile::tempdir().unwrap();
        let legacy = root.path().join("GTAV");
        let enhanced = root.path().join("GTAVEnhanced");
        game(&legacy, Edition::Legacy);
        game(&enhanced, Edition::Enhanced);
        let stale = root.path().join("Old GTA");

        let candidates = vec![(stale.clone(), Source::Chosen), (enhanced.clone(), Source::Epic), (legacy.clone(), Source::Fivem)];
        assert_eq!(pick(Edition::Legacy, candidates.clone()), Some(GameFolder { path: legacy, source: Source::Fivem }));
        assert_eq!(pick(Edition::Enhanced, candidates), Some(GameFolder { path: enhanced, source: Source::Epic }));
        assert_eq!(pick(Edition::Legacy, vec![(stale, Source::Chosen)]), None);
    }

    #[test]
    fn usual_folders_cover_both_games_on_every_drive() {
        let drives = [PathBuf::from(r"C:\"), PathBuf::from(r"D:\")];
        let legacy = usual_folders(Edition::Legacy, &drives);
        assert!(legacy.contains(&PathBuf::from(r"D:\Games\Epic Games\GTAV")));
        assert!(legacy.contains(&PathBuf::from(r"C:\Program Files\Rockstar Games\Grand Theft Auto V")));
        let enhanced = usual_folders(Edition::Enhanced, &drives);
        assert!(enhanced.contains(&PathBuf::from(r"D:\Games\Epic Games\GTAVEnhanced")));
        assert!(enhanced.iter().all(|p| !legacy.contains(p)));
    }

    #[test]
    fn the_chosen_folder_wins_when_it_holds_the_game() {
        let root = tempfile::tempdir().unwrap();
        let chosen = root.path().join("My GTA");
        game(&chosen, Edition::Legacy);
        let found = find(Edition::Legacy, Some(&chosen), None).unwrap();
        assert_eq!((found.path, found.source), (chosen, Source::Chosen));
    }
}
