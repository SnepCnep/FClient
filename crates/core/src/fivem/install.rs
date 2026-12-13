//! Where FiveM is installed. There are two clients since July 2026: FiveM for GTA V **Legacy** and FiveM for GTA V
//! **Enhanced** (early access, a separate download). Players can install either anywhere, so nothing here assumes
//! a folder: known places are tried, and the user can always pick the folder.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Edition {
    /// FiveM for GTA V Legacy (the classic client).
    Legacy,
    /// FiveM for GTA V Enhanced (early access since July 2026; servers don't mix with Legacy).
    Enhanced,
}

impl Edition {
    /// Graphics mods can load on this edition (a server's pure level still decides, see `cfx::ModPolicy`). Enhanced
    /// always runs pure mode, and graphics mods can't be used while it is in early access (docs.fivem.net).
    pub fn allows_graphics_mods(self) -> bool {
        self == Edition::Legacy
    }

    /// The name used in messages.
    pub fn label(self) -> &'static str {
        match self {
            Edition::Legacy => "FiveM Legacy",
            Edition::Enhanced => "FiveM Enhanced",
        }
    }

    /// From a server's `gamename` in the Cfx.re list: `gta5` (or none) is Legacy, `gta5enhanced` is Enhanced. Anything
    /// else (RedM's `rdr3`) isn't a FiveM server.
    pub fn of_game(gamename: &str) -> Option<Edition> {
        match gamename.trim().to_ascii_lowercase().as_str() {
            "" | "gta5" => Some(Edition::Legacy),
            "gta5enhanced" => Some(Edition::Enhanced),
            _ => None,
        }
    }

    /// The link scheme its launcher registers: `fivem://` for Legacy, `cfx://` for Enhanced (Cfx.re's own join page
    /// links Enhanced servers with `cfx://connect/…`).
    pub fn link_scheme(self) -> &'static str {
        match self {
            Edition::Legacy => "fivem",
            Edition::Enhanced => "cfx",
        }
    }
}

/// A FiveM install: the folder with the launcher, and where it keeps its data.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FiveMInstall {
    pub folder: PathBuf,
    pub edition: Edition,
    layout: Layout,
}

/// How a client lays out its files.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Layout {
    /// Legacy (and early Enhanced builds): one `<name>.app` folder next to the launcher holds data, logs, crash dumps
    /// and mods.
    App(PathBuf),
    /// FiveM for GTAV Enhanced: the launcher, `products` and the game cache in the install folder
    /// (`%LOCALAPPDATA%\FiveM for GTAV Enhanced`); logs, settings (`config.toml`), crash dumps and mods
    /// (`gta5enhanced\…`) and the menu's storage (`userdata\webview2`) in the folder of the same name in `%APPDATA%`.
    Split { roaming: PathBuf },
}

impl FiveMInstall {
    /// A folder counts when it holds a `<name>.app` data folder (the launcher exe alone is only a bootstrapper).
    /// Legacy's is `FiveM.app`; any other `*.app` is accepted too, since Enhanced's name isn't documented.
    /// An Enhanced folder without one counts when it has the launcher and its `products` folder (the current layout).
    pub fn at(folder: impl Into<PathBuf>, edition: Edition) -> Option<Self> {
        Self::at_in(folder, edition, roaming_app_data().as_deref())
    }

    /// [`FiveMInstall::at`] with `%APPDATA%` given (tests).
    fn at_in(folder: impl Into<PathBuf>, edition: Edition, roaming: Option<&Path>) -> Option<Self> {
        let folder = folder.into();
        if let Some(app) = Self::app_folder_in(&folder) {
            return Some(Self { folder, edition, layout: Layout::App(app) });
        }
        let split = edition == Edition::Enhanced && folder.join("FiveM.exe").is_file() && folder.join("products").is_dir();
        if !split {
            return None;
        }
        let roaming = roaming.unwrap_or(&folder).join(folder.file_name()?);
        Some(Self { folder, edition, layout: Layout::Split { roaming } })
    }

    fn app_folder_in(folder: &Path) -> Option<PathBuf> {
        let classic = folder.join("FiveM.app");
        let app = if classic.is_dir() {
            classic
        } else {
            let mut apps: Vec<PathBuf> = std::fs::read_dir(folder)
                .ok()?
                .flatten()
                .map(|e| e.path())
                .filter(|p| p.is_dir() && p.extension().is_some_and(|e| e.eq_ignore_ascii_case("app")))
                .collect();
            apps.sort();
            apps.into_iter().next()?
        };
        Some(app)
    }

    /// The launcher: `FiveM.exe`, or the exe named like the `.app` folder.
    pub fn launcher_exe(&self) -> PathBuf {
        let named = match &self.layout {
            Layout::App(app) => app.file_stem().map(|s| self.folder.join(format!("{}.exe", s.to_string_lossy()))),
            Layout::Split { .. } => None,
        };
        match named {
            Some(exe) if exe.is_file() => exe,
            _ => self.folder.join("FiveM.exe"),
        }
    }
    /// Where mods, plugins and crash dumps go: `FiveM.app`, or Enhanced's `gta5enhanced` folder.
    pub fn app_folder(&self) -> PathBuf {
        match &self.layout {
            Layout::App(app) => app.clone(),
            Layout::Split { roaming } => roaming.join("gta5enhanced"),
        }
    }
    pub fn data_folder(&self) -> PathBuf {
        match &self.layout {
            Layout::App(app) => app.join("data"),
            Layout::Split { roaming } => roaming.join("userdata"),
        }
    }
    pub fn logs_folder(&self) -> PathBuf {
        match &self.layout {
            Layout::App(app) => app.join("logs"),
            Layout::Split { roaming } => roaming.join("logs"),
        }
    }
    pub fn crashes_folder(&self) -> PathBuf {
        self.app_folder().join("crashes")
    }
    /// The client's own settings file, which also says where GTA V is: `CitizenFX.ini` (`IVPath=`) or Enhanced's
    /// `config.toml` (`gamepath = …` under `[gta5enhanced]`).
    pub fn config_file(&self) -> PathBuf {
        match &self.layout {
            Layout::App(app) => app.join("CitizenFX.ini"),
            Layout::Split { roaming } => roaming.join("config.toml"),
        }
    }
    /// True when the client keeps its settings in `%APPDATA%\CitizenFX` (`fivem.cfg`, `gta5_settings.xml`, `kvs`) and
    /// `CitizenFX.ini`, as Legacy does. The current Enhanced client keeps its own (`config.toml`,
    /// `gta5enhanced\userdata\kvdb`), so profiles and presets must not write Legacy's files for it.
    pub fn uses_citizenfx(&self) -> bool {
        matches!(self.layout, Layout::App(_))
    }
    /// Every folder that belongs to this install (Enhanced keeps half of its files in `%APPDATA%`).
    pub fn roots(&self) -> Vec<PathBuf> {
        match &self.layout {
            Layout::App(_) => vec![self.folder.clone()],
            Layout::Split { roaming } => vec![self.folder.clone(), roaming.clone()],
        }
    }
    /// FiveM's menu storage with the servers you joined (an IndexedDB, which is a LevelDB folder). Current FiveM keeps
    /// it in the "Default" profile folder; older versions kept it directly under `nui-storage`. Enhanced's menu runs
    /// in WebView2 and keeps the same records in its own profile.
    pub fn history_folder(&self) -> PathBuf {
        if let Layout::Split { roaming } = &self.layout {
            return roaming.join(r"userdata\webview2\EBWebView\Default\IndexedDB\https_cfx-ui_0.indexeddb.leveldb");
        }
        let storage = self.data_folder().join("nui-storage");
        let name = "https_nui-game-internal_0.indexeddb.leveldb";
        let current = storage.join("Default").join("IndexedDB").join(name);
        if current.is_dir() {
            return current;
        }
        storage.join("IndexedDB").join(name)
    }
    /// `path` (a running process's exe) belongs to this install. Whole folder names only: `…\FiveM` doesn't contain
    /// `…\FiveM Enhanced\…`. Windows paths ignore case.
    pub fn contains(&self, path: &Path) -> bool {
        let lower = |p: &Path| PathBuf::from(p.to_string_lossy().to_lowercase());
        lower(path).starts_with(lower(&self.folder))
    }
}

/// The FiveM clients on this PC: Legacy, Enhanced, both or neither.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Installs {
    pub legacy: Option<FiveMInstall>,
    pub enhanced: Option<FiveMInstall>,
}

impl Installs {
    /// Looks for both clients (`legacy_folder` / `enhanced_folder`: what the user picked in Settings, if anything).
    pub fn detect(legacy_folder: Option<&Path>, enhanced_folder: Option<&Path>) -> Self {
        Self { legacy: detect(legacy_folder), enhanced: detect_enhanced(enhanced_folder) }
    }

    pub fn get(&self, edition: Edition) -> Option<&FiveMInstall> {
        match edition {
            Edition::Legacy => self.legacy.as_ref(),
            Edition::Enhanced => self.enhanced.as_ref(),
        }
    }

    pub fn any(&self) -> bool {
        self.legacy.is_some() || self.enhanced.is_some()
    }

    /// The client to start when none is asked for: Legacy (where most servers are), else Enhanced.
    pub fn preferred(&self) -> Option<&FiveMInstall> {
        self.legacy.as_ref().or(self.enhanced.as_ref())
    }

    /// Which client an exe belongs to (the running game, the `fivem://` handler): the install whose folder holds it,
    /// else "enhanced" in its path. Without a path (Windows didn't say): Enhanced only when it's the only client.
    pub fn edition_of(&self, exe: Option<&Path>) -> Edition {
        let Some(exe) = exe else {
            return if self.legacy.is_none() && self.enhanced.is_some() { Edition::Enhanced } else { Edition::Legacy };
        };
        if self.enhanced.as_ref().is_some_and(|i| i.contains(exe)) {
            Edition::Enhanced
        } else if self.legacy.as_ref().is_some_and(|i| i.contains(exe)) {
            Edition::Legacy
        } else if is_enhanced_folder(exe) {
            Edition::Enhanced
        } else {
            Edition::Legacy
        }
    }

    /// The link scheme that opens `edition`'s client on this PC, or None when none does. Each client registers its own
    /// (`fivem://`, `cfx://`); an older Enhanced build took `fivem://` instead, which then can't open Legacy.
    pub fn link_scheme(&self, edition: Edition) -> Option<&'static str> {
        let fivem_opens = protocol_exe("fivem").map(|exe| self.edition_of(Some(&exe)));
        match edition {
            Edition::Legacy => (fivem_opens != Some(Edition::Enhanced)).then_some("fivem"),
            Edition::Enhanced if protocol_exe("cfx").is_some() => Some("cfx"),
            Edition::Enhanced => (fivem_opens == Some(Edition::Enhanced)).then_some("fivem"),
        }
    }
}

/// Folder names tried for the Enhanced client under `%LOCALAPPDATA%` (not documented by Cfx.re; the user can pick
/// the folder in Settings when none of these is it).
const ENHANCED_CANDIDATES: &[&str] = &["FiveM Enhanced", "FiveMEnhanced", "FiveM for GTAV Enhanced", "FiveM_Enhanced"];

/// Finds the Legacy client: the folder the user chose, `%LOCALAPPDATA%\FiveM`, or the exe the `fivem://` link opens.
pub fn detect(remembered: Option<&Path>) -> Option<FiveMInstall> {
    let at = |p: &Path| FiveMInstall::at(p, Edition::Legacy);
    if let Some(install) = remembered.and_then(at) {
        return Some(install);
    }
    if let Some(install) = local_app_data().and_then(|local| at(&local.join("FiveM"))) {
        return Some(install);
    }
    protocol_exe("fivem").and_then(|exe| exe.parent().and_then(at)).filter(|i| !is_enhanced_folder(&i.folder))
}

/// Finds the Enhanced client: the folder the user chose, a few likely names in `%LOCALAPPDATA%`, or the exe the
/// `cfx://` link opens.
pub fn detect_enhanced(remembered: Option<&Path>) -> Option<FiveMInstall> {
    let at = |p: &Path| FiveMInstall::at(p, Edition::Enhanced);
    if let Some(install) = remembered.and_then(at) {
        return Some(install);
    }
    local_app_data()
        .and_then(|local| ENHANCED_CANDIDATES.iter().find_map(|name| at(&local.join(name))))
        .or_else(|| protocol_exe("cfx").and_then(|exe| exe.parent().and_then(at)))
}

fn is_enhanced_folder(folder: &Path) -> bool {
    folder.to_string_lossy().to_lowercase().contains("enhanced")
}

fn local_app_data() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").filter(|d| !d.is_empty()).map(PathBuf::from)
}

fn roaming_app_data() -> Option<PathBuf> {
    std::env::var_os("APPDATA").filter(|d| !d.is_empty()).map(PathBuf::from)
}

/// The exe registered for `<scheme>://` links (HKCU first, as FiveM registers them per user).
#[cfg(windows)]
fn protocol_exe(scheme: &str) -> Option<PathBuf> {
    use winreg::enums::{HKEY_CLASSES_ROOT, HKEY_CURRENT_USER};
    use winreg::RegKey;
    let read = |root, path: &str| RegKey::predef(root).open_subkey(path).ok()?.get_value::<String, _>("").ok();
    let command = read(HKEY_CURRENT_USER, &format!(r"Software\Classes\{scheme}\shell\open\command"))
        .or_else(|| read(HKEY_CLASSES_ROOT, &format!(r"{scheme}\shell\open\command")))?;
    exe_of_command(&command)
}

#[cfg(not(windows))]
fn protocol_exe(_scheme: &str) -> Option<PathBuf> {
    None
}

/// `"C:\Games\FiveM\FiveM.exe" "%1"` → `C:\Games\FiveM\FiveM.exe`.
fn exe_of_command(command: &str) -> Option<PathBuf> {
    let command = command.trim();
    let exe = match command.strip_prefix('"') {
        Some(rest) => rest.split('"').next()?,
        None => command.split(" \"").next()?.trim(),
    };
    exe.to_ascii_lowercase().ends_with(".exe").then(|| PathBuf::from(exe))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn game_names_and_link_schemes() {
        assert_eq!(Edition::of_game("gta5"), Some(Edition::Legacy));
        assert_eq!(Edition::of_game(""), Some(Edition::Legacy));
        assert_eq!(Edition::of_game(" GTA5Enhanced "), Some(Edition::Enhanced));
        assert_eq!(Edition::of_game("rdr3"), None);
        assert_eq!((Edition::Legacy.link_scheme(), Edition::Enhanced.link_scheme()), ("fivem", "cfx"));
    }

    #[test]
    fn reads_the_exe_from_a_link_command() {
        assert_eq!(exe_of_command(r#""C:\Games\FiveM\FiveM.exe" "%1""#), Some(PathBuf::from(r"C:\Games\FiveM\FiveM.exe")));
        assert_eq!(exe_of_command(r#"D:\FiveM\FiveM.exe "%1""#), Some(PathBuf::from(r"D:\FiveM\FiveM.exe")));
        assert_eq!(exe_of_command("rundll32 something"), None);
    }

    #[test]
    fn a_folder_counts_only_with_an_app_folder() {
        let dir = tempfile::tempdir().unwrap();
        assert!(FiveMInstall::at(dir.path(), Edition::Legacy).is_none());
        std::fs::create_dir(dir.path().join("FiveM.app")).unwrap();
        let install = FiveMInstall::at(dir.path(), Edition::Legacy).unwrap();
        assert_eq!(install.app_folder(), dir.path().join("FiveM.app"));
        assert!(install.uses_citizenfx());
        assert_eq!(detect(Some(dir.path())), Some(install));
    }

    #[test]
    fn an_enhanced_install_may_name_its_app_folder_differently() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("FiveMEnhanced.app")).unwrap();
        std::fs::write(dir.path().join("FiveMEnhanced.exe"), b"").unwrap();
        let install = detect_enhanced(Some(dir.path())).unwrap();
        assert_eq!(install.edition, Edition::Enhanced);
        assert_eq!(install.launcher_exe(), dir.path().join("FiveMEnhanced.exe"));
        assert!(install.history_folder().starts_with(dir.path().join("FiveMEnhanced.app")));
        assert!(install.contains(&dir.path().join("FiveMEnhanced.app").join("data").join("x.exe")));
        assert!(!Edition::Enhanced.allows_graphics_mods());
    }

    #[test]
    fn the_current_enhanced_client_splits_its_files_between_local_and_roaming() {
        let root = tempfile::tempdir().unwrap();
        let local = root.path().join("Local").join("FiveM for GTAV Enhanced");
        let roaming_root = root.path().join("Roaming");
        std::fs::create_dir_all(local.join("products")).unwrap();
        assert!(FiveMInstall::at_in(&local, Edition::Enhanced, Some(&roaming_root)).is_none(), "no launcher yet");
        std::fs::write(local.join("FiveM.exe"), b"").unwrap();
        assert!(FiveMInstall::at_in(&local, Edition::Legacy, Some(&roaming_root)).is_none(), "only Enhanced looks like this");

        let install = FiveMInstall::at_in(&local, Edition::Enhanced, Some(&roaming_root)).unwrap();
        let roaming = roaming_root.join("FiveM for GTAV Enhanced");
        assert_eq!(install.launcher_exe(), local.join("FiveM.exe"));
        assert_eq!(install.logs_folder(), roaming.join("logs"));
        assert_eq!(install.crashes_folder(), roaming.join("gta5enhanced").join("crashes"));
        assert_eq!(install.app_folder(), roaming.join("gta5enhanced"));
        assert_eq!(install.config_file(), roaming.join("config.toml"));
        assert!(install.history_folder().starts_with(roaming.join("userdata")));
        assert!(install.history_folder().ends_with("https_cfx-ui_0.indexeddb.leveldb"));
        assert_eq!(install.roots(), vec![local.clone(), roaming]);
        assert!(!install.uses_citizenfx(), "its settings aren't Legacy's CitizenFX files");
        // Its game runs from its own cache.
        assert!(install.contains(&local.join(r"gamecache\gamecache_gen9\1158_16\GTA5_Enhanced.exe")));
    }

    #[test]
    fn a_game_exe_is_matched_to_its_own_install() {
        let root = tempfile::tempdir().unwrap();
        let legacy_dir = root.path().join("FiveM");
        let enhanced_dir = root.path().join("FiveM Enhanced");
        std::fs::create_dir_all(legacy_dir.join("FiveM.app")).unwrap();
        std::fs::create_dir_all(enhanced_dir.join("FiveM.app")).unwrap();
        let installs = Installs::detect(Some(&legacy_dir), Some(&enhanced_dir));
        let game = |dir: &Path| dir.join("FiveM.app").join("data").join("FiveM_b3258_GTAProcess.exe");

        // `…\FiveM` must not swallow `…\FiveM Enhanced\…`, whatever the case.
        assert!(!installs.legacy.as_ref().unwrap().contains(&game(&enhanced_dir)));
        assert_eq!(installs.edition_of(Some(&game(&enhanced_dir))), Edition::Enhanced);
        let shouting = PathBuf::from(game(&legacy_dir).to_string_lossy().to_uppercase());
        assert_eq!(installs.edition_of(Some(&shouting)), Edition::Legacy);
        assert_eq!(installs.preferred().map(|i| i.edition), Some(Edition::Legacy));

        // Unknown exe path: Legacy, unless Enhanced is the only client.
        assert_eq!(installs.edition_of(None), Edition::Legacy);
        let only_enhanced = Installs { legacy: None, enhanced: installs.enhanced.clone() };
        assert_eq!(only_enhanced.edition_of(None), Edition::Enhanced);
        assert_eq!(only_enhanced.preferred().map(|i| i.edition), Some(Edition::Enhanced));
    }
}
