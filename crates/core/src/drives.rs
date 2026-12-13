//! Whether a folder is on this PC's own drives.

#[cfg(windows)]
use std::path::Prefix;
use std::path::{Component, Path};

/// A full path on one of this PC's own drives: not a network share (`\\server\share`) or a drive letter mapped to
/// one. A folder there could hand FClient a FiveM to start, or take what it writes.
#[cfg(windows)]
pub fn on_this_pc(path: &Path) -> bool {
    let mut components = path.components();
    let letter = match components.next() {
        Some(Component::Prefix(p)) => match p.kind() {
            Prefix::Disk(letter) | Prefix::VerbatimDisk(letter) => letter,
            _ => return false,
        },
        _ => return false,
    };
    matches!(components.next(), Some(Component::RootDir))
        && components.all(|c| matches!(c, Component::Normal(_)))
        && !is_network_drive(letter)
}

/// A drive letter mapped to a network share. Asks Windows only about the drive, so it never waits on the network.
#[cfg(windows)]
fn is_network_drive(letter: u8) -> bool {
    use windows_sys::Win32::Storage::FileSystem::GetDriveTypeW;
    use windows_sys::Win32::System::WindowsProgramming::DRIVE_REMOTE;
    let root: Vec<u16> = format!("{}:\\", letter as char).encode_utf16().chain([0]).collect();
    // SAFETY: a NUL-terminated UTF-16 string that outlives the call.
    unsafe { GetDriveTypeW(root.as_ptr()) == DRIVE_REMOTE }
}

/// Free bytes on the drive holding `dir` (which must exist), for this user; None when Windows can't say.
#[cfg(windows)]
pub fn free_space(dir: &Path) -> Option<u64> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    let wide: Vec<u16> = dir.as_os_str().encode_wide().chain([0]).collect();
    let mut free = 0u64;
    // SAFETY: a NUL-terminated UTF-16 path and a valid out pointer; the other two outputs are optional.
    let ok = unsafe { GetDiskFreeSpaceExW(wide.as_ptr(), &mut free, std::ptr::null_mut(), std::ptr::null_mut()) };
    (ok != 0).then_some(free)
}

#[cfg(not(windows))]
pub fn free_space(_dir: &Path) -> Option<u64> {
    None
}

#[cfg(not(windows))]
pub fn on_this_pc(path: &Path) -> bool {
    path.is_absolute() && path.components().all(|c| !matches!(c, Component::ParentDir))
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn only_full_paths_on_local_drives() {
        for ok in [r"C:\Games\FiveM", r"C:\FiveM.app", r"\\?\C:\Games\FiveM"] {
            assert!(on_this_pc(Path::new(ok)), "{ok}");
        }
        for bad in [r"\\server\share\FiveM", r"\\?\UNC\server\share\FiveM", r"FiveM", r"C:FiveM", r"C:\Games\..\Windows", r"\Games"] {
            assert!(!on_this_pc(Path::new(bad)), "{bad}");
        }
    }

    #[test]
    fn free_space_of_a_real_folder() {
        let dir = std::env::temp_dir();
        assert!(free_space(&dir).is_some_and(|free| free > 0));
        assert_eq!(free_space(Path::new(r"C:\does\not\exist\fclient")), None);
    }
}
