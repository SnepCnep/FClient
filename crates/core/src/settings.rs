//! Preferences. Synced ones live with the account (sent in syncs); local ones stay on this PC.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::BTreeMap;
use std::path::PathBuf;
use uuid::Uuid;

/// Settings that follow the account to every PC (the backend's `settingsSchema`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SyncedSettings {
    /// "system", "dark" or "light".
    pub theme: String,
    /// "en" or "nl".
    pub language: String,
    pub track_playtime: bool,
    pub auto_add_servers: bool,
    /// Friends see which server you play on (otherwise only "playing").
    pub share_activity: bool,
    pub notify_friend_playing: bool,
    pub notify_friend_on_my_servers: bool,
    pub notify_friend_same_server: bool,
    pub appear_offline: bool,
    /// "everyone", "key" (only with your friend key) or "nobody".
    pub friend_requests: String,
    /// Keys this version doesn't know (from v1 or a newer client): kept as they are.
    #[serde(flatten)]
    pub other: Map<String, Value>,
}

impl Default for SyncedSettings {
    fn default() -> Self {
        Self {
            theme: "system".into(),
            language: "en".into(),
            track_playtime: true,
            auto_add_servers: true,
            share_activity: true,
            notify_friend_playing: true,
            notify_friend_on_my_servers: true,
            notify_friend_same_server: true,
            appear_offline: false,
            friend_requests: "everyone".into(),
            other: Map::new(),
        }
    }
}

impl SyncedSettings {
    pub fn from_map(map: &Map<String, Value>) -> Self {
        serde_json::from_value(Value::Object(map.clone())).unwrap_or_default()
    }

    pub fn to_map(&self) -> Map<String, Value> {
        match serde_json::to_value(self) {
            Ok(Value::Object(map)) => map,
            _ => Map::new(),
        }
    }

    /// Any friend notification is on (then the tray keeps the friend list fresh).
    pub fn wants_friend_updates(&self) -> bool {
        self.notify_friend_playing || self.notify_friend_on_my_servers || self.notify_friend_same_server
    }
}

/// Settings for this PC only.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct LocalSettings {
    /// Closing the window keeps FClient in the tray.
    pub close_to_tray: bool,
    pub start_with_windows: bool,
    /// The FiveM (Legacy) folder the user picked (None = detect).
    pub fivem_folder: Option<PathBuf>,
    /// The FiveM for GTAV Enhanced folder the user picked (None = try the likely folders).
    pub enhanced_folder: Option<PathBuf>,
    /// Joining while the game runs closes it first (FiveM can't switch servers from a link).
    pub restart_on_join: bool,
    /// Graphics pack per saved server ("none" = no pack there), applied on join while FiveM is closed.
    pub server_packs: BTreeMap<Uuid, String>,
    /// Settings profile per saved server, applied on join while FiveM is closed.
    pub server_profiles: BTreeMap<Uuid, String>,
    /// The GTA V (Legacy) folder the user picked (None = search).
    pub gta_folder: Option<PathBuf>,
    /// The GTA V Enhanced folder the user picked (None = search).
    pub gta_enhanced_folder: Option<PathBuf>,
    /// Rejoin after a crash, or also after a lost connection. Never after a kick or ban.
    pub reconnect: crate::fivem::disconnect::ReconnectMode,
    /// A notification when you drop out of a server (crash, kick, ban, lost connection).
    pub notify_disconnect: bool,
    /// What you play, in your Discord status (only while you share your activity and don't appear offline).
    pub discord_status: bool,
    /// FClient is used without an account: servers, playtime and settings stay on this PC (`accounts/offline.json`).
    pub offline: bool,
}

impl Default for LocalSettings {
    fn default() -> Self {
        Self {
            close_to_tray: true,
            start_with_windows: false,
            fivem_folder: None,
            enhanced_folder: None,
            restart_on_join: true,
            server_packs: BTreeMap::new(),
            server_profiles: BTreeMap::new(),
            gta_folder: None,
            gta_enhanced_folder: None,
            reconnect: crate::fivem::disconnect::ReconnectMode::Off,
            notify_disconnect: true,
            discord_status: true,
            offline: false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unknown_keys_survive_a_round_trip() {
        let mut map = Map::new();
        map.insert("accent".into(), "blue".into());
        map.insert("appearOffline".into(), true.into());
        let settings = SyncedSettings::from_map(&map);
        assert!(settings.appear_offline);
        assert!(settings.track_playtime, "missing keys get their default");
        let back = settings.to_map();
        assert_eq!(back["accent"], "blue");
        assert_eq!(back["appearOffline"], true);
    }

    #[test]
    fn a_wrong_type_falls_back_to_defaults() {
        let mut map = Map::new();
        map.insert("trackPlaytime".into(), "yes".into());
        assert_eq!(SyncedSettings::from_map(&map), SyncedSettings::default());
    }
}
