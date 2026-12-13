//! FClient's core: everything the desktop app does that isn't UI. No Tauri here, so it builds and tests on its own
//! (`cargo test -p fclient-core`).
//!
//! Hard rules (see CONTRIBUTING.md): never inject into, hook or read the memory of FiveM/GTA; no ban-evasion tooling
//! (no hardware IDs, tokens or spoofing); FiveM is only read through its files and the process list, and joined
//! through its own `fivem://` link.

pub mod account;
pub mod address;
pub mod api;
pub mod browse;
pub mod cfx;
pub mod drives;
pub mod fivem;
pub mod loopback;
pub mod maintenance;
pub mod mods;
pub mod overlay;
pub mod packs;
pub mod playtime;
pub mod profiles;
pub mod protocol;
pub mod settings;
pub mod shortcuts;
pub mod store;
pub mod sync;
pub mod update;
pub mod work;

/// The HTTP client crate, so the app uses the same version.
pub use reqwest;
