//! FClient's own files. JSON, written atomically (a temp file renamed over the old one), so a crash or power cut
//! never leaves half a file.

use serde::{de::DeserializeOwned, Serialize};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// `%APPDATA%\FClient`, or `FCLIENT_DATA_DIR` (tests and development never touch the real data).
pub fn data_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("FCLIENT_DATA_DIR").filter(|d| !d.is_empty()) {
        return PathBuf::from(dir);
    }
    let base = std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."));
    base.join("FClient")
}

/// Reads a JSON file; a missing or broken file gives the default (a broken one is kept aside as `.bad`).
pub fn load<T: DeserializeOwned + Default>(path: &Path) -> T {
    let Ok(text) = fs::read_to_string(path) else { return T::default() };
    serde_json::from_str(&text).unwrap_or_else(|err| {
        log::warn!("{} is unreadable ({err}); starting fresh", path.display());
        let _ = fs::rename(path, path.with_extension("bad"));
        T::default()
    })
}

pub fn save<T: Serialize>(path: &Path, value: &T) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let temp = path.with_extension("tmp");
    fs::write(&temp, serde_json::to_vec_pretty(value).map_err(io::Error::other)?)?;
    fs::rename(&temp, path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    #[test]
    fn saves_and_loads_and_survives_garbage() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sub").join("x.json");
        let value: BTreeMap<String, u32> = [("a".to_string(), 1)].into();
        save(&path, &value).unwrap();
        assert_eq!(load::<BTreeMap<String, u32>>(&path), value);

        fs::write(&path, b"{not json").unwrap();
        assert!(load::<BTreeMap<String, u32>>(&path).is_empty());
        assert!(path.with_extension("bad").exists());
    }
}
