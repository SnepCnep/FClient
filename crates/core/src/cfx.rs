//! Live server info, read the way FiveM's server browser does: cfx.re servers from the public Cfx.re list, `ip:port`
//! servers from their own `/dynamic.json`. Never through the FClient backend. Best effort: failures count as offline.
//! Only player names and pings are kept, never identifiers.

use crate::address;
use regex::Regex;
use serde::Serialize;
use serde_json::Value;
use std::sync::LazyLock;
use std::time::Duration;

const SERVER_LIST: &str = "https://frontend.cfx-services.net/api/servers";
/// Cfx.re's image host, where a listing's icon (`icon_url`) and banner (`banner_detail`) live.
const CFX_IMAGES: &str = "https://cfx-server-metadata.cfx-services.net/";
static COLOR_CODES: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\^\d").unwrap());

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Player {
    pub name: String,
    pub ping: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerStatus {
    pub online: bool,
    pub name: Option<String>,
    pub players: i64,
    pub max_players: i64,
    pub player_list: Vec<Player>,
    /// An https URL (Cfx.re list) or none.
    pub icon_url: Option<String>,
    /// The listing's wide banner, on Cfx.re's image host, or none.
    pub banner_url: Option<String>,
    /// For cfx.re servers: the addresses FiveM connects to (what its history stores).
    pub endpoints: Vec<String>,
    /// `sv_pureLevel` (none = off). See [`ModPolicy`] for what each level lets through.
    pub pure_level: Option<u8>,
    pub locale: Option<String>,
    /// Which FiveM the server runs on, from its listing's `gamename` (None: not listed, or not a FiveM server).
    pub edition: Option<crate::fivem::Edition>,
}

/// Which of the player's mods a server lets load, from its pure mode (docs.fivem.net, `sv_pureLevel`):
/// level 1 "will block all modified client files except audio files and known graphics mods", level 2 "will block all
/// modified client files". FiveM for GTAV Enhanced always runs pure mode, and "while Enhanced is in early access,
/// graphic mods cannot be used".
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ModPolicy {
    /// No pure mode: every mod loads.
    AllMods,
    /// Pure level 1: graphics and audio mods load, everything else (models, scripts, plugins …) is ignored.
    GraphicsAndAudio,
    /// Pure level 2, or FiveM for GTAV Enhanced (early access): no mods load.
    NoMods,
}

impl ModPolicy {
    pub fn of(pure_level: Option<u8>, edition: crate::fivem::Edition) -> Self {
        if !edition.allows_graphics_mods() {
            return ModPolicy::NoMods;
        }
        match pure_level.unwrap_or(0) {
            0 => ModPolicy::AllMods,
            1 => ModPolicy::GraphicsAndAudio,
            _ => ModPolicy::NoMods,
        }
    }

    /// A graphics pack shows on such a server (on level 1 only its graphics files do).
    pub fn graphics_packs_work(self) -> bool {
        self != ModPolicy::NoMods
    }
}

impl ServerStatus {
    pub fn mod_policy(&self, edition: crate::fivem::Edition) -> ModPolicy {
        ModPolicy::of(self.pure_level, edition)
    }
}

pub fn client() -> reqwest::Client {
    reqwest::Client::builder()
        .user_agent(concat!("FClient/", env!("CARGO_PKG_VERSION"), " (+https://github.com/SnepCnep/fclient)"))
        .timeout(Duration::from_secs(6))
        .gzip(true)
        .build()
        .expect("HTTP client")
}

pub async fn status(http: &reqwest::Client, server_address: &str) -> ServerStatus {
    match address::join_code_of(server_address) {
        Some(code) => from_list(http, &code).await,
        None => from_server(http, server_address).await,
    }
    .unwrap_or_default()
}

async fn from_list(http: &reqwest::Client, code: &str) -> Option<ServerStatus> {
    let response = http.get(format!("{SERVER_LIST}/single/{code}")).send().await.ok()?;
    if response.status().as_u16() == 404 {
        return Some(ServerStatus::default()); // Only running servers are listed.
    }
    let root: Value = response.error_for_status().ok()?.json().await.ok()?;
    Some(parse_list_entry(code, &root))
}

/// A server image from its listing, kept only when it is on Cfx.re's image host: the window never loads images from
/// hosts a server picks itself (they could track who looks at the list).
pub fn cfx_image(url: &str) -> Option<String> {
    let url = url.trim();
    let path = url.strip_prefix(CFX_IMAGES)?;
    (!path.is_empty() && url.len() <= 300 && !url.contains(|c: char| c.is_whitespace() || c.is_control() || matches!(c, '"' | '\\' | '<' | '>')))
        .then(|| url.to_string())
}

/// One server from the Cfx.re list (`{ "EndPoint": …, "Data": { … } }`).
pub fn parse_list_entry(code: &str, root: &Value) -> ServerStatus {
    let data = &root["Data"];
    let vars = &data["vars"];
    let name = vars["sv_projectName"].as_str().filter(|s| !s.trim().is_empty()).or_else(|| data["hostname"].as_str());
    ServerStatus {
        online: true,
        name: name.map(clean),
        players: int(&data["clients"]),
        max_players: int(&data["sv_maxclients"]),
        player_list: players(&data["players"]),
        icon_url: vars["icon_url"]
            .as_str()
            .and_then(cfx_image)
            .or_else(|| data["iconVersion"].as_i64().map(|v| format!("{SERVER_LIST}/icon/{code}/{v}.png"))),
        banner_url: vars["banner_detail"].as_str().and_then(cfx_image),
        endpoints: endpoints(&data["connectEndPoints"]),
        pure_level: u8::try_from(int(&vars["sv_pureLevel"])).ok().filter(|l| *l > 0),
        locale: vars["locale"].as_str().map(String::from),
        edition: crate::fivem::Edition::of_game(vars["gamename"].as_str().unwrap_or_default()),
    }
}

/// A server's connect endpoints (the owner chooses them): at most 8 real host:port addresses, normalized.
fn endpoints(value: &Value) -> Vec<String> {
    let list = value.as_array().map(Vec::as_slice).unwrap_or_default();
    list.iter().filter_map(Value::as_str).filter(|e| e.len() <= 100).filter_map(address::normalize_endpoint).take(8).collect()
}

/// What a server's own status pages may be: enough for 2048 players, not a memory bomb.
const MAX_SERVER_JSON: usize = 256 * 1024;

/// For asking a server directly: it may not send the request on elsewhere (a redirect to this PC or its network).
fn probe_client() -> &'static reqwest::Client {
    static CLIENT: LazyLock<reqwest::Client> = LazyLock::new(|| {
        reqwest::Client::builder()
            .user_agent(concat!("FClient/", env!("CARGO_PKG_VERSION"), " (+https://github.com/SnepCnep/fclient)"))
            .timeout(Duration::from_secs(6))
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .expect("HTTP client")
    });
    &CLIENT
}

/// A server's JSON page, read up to [`MAX_SERVER_JSON`] bytes (None when it's bigger, missing or not JSON).
async fn server_json(url: &str) -> Option<Value> {
    let mut response = probe_client().get(url).send().await.ok()?.error_for_status().ok()?;
    if response.content_length().is_some_and(|n| n > MAX_SERVER_JSON as u64) {
        return None;
    }
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.ok()? {
        if body.len() + chunk.len() > MAX_SERVER_JSON {
            return None;
        }
        body.extend_from_slice(&chunk);
    }
    serde_json::from_slice(&body).ok()
}

async fn from_server(_http: &reqwest::Client, server_address: &str) -> Option<ServerStatus> {
    let host = address::with_port(&address::normalize(server_address)?.address);
    // Most servers answer on http; some join addresses sit behind https.
    for scheme in ["http", "https"] {
        let Some(root) = server_json(&format!("{scheme}://{host}/dynamic.json")).await else { continue };
        let player_list = server_json(&format!("{scheme}://{host}/players.json")).await.map(|v| players(&v)).unwrap_or_default();
        return Some(ServerStatus {
            online: true,
            name: root["hostname"].as_str().map(clean),
            players: int(&root["clients"]),
            max_players: int(&root["sv_maxclients"]),
            player_list,
            ..ServerStatus::default()
        });
    }
    Some(ServerStatus::default())
}

fn players(value: &Value) -> Vec<Player> {
    let mut list: Vec<Player> = value
        .as_array()
        .map(|a| {
            a.iter()
                .map(|p| Player { name: p["name"].as_str().map(clean).unwrap_or_else(|| "?".into()), ping: int(&p["ping"]) })
                .collect()
        })
        .unwrap_or_default();
    list.sort_by_key(|p| p.name.to_lowercase());
    list
}

/// Numbers come as numbers or strings depending on the server.
fn int(value: &Value) -> i64 {
    value.as_i64().or_else(|| value.as_str()?.trim().parse().ok()).unwrap_or(0)
}

/// Strips FiveM colour codes (^1, ^7 …) and keeps names a sane length.
pub fn clean(name: &str) -> String {
    let name = COLOR_CODES.replace_all(name, "");
    let name = name.trim();
    if name.chars().count() > 80 {
        format!("{}…", name.chars().take(80).collect::<String>().trim_end())
    } else {
        name.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_a_list_entry() {
        let root = json!({
            "EndPoint": "abc123",
            "Data": {
                "clients": 87, "sv_maxclients": "128", "hostname": "^1Example ^7RP",
                "iconVersion": 12345, "connectEndPoints": ["https://join.example.nl:30120/"],
                "vars": { "sv_projectName": "", "sv_pureLevel": "1", "locale": "nl-NL" },
                "players": [{ "name": "zed", "ping": 40, "identifiers": ["license:secret"] }, { "name": "Amy", "ping": "25" }]
            }
        });
        let status = parse_list_entry("abc123", &root);
        assert!(status.online);
        assert_eq!(status.name.as_deref(), Some("Example RP"));
        assert_eq!((status.players, status.max_players), (87, 128));
        assert_eq!(status.player_list, vec![Player { name: "Amy".into(), ping: 25 }, Player { name: "zed".into(), ping: 40 }]);
        assert_eq!(status.icon_url.as_deref(), Some("https://frontend.cfx-services.net/api/servers/icon/abc123/12345.png"));
        assert_eq!(status.banner_url, None);
        assert_eq!(status.pure_level, Some(1));
        assert_eq!(status.endpoints, vec!["join.example.nl:30120"], "normalized");
    }

    #[test]
    fn icon_and_banner_come_from_the_listing_on_the_cfx_image_host_only() {
        let root = json!({ "Data": { "iconVersion": 5, "vars": {
            "icon_url": "https://cfx-server-metadata.cfx-services.net/images/icon-1",
            "banner_detail": "https://cfx-server-metadata.cfx-services.net/images/banner-1"
        } } });
        let status = parse_list_entry("abc123", &root);
        assert_eq!(status.icon_url.as_deref(), Some("https://cfx-server-metadata.cfx-services.net/images/icon-1"));
        assert_eq!(status.banner_url.as_deref(), Some("https://cfx-server-metadata.cfx-services.net/images/banner-1"));

        let root = json!({ "Data": { "iconVersion": 5, "vars": {
            "icon_url": "https://tracker.example/i.png",
            "banner_detail": "https://cfx-server-metadata.cfx-services.net.evil.example/b.png"
        } } });
        let status = parse_list_entry("abc123", &root);
        assert_eq!(status.icon_url.as_deref(), Some("https://frontend.cfx-services.net/api/servers/icon/abc123/5.png"));
        assert_eq!(status.banner_url, None);
        assert_eq!(cfx_image("https://cfx-server-metadata.cfx-services.net/"), None);
        assert_eq!(cfx_image("https://cfx-server-metadata.cfx-services.net/a b"), None);
    }

    #[test]
    fn the_listing_says_which_fivem_a_server_runs_on() {
        let entry = |game: &str| parse_list_entry("abc123", &serde_json::json!({ "Data": { "vars": { "gamename": game } } }));
        assert_eq!(entry("gta5").edition, Some(crate::fivem::Edition::Legacy));
        assert_eq!(entry("gta5enhanced").edition, Some(crate::fivem::Edition::Enhanced));
        assert_eq!(entry("rdr3").edition, None);
    }

    #[test]
    fn pure_level_1_still_allows_graphics_mods_but_enhanced_allows_none() {
        use crate::fivem::Edition::{Enhanced, Legacy};
        assert_eq!(ModPolicy::of(None, Legacy), ModPolicy::AllMods);
        assert_eq!(ModPolicy::of(Some(1), Legacy), ModPolicy::GraphicsAndAudio);
        assert!(ModPolicy::of(Some(1), Legacy).graphics_packs_work());
        assert_eq!(ModPolicy::of(Some(2), Legacy), ModPolicy::NoMods);
        assert_eq!(ModPolicy::of(None, Enhanced), ModPolicy::NoMods);
        assert!(!ModPolicy::of(Some(1), Enhanced).graphics_packs_work());
    }

    #[test]
    fn pure_level_zero_is_none() {
        let status = parse_list_entry("abc123", &json!({ "Data": { "vars": { "sv_pureLevel": 0 } } }));
        assert_eq!(status.pure_level, None);
    }
}
