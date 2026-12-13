//! FiveM's processes, from the Windows process list only. Nothing here opens, reads or touches the game's memory:
//! the only per-process calls ask Windows when a process started and where its exe is (which tells FiveM Legacy from
//! FiveM Enhanced).
//!
//! FiveM runs as several processes: `FiveM.exe` (launcher), `FiveM_b3258_GTAProcess.exe` (the game),
//! `FiveM_ChromeBrowser.exe`, … The game process running means the player is in the game. FiveM for GTAV Enhanced
//! runs the game as `GTA5_Enhanced.exe` from its own cache (`…\FiveM for GTAV Enhanced\gamecache\…`); the same exe
//! name from the game's own folder is plain GTA V, not FiveM.

use std::path::PathBuf;
use std::time::SystemTime;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FiveMState {
    /// Any FiveM process (launcher, updater or game).
    pub running: bool,
    /// The game itself.
    pub game: bool,
    /// When the earliest FiveM process started.
    pub started_at: Option<SystemTime>,
    /// The game process's exe, when Windows says (see `Installs::edition_of`).
    pub game_exe: Option<PathBuf>,
}

/// A process name that belongs to FiveM.
pub fn is_fivem(name: &str) -> bool {
    name.len() >= 5 && name[..5].eq_ignore_ascii_case("fivem")
}

/// The game process (as opposed to the launcher or the browser processes).
pub fn is_game(name: &str) -> bool {
    (is_fivem(name) && name.to_ascii_lowercase().contains("gtaprocess")) || is_enhanced_game(name)
}

/// The name FiveM for GTAV Enhanced's game process has (shared with plain GTA V Enhanced: see [`is_fivem_path`]).
pub fn is_enhanced_game(name: &str) -> bool {
    name.eq_ignore_ascii_case("GTA5_Enhanced.exe")
}

/// An exe that runs from one of FiveM's folders (a folder whose name starts with "FiveM").
pub fn is_fivem_path(path: &std::path::Path) -> bool {
    path.parent().is_some_and(|dir| dir.components().any(|c| is_fivem(&c.as_os_str().to_string_lossy())))
}

#[cfg(windows)]
mod imp {
    use super::*;
    use std::os::windows::ffi::OsStringExt;
    use std::time::{Duration, UNIX_EPOCH};
    use windows_sys::Win32::Foundation::{CloseHandle, FILETIME, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
    };
    use windows_sys::Win32::System::Threading::{
        GetProcessTimes, OpenProcess, QueryFullProcessImageNameW, TerminateProcess, PROCESS_NAME_WIN32,
        PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_TERMINATE,
    };

    /// (pid, exe name) of every FiveM process.
    fn fivem_processes() -> Vec<(u32, String)> {
        let own = std::process::id();
        let mut found = Vec::new();
        // SAFETY: plain Win32 calls with a correctly sized entry; the snapshot handle is closed below.
        unsafe {
            let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
            if snapshot == INVALID_HANDLE_VALUE {
                return found;
            }
            let mut entry: PROCESSENTRY32W = std::mem::zeroed();
            entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
            let mut ok = Process32FirstW(snapshot, &mut entry) != 0;
            while ok {
                let len = entry.szExeFile.iter().position(|&c| c == 0).unwrap_or(entry.szExeFile.len());
                let name = String::from_utf16_lossy(&entry.szExeFile[..len]);
                // Enhanced's game shares its exe name with plain GTA V: only the one in FiveM's folders counts.
                let pid = entry.th32ProcessID;
                if pid != own && (is_fivem(&name) || (is_enhanced_game(&name) && exe_path(pid).is_some_and(|p| is_fivem_path(&p)))) {
                    found.push((pid, name));
                }
                ok = Process32NextW(snapshot, &mut entry) != 0;
            }
            CloseHandle(snapshot);
        }
        found
    }

    fn started_at(pid: u32) -> Option<SystemTime> {
        // SAFETY: the handle is checked and closed; GetProcessTimes only writes the four FILETIMEs.
        unsafe {
            let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if handle.is_null() {
                return None;
            }
            let zero = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
            let (mut created, mut exited, mut kernel, mut user) = (zero, zero, zero, zero);
            let ok = GetProcessTimes(handle, &mut created, &mut exited, &mut kernel, &mut user) != 0;
            CloseHandle(handle);
            if !ok {
                return None;
            }
            // FILETIME: 100 ns ticks since 1601-01-01.
            let ticks = (u64::from(created.dwHighDateTime) << 32) | u64::from(created.dwLowDateTime);
            let unix_ticks = ticks.checked_sub(116_444_736_000_000_000)?;
            Some(UNIX_EPOCH + Duration::from_nanos(unix_ticks * 100))
        }
    }

    /// The full path of a process's exe (a question to Windows about the process, not a look inside it).
    pub(super) fn exe_path(pid: u32) -> Option<PathBuf> {
        // SAFETY: the handle is checked and closed; the call writes at most `len` UTF-16 units into `buf`.
        unsafe {
            let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if handle.is_null() {
                return None;
            }
            let mut buf = [0u16; 1024];
            let mut len = buf.len() as u32;
            let ok = QueryFullProcessImageNameW(handle, PROCESS_NAME_WIN32, buf.as_mut_ptr(), &mut len) != 0;
            CloseHandle(handle);
            ok.then(|| PathBuf::from(std::ffi::OsString::from_wide(&buf[..len as usize])))
        }
    }

    pub fn state() -> FiveMState {
        let processes = fivem_processes();
        let game = processes.iter().find(|(_, name)| is_game(name));
        FiveMState {
            running: !processes.is_empty(),
            game: game.is_some(),
            started_at: processes.iter().filter_map(|(pid, _)| started_at(*pid)).min(),
            game_exe: game.and_then(|(pid, _)| exe_path(*pid)),
        }
    }

    /// Ends every FiveM process (used to rejoin another server while the game runs).
    pub fn close_all() {
        for (pid, _) in fivem_processes() {
            // SAFETY: the handle is checked and closed.
            unsafe {
                let handle = OpenProcess(PROCESS_TERMINATE, 0, pid);
                if !handle.is_null() {
                    TerminateProcess(handle, 0);
                    CloseHandle(handle);
                }
            }
        }
    }
}

#[cfg(not(windows))]
mod imp {
    use super::FiveMState;
    pub fn state() -> FiveMState {
        FiveMState::default()
    }
    pub fn close_all() {}
}

/// What FiveM is doing right now (a process-list snapshot; cheap enough to call every few seconds).
pub fn state() -> FiveMState {
    imp::state()
}

pub fn close_all() {
    imp::close_all()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognises_fivem_process_names() {
        assert!(is_fivem("FiveM.exe"));
        assert!(is_game("FiveM_b3258_GTAProcess.exe"));
        assert!(!is_game("FiveM_ChromeBrowser.exe"));
        assert!(!is_fivem("FClient.exe"));
        assert!(is_game("GTA5_Enhanced.exe"));
        assert!(is_fivem_path(std::path::Path::new(r"C:\Users\a\AppData\Local\FiveM for GTAV Enhanced\gamecache\gamecache_gen9\1158_16\GTA5_Enhanced.exe")));
        assert!(!is_fivem_path(std::path::Path::new(r"D:\Games\Epic Games\GTAVEnhanced\GTA5_Enhanced.exe")));
        assert!(!is_fivem("Five"));
    }

    #[cfg(windows)]
    #[test]
    fn windows_tells_a_process_exe_path() {
        let own = std::env::current_exe().unwrap();
        assert_eq!(imp::exe_path(std::process::id()), Some(own));
    }
}
