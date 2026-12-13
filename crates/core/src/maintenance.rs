//! The Tools page: FiveM's cache folders (measure, clean), recent crashes with what FiveM said, and disk usage.

use chrono::{DateTime, Utc};
use serde::Serialize;
use std::fs;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// A folder under `FiveM.app` that can be cleaned. Ids: `cache`, `serverCache`, `serverCachePriv`, `nuiStorage`,
/// `logs`, `crashes`, `gameStorage`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CacheFolder {
    pub id: String,
    pub path: PathBuf,
    pub exists: bool,
    pub bytes: u64,
    pub files: u64,
    /// Selected by default (cache, serverCache, serverCachePriv).
    pub recommended: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CleanResult {
    pub freed: u64,
    /// Files that were in use and left alone.
    pub skipped: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Crash {
    pub at: DateTime<Utc>,
    pub file: PathBuf,
    /// "What FiveM said": the crash dialog text from the matching log, prefixes removed (may be empty).
    pub message: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CrashReport {
    pub last_7_days: u32,
    /// Newest first, at most 5.
    pub recent: Vec<Crash>,
    pub folder: PathBuf,
}

/// A folder and its size, for the disk-usage bars. Ids: the cache ids plus `mods`, `plugins`, `modsOff`,
/// `pluginsOff`, `fclientBackups`, `fclientPacks`, `fclientProfiles`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Usage {
    pub id: String,
    pub path: PathBuf,
    pub bytes: u64,
}

/// How much of the end of a log is read when looking for the crash text.
const LOG_TAIL: u64 = 4 * 1024 * 1024;

/// The folders under `FiveM.app` that can be cleaned: id, path relative to it, selected by default.
const CACHE_PARTS: [(&str, &str, bool); 7] = [
    ("cache", "data/cache", true),
    ("serverCache", "data/server-cache", true),
    ("serverCachePriv", "data/server-cache-priv", true),
    ("nuiStorage", "data/nui-storage", false),
    ("logs", "logs", false),
    ("crashes", "crashes", false),
    ("gameStorage", "data/game-storage", false),
];

/// A junction or symlink: never followed, never counted.
fn is_link(meta: &fs::Metadata) -> bool {
    if meta.file_type().is_symlink() {
        return true;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        meta.file_attributes() & 0x400 != 0
    }
    #[cfg(not(windows))]
    {
        false
    }
}

/// Bytes and file count under `path` (a file counts as itself), skipping links.
fn measure(path: &Path) -> (u64, u64) {
    let (mut bytes, mut files) = (0, 0);
    let mut stack = vec![path.to_path_buf()];
    while let Some(current) = stack.pop() {
        let Ok(meta) = fs::symlink_metadata(&current) else { continue };
        if is_link(&meta) {
            continue;
        }
        if meta.is_dir() {
            if let Ok(entries) = fs::read_dir(&current) {
                stack.extend(entries.flatten().map(|e| e.path()));
            }
        } else {
            bytes += meta.len();
            files += 1;
        }
    }
    (bytes, files)
}

pub fn cache_folders(app_folder: &Path) -> Vec<CacheFolder> {
    CACHE_PARTS
        .iter()
        .map(|(id, rel, recommended)| {
            let path = app_folder.join(rel);
            let exists = path.is_dir() && no_links_below(app_folder, rel);
            let (bytes, files) = if exists { measure(&path) } else { (0, 0) };
            CacheFolder { id: (*id).into(), path, exists, bytes, files, recommended: *recommended }
        })
        .collect()
}

/// Removes everything inside `dir`, keeping `dir`. Links are removed themselves, never entered.
fn empty_folder(dir: &Path, result: &mut CleanResult) {
    let Ok(entries) = fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(meta) = fs::symlink_metadata(&path) else { continue };
        if is_link(&meta) {
            if fs::remove_dir(&path).or_else(|_| fs::remove_file(&path)).is_err() {
                result.skipped += 1;
            }
        } else if meta.is_dir() {
            empty_folder(&path, result);
            // Stays when something inside was in use (already counted).
            let _ = fs::remove_dir(&path);
        } else {
            #[cfg(windows)]
            if meta.permissions().readonly() {
                let mut perms = meta.permissions();
                #[allow(clippy::permissions_set_readonly_false)]
                perms.set_readonly(false);
                let _ = fs::set_permissions(&path, perms);
            }
            match fs::remove_file(&path) {
                Ok(()) => result.freed += meta.len(),
                Err(_) => result.skipped += 1,
            }
        }
    }
}

/// False when `rel` (or a folder on the way to it, like `data`) is a junction or symlink: emptying it would empty
/// whatever it points to, outside FiveM. The app folder itself may be one (moved to another drive).
fn no_links_below(app_folder: &Path, rel: &str) -> bool {
    let mut path = app_folder.to_path_buf();
    rel.split('/').all(|part| {
        path.push(part);
        fs::symlink_metadata(&path).map(|meta| !is_link(&meta)).unwrap_or(true)
    })
}

/// Empties the chosen cache folders (by id), best effort. Unknown ids are ignored; a folder that is a link is left.
pub fn clean(app_folder: &Path, ids: &[String]) -> CleanResult {
    let mut result = CleanResult::default();
    for (id, rel, _) in CACHE_PARTS {
        if ids.iter().any(|i| i == id) {
            if no_links_below(app_folder, rel) {
                empty_folder(&app_folder.join(rel), &mut result);
            } else {
                result.skipped += 1;
            }
        }
    }
    result
}

pub fn crashes(app_folder: &Path, now: DateTime<Utc>) -> CrashReport {
    let folder = app_folder.join("crashes");
    let mut dumps: Vec<(SystemTime, PathBuf)> = fs::read_dir(&folder)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x.eq_ignore_ascii_case("dmp")))
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .collect();
    dumps.sort_by_key(|d| std::cmp::Reverse(d.0));
    let week_ago: SystemTime = (now - chrono::Duration::days(7)).into();
    let last_7_days = dumps.iter().filter(|(at, _)| *at > week_ago).count() as u32;
    let recent = dumps
        .into_iter()
        .take(5)
        .map(|(at, file)| Crash { at: at.into(), message: crash_message(app_folder, at), file })
        .collect();
    CrashReport { last_7_days, recent, folder }
}

/// The crash text from the log that was being written when the crash happened.
fn crash_message(app_folder: &Path, crashed: SystemTime) -> Vec<String> {
    let minute = Duration::from_secs(60);
    let log = fs::read_dir(app_folder.join("logs"))
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| {
            let name = e.file_name().to_string_lossy().to_lowercase();
            name.starts_with("citizenfx_log_") && name.ends_with(".log")
        })
        .filter_map(|e| {
            let meta = e.metadata().ok()?;
            let written = meta.modified().ok()?;
            let created = meta.created().unwrap_or(written);
            (created <= crashed + minute && written + minute * 10 >= crashed).then(|| (written, e.path()))
        })
        .max_by_key(|(written, _)| *written);
    log.map(|(_, path)| crash_text(&read_tail(&path))).unwrap_or_default()
}

/// The last `LOG_TAIL` bytes of a file as lines (FiveM may still have it open).
fn read_tail(path: &Path) -> Vec<String> {
    let read = || -> std::io::Result<Vec<String>> {
        let mut file = fs::File::open(path)?;
        let len = file.metadata()?.len();
        let cut = len > LOG_TAIL;
        if cut {
            file.seek(SeekFrom::Start(len - LOG_TAIL))?;
        }
        let mut bytes = Vec::new();
        file.take(LOG_TAIL).read_to_end(&mut bytes)?;
        let text = String::from_utf8_lossy(&bytes);
        let mut lines = text.lines().map(str::to_owned);
        if cut {
            lines.next(); // a partial line
        }
        Ok(lines.collect())
    };
    read().unwrap_or_default()
}

/// Up to 8 lines after the last "Crash dialog content", prefixes removed.
fn crash_text(lines: &[String]) -> Vec<String> {
    let Some(start) = lines.iter().rposition(|l| l.to_lowercase().contains("crash dialog content")) else {
        return Vec::new();
    };
    lines[start + 1..].iter().take(8).map(|l| strip_log_prefix(l).trim().to_owned()).filter(|l| !l.is_empty()).collect()
}

/// Removes FiveM's log prefix: `[  1234]`, an optional `[tag]`, and an optional `channel/` (same as v1's regex
/// `^\[\s*\d+\]\s*(\[[^\]]*\]\s*)?([^/]*/\s*)?`).
fn strip_log_prefix(line: &str) -> &str {
    let Some(rest) = line.strip_prefix('[') else { return line };
    let Some((number, rest)) = rest.split_once(']') else { return line };
    let number = number.trim();
    if number.is_empty() || !number.bytes().all(|b| b.is_ascii_digit()) {
        return line;
    }
    let mut rest = rest.trim_start();
    if let Some(tagged) = rest.strip_prefix('[') {
        if let Some((_, after)) = tagged.split_once(']') {
            rest = after.trim_start();
        }
    }
    match rest.split_once('/') {
        Some((_, after)) => after.trim_start(),
        None => rest,
    }
}

/// Space used by FiveM's folders and FClient's own, biggest first (empty ones left out).
pub fn disk_usage(app_folder: &Path, data_dir: &Path) -> Vec<Usage> {
    let mut parts: Vec<(&str, PathBuf)> = CACHE_PARTS.iter().map(|(id, rel, _)| (*id, app_folder.join(rel))).collect();
    parts.extend([
        ("mods", app_folder.join("mods")),
        ("plugins", app_folder.join("plugins")),
        ("modsOff", app_folder.join("mods.off")),
        ("pluginsOff", app_folder.join("plugins.off")),
        ("fclientBackups", data_dir.join("pack-backups")),
        ("fclientPacks", data_dir.join("packs")),
        ("fclientProfiles", data_dir.join("profiles")),
    ]);
    let mut usage: Vec<Usage> = parts
        .into_iter()
        .map(|(id, path)| Usage { id: id.into(), bytes: measure(&path).0, path })
        .filter(|u| u.bytes > 0)
        .collect();
    usage.sort_by_key(|u| std::cmp::Reverse(u.bytes));
    usage
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn write(path: &Path, size: usize) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, vec![b'x'; size]).unwrap();
    }

    fn ids(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    /// A directory link to `target` at `link`, or false when the platform won't allow one.
    fn make_dir_link(target: &Path, link: &Path) -> bool {
        #[cfg(windows)]
        {
            std::process::Command::new("cmd")
                .args(["/c", "mklink", "/J"])
                .arg(link)
                .arg(target)
                .output()
                .is_ok_and(|o| o.status.success())
        }
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(target, link).is_ok()
        }
    }

    #[test]
    fn measures_each_folder() {
        let dir = tempfile::tempdir().unwrap();
        let app = dir.path();
        write(&app.join("data/cache/a.bin"), 100);
        write(&app.join("data/cache/sub/b.bin"), 50);
        write(&app.join("logs/x.log"), 7);
        let folders = cache_folders(app);
        let order: Vec<&str> = folders.iter().map(|f| f.id.as_str()).collect();
        assert_eq!(order, ["cache", "serverCache", "serverCachePriv", "nuiStorage", "logs", "crashes", "gameStorage"]);
        let cache = &folders[0];
        assert!(cache.exists && cache.recommended);
        assert_eq!((cache.bytes, cache.files), (150, 2));
        assert!(!folders[1].exists);
        assert_eq!(folders[1].bytes, 0);
        assert!(!folders[4].recommended);
        assert_eq!(folders[4].bytes, 7);
    }

    #[test]
    fn clean_empties_but_keeps_folders_and_ignores_unknown_ids() {
        let dir = tempfile::tempdir().unwrap();
        let app = dir.path();
        write(&app.join("data/cache/a.bin"), 100);
        write(&app.join("data/cache/sub/b.bin"), 50);
        write(&app.join("logs/x.log"), 7);
        let result = clean(app, &ids(&["cache", "nonsense", "../logs"]));
        assert_eq!(result, CleanResult { freed: 150, skipped: 0 });
        assert!(app.join("data/cache").is_dir());
        assert_eq!(fs::read_dir(app.join("data/cache")).unwrap().count(), 0);
        assert!(app.join("logs/x.log").is_file());
    }

    #[test]
    fn links_are_not_followed() {
        let dir = tempfile::tempdir().unwrap();
        let app = dir.path().join("app");
        let outside = dir.path().join("outside");
        write(&outside.join("keep.txt"), 1000);
        fs::create_dir_all(app.join("data/cache")).unwrap();
        write(&app.join("data/cache/a.bin"), 10);
        if !make_dir_link(&outside, &app.join("data/cache/link")) {
            eprintln!("can't create a link here, skipping");
            return;
        }
        assert_eq!(cache_folders(&app)[0].bytes, 10);
        let result = clean(&app, &ids(&["cache"]));
        assert_eq!(result.freed, 10);
        assert!(outside.join("keep.txt").is_file(), "the link's target is untouched");
        assert_eq!(fs::read_dir(app.join("data/cache")).unwrap().count(), 0);
    }

    #[test]
    fn a_cache_folder_that_is_a_link_is_left_alone() {
        let dir = tempfile::tempdir().unwrap();
        let app = dir.path().join("app");
        let outside = dir.path().join("outside");
        write(&outside.join("cache/keep.txt"), 1000);
        write(&outside.join("logs/keep.log"), 10);
        fs::create_dir_all(&app).unwrap();
        // `data` itself, and `logs`, point somewhere else.
        if !make_dir_link(&outside, &app.join("data")) || !make_dir_link(&outside.join("logs"), &app.join("logs")) {
            eprintln!("can't create a link here, skipping");
            return;
        }
        let folders = cache_folders(&app);
        assert!(!folders[0].exists && !folders[4].exists);
        let result = clean(&app, &ids(&["cache", "logs"]));
        assert_eq!(result, CleanResult { freed: 0, skipped: 2 });
        assert!(outside.join("cache/keep.txt").is_file());
        assert!(outside.join("logs/keep.log").is_file());
    }

    fn set_time(path: &Path, at: SystemTime) {
        fs::OpenOptions::new().write(true).open(path).unwrap().set_modified(at).unwrap();
    }

    #[test]
    fn crashes_match_the_log_and_strip_prefixes() {
        let dir = tempfile::tempdir().unwrap();
        let app = dir.path();
        let now = SystemTime::now();
        let ago = |mins: u64| now - Duration::from_secs(mins * 60);
        write(&app.join("crashes/new.dmp"), 5);
        write(&app.join("crashes/old.dmp"), 5);
        write(&app.join("crashes/note.txt"), 5);
        set_time(&app.join("crashes/new.dmp"), now);
        set_time(&app.join("crashes/old.dmp"), ago(60 * 24 * 10));
        let log = "[  1000] starting\n[  2000] [Game] CitizenFX/ Crash dialog content:\n[  2001] [Game] CitizenFX/ Line one\n[  2002] plain\n\nlast\n";
        fs::create_dir_all(app.join("logs")).unwrap();
        fs::write(app.join("logs/CitizenFX_log_2026.log"), log).unwrap();
        set_time(&app.join("logs/CitizenFX_log_2026.log"), ago(1));
        fs::write(app.join("logs/CitizenFX_log_other.log"), "[  1] x/ Crash dialog content\nwrong").unwrap();
        set_time(&app.join("logs/CitizenFX_log_other.log"), ago(60 * 24));

        let report = crashes(app, now.into());
        assert_eq!(report.last_7_days, 1);
        assert_eq!(report.recent.len(), 2);
        assert!(report.recent[0].file.ends_with("new.dmp"));
        assert_eq!(report.recent[0].message, ["Line one", "plain", "last"]);
        assert!(report.recent[1].message.is_empty());
        assert!(report.folder.ends_with("crashes"));
    }

    #[test]
    fn crashes_without_folder_or_log_are_empty() {
        let dir = tempfile::tempdir().unwrap();
        let report = crashes(dir.path(), Utc::now());
        assert_eq!(report.last_7_days, 0);
        assert!(report.recent.is_empty());
    }

    #[test]
    fn only_the_log_tail_is_read() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("big.log");
        let mut text = "[  1] a/ Crash dialog content\nfirst\n".to_string();
        text.push_str(&"filler line\n".repeat(400_000));
        fs::write(&path, text).unwrap();
        assert!(fs::metadata(&path).unwrap().len() > LOG_TAIL);
        assert!(crash_text(&read_tail(&path)).is_empty());
    }

    #[test]
    fn disk_usage_is_biggest_first_without_empty_entries() {
        let dir = tempfile::tempdir().unwrap();
        let app = dir.path().join("FiveM.app");
        let data = dir.path().join("FClient");
        write(&app.join("mods/a.rpf"), 10);
        write(&app.join("data/cache/c"), 300);
        write(&app.join("mods.off/b.rpf"), 20);
        write(&data.join("packs/p/x"), 100);
        write(&data.join("pack-backups/b/y"), 5);
        fs::create_dir_all(app.join("logs")).unwrap();
        let usage = disk_usage(&app, &data);
        let got: Vec<(&str, u64)> = usage.iter().map(|u| (u.id.as_str(), u.bytes)).collect();
        assert_eq!(got, [("cache", 300), ("fclientPacks", 100), ("modsOff", 20), ("mods", 10), ("fclientBackups", 5)]);
    }

    #[test]
    fn log_prefixes() {
        assert_eq!(strip_log_prefix("[  2001] [Game] CitizenFX/ Line"), "Line");
        assert_eq!(strip_log_prefix("[ 12] hello"), "hello");
        assert_eq!(strip_log_prefix("no prefix"), "no prefix");
    }
}
