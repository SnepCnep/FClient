//! Everything about FiveM itself: where it is, whether it runs, which servers it joined, and joining one.
//! Hard rule: only files, the process list and FiveM's own join links (`fivem://`, `cfx://`). Never injection, hooks or
//! memory reads.

pub mod disconnect;
pub mod gta;
pub mod history;
pub mod install;
pub mod process;

pub use install::{detect, detect_enhanced, Edition, FiveMInstall, Installs};

use std::io;

/// Opens `<scheme>://connect/<address>` (see [`Installs::link_scheme`]). FiveM refuses links that weren't started by the
/// Windows shell or a browser, so the link is handed to explorer.exe, which opens it like a click would.
pub fn join(address: &str, scheme: &str) -> io::Result<()> {
    let url = crate::address::connect_url(address, scheme)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "That isn't a server address."))?;
    open_with_shell(&url)
}

/// Starts FiveM's launcher.
pub fn launch(install: &FiveMInstall) -> io::Result<()> {
    std::process::Command::new(install.launcher_exe()).current_dir(&install.folder).spawn().map(|_| ())
}

#[cfg(windows)]
fn open_with_shell(url: &str) -> io::Result<()> {
    std::process::Command::new("explorer.exe").arg(url).spawn().map(|_| ())
}

#[cfg(not(windows))]
fn open_with_shell(_url: &str) -> io::Result<()> {
    Err(io::Error::new(io::ErrorKind::Unsupported, "FiveM only runs on Windows."))
}
