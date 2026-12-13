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
    /// The in-game overlay: a panel opened with a shortcut, a friends widget and notifications over the game.
    pub overlay: OverlaySettings,
}

/// A window's top-left corner on the screen, in physical pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Position {
    pub x: i32,
    pub y: i32,
}

/// The in-game overlay (Settings → In-game overlay). Its windows show only while the game's window is in front, and
/// only over a game in borderless or windowed mode.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct OverlaySettings {
    pub enabled: bool,
    /// Opens the panel over the game, e.g. "Ctrl+Shift+F".
    pub hotkey: String,
    /// What the panel shows.
    pub panel_server: bool,
    pub panel_friends: bool,
    pub panel_requests: bool,
    /// Where the panel was dragged to; None: top right.
    pub panel_position: Option<Position>,
    /// The friends widget: small pills over the game that clicks go through, like a voice overlay.
    pub widget: bool,
    /// "server": friends on your server; "online": every friend who's online.
    pub widget_friends: String,
    pub widget_server: bool,
    pub widget_session: bool,
    pub widget_clock: bool,
    /// Only while the game is in front (otherwise also while it runs behind other windows).
    pub widget_only_in_game: bool,
    /// Where the widget was dragged to; None: top left.
    pub widget_position: Option<Position>,
    /// 0.4–1: how solid the panel's and widget's backgrounds are.
    pub opacity: f64,
    /// 0.8–1.4: the size of the panel, widget and notifications.
    pub scale: f64,
    /// Notifications over the game (Windows' own often don't show over a game).
    pub toasts: bool,
    /// "top-right", "top-left", "bottom-right" or "bottom-left".
    pub toast_corner: String,
    pub toast_seconds: u32,
}

impl Default for OverlaySettings {
    fn default() -> Self {
        Self {
            enabled: true,
            hotkey: crate::overlay::DEFAULT_HOTKEY.into(),
            panel_server: true,
            panel_friends: true,
            panel_requests: true,
            panel_position: None,
            widget: true,
            widget_friends: "server".into(),
            widget_server: true,
            widget_session: true,
            widget_clock: false,
            widget_only_in_game: true,
            widget_position: None,
            opacity: 0.9,
            scale: 1.0,
            toasts: true,
            toast_corner: "top-right".into(),
            toast_seconds: 6,
        }
    }
}

impl OverlaySettings {
    /// The same settings with every number in its range and every choice one of its options (the file can be edited
    /// by hand, and the window sends what it has).
    pub fn sanitized(mut self) -> Self {
        let defaults = Self::default();
        self.opacity = if self.opacity.is_finite() { self.opacity.clamp(0.4, 1.0) } else { defaults.opacity };
        self.scale = if self.scale.is_finite() { self.scale.clamp(0.8, 1.4) } else { defaults.scale };
        self.toast_seconds = self.toast_seconds.clamp(2, 30);
        if !matches!(self.widget_friends.as_str(), "server" | "online") {
            self.widget_friends = defaults.widget_friends;
        }
        if !matches!(self.toast_corner.as_str(), "top-right" | "top-left" | "bottom-right" | "bottom-left") {
            self.toast_corner = defaults.toast_corner;
        }
        if crate::overlay::hotkey_for_registration(&self.hotkey).is_none() {
            self.hotkey = defaults.hotkey;
        }
        self
    }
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
            overlay: OverlaySettings::default(),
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
    fn overlay_settings_stay_in_range() {
        let wild = OverlaySettings {
            opacity: 7.0,
            scale: f64::NAN,
            toast_seconds: 0,
            widget_friends: "everyone".into(),
            toast_corner: "middle".into(),
            hotkey: "F".into(),
            ..OverlaySettings::default()
        }
        .sanitized();
        assert_eq!((wild.opacity, wild.scale, wild.toast_seconds), (1.0, 1.0, 2));
        assert_eq!((wild.widget_friends.as_str(), wild.toast_corner.as_str(), wild.hotkey.as_str()), ("server", "top-right", "Ctrl+Shift+F"));
        // Older settings files have no overlay yet: it gets the defaults.
        let old: LocalSettings = serde_json::from_str(r#"{"closeToTray":false}"#).unwrap();
        assert_eq!(old.overlay, OverlaySettings::default());
    }

    #[test]
    fn a_wrong_type_falls_back_to_defaults() {
        let mut map = Map::new();
        map.insert("trackPlaytime".into(), "yes".into());
        assert_eq!(SyncedSettings::from_map(&map), SyncedSettings::default());
    }
}
