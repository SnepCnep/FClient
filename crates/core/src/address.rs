//! Server addresses: `cfx.re/join/<code>`, `host[:port]` or `ip:port`, normalised so the same server always gets
//! the same text.

use regex::Regex;
use std::net::IpAddr;
use std::sync::LazyLock;

static JOIN_URL: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)^(?:https?://)?(?:www\.)?cfx\.re/join/([a-z0-9]+)/?$").unwrap());
/// Join codes are 6 or 7 characters (e.g. `abc123`, `vqqq6gr`).
static JOIN_CODE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^[a-z0-9]{6,7}$").unwrap());
static HOST: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^(?:[a-z0-9-]+\.)+[a-z0-9-]+(?::\d{1,5})?$|^[a-z0-9.-]+:\d{1,5}$").unwrap()
});
static SCHEME: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^https?://").unwrap());

/// FiveM's default port, assumed when an address has none.
pub const DEFAULT_PORT: u16 = 30120;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Normalized {
    /// `cfx.re/join/abc123` or a lower-case `host[:port]`.
    pub address: String,
    /// For cfx.re addresses: the join code.
    pub join_code: Option<String>,
}

/// Accepts `cfx.re/join/abc123`, `https://cfx.re/join/abc123`, `abc123`, `1.2.3.4:30120`, `play.example.com` or
/// `https://play.example.com:30120/`.
pub fn normalize(input: &str) -> Option<Normalized> {
    let input = input.trim();
    let code = if let Some(c) = JOIN_URL.captures(input) {
        Some(c[1].to_ascii_lowercase())
    } else if JOIN_CODE.is_match(input) {
        Some(input.to_ascii_lowercase())
    } else {
        None
    };
    if let Some(code) = code {
        return Some(Normalized { address: format!("cfx.re/join/{code}"), join_code: Some(code) });
    }

    let host = SCHEME.replace(input, "");
    let host = host.trim_end_matches('/');
    HOST.is_match(host).then(|| Normalized { address: host.to_ascii_lowercase(), join_code: None })
}

pub fn join_code_of(address: &str) -> Option<String> {
    normalize(address).and_then(|n| n.join_code)
}

/// Hosts that show up in FiveM's history as picture or page links but are never game servers.
const NOT_SERVERS: &[&str] = &[
    "discord.com", "discordapp.com", "discordapp.net", "discord.gg", "imgur.com", "gyazo.com", "prnt.sc",
    "youtube.com", "youtu.be", "twitch.tv", "tiktok.com", "twitter.com", "x.com", "instagram.com", "facebook.com",
    "github.com", "githubusercontent.com", "google.com", "googleusercontent.com", "gstatic.com", "cloudflare.com",
    "fivem.net", "cfx.re", "cfx-services.net", "tebex.io", "patreon.com", "paypal.com",
];

/// False for addresses that are really picture/page links (e.g. `cdn.discordapp.com`), not servers.
pub fn can_be_server(address: &str) -> bool {
    if join_code_of(address).is_some() {
        return true;
    }
    let host = address.split(':').next().unwrap_or("").to_ascii_lowercase();
    !NOT_SERVERS.iter().any(|d| host == *d || host.ends_with(&format!(".{d}")))
}

/// `host` → `host:30120`; anything with a port stays as it is.
pub fn with_port(host: &str) -> String {
    if host.contains(':') { host.to_string() } else { format!("{host}:{DEFAULT_PORT}") }
}

/// `https://Join.Example.nl:30120/` → `join.example.nl:30120` (None for anything that isn't a host).
pub fn normalize_endpoint(endpoint: &str) -> Option<String> {
    normalize(endpoint).filter(|n| n.join_code.is_none()).map(|n| with_port(&n.address))
}

/// True when `address` is one of the connect `endpoints` the Cfx.re list gives for a server.
pub fn is_endpoint_of<'a>(address: &str, endpoints: impl IntoIterator<Item = &'a str>) -> bool {
    let Some(a) = normalize_endpoint(address) else { return false };
    endpoints.into_iter().any(|e| normalize_endpoint(e).as_deref() == Some(a.as_str()))
}

/// The same server: the same address, or `address` is one of the saved server's connect endpoints
/// (comma-separated), e.g. `cfx.re/join/abc123` and `join.example.nl:30120`.
pub fn matches(saved: &str, endpoints: Option<&str>, address: &str) -> bool {
    let Some(n) = normalize(address) else { return false };
    n.address == saved || endpoints.is_some_and(|e| !e.is_empty() && is_endpoint_of(&n.address, e.split(',')))
}

/// The text is an IP address (v4, or v6 in brackets), not a host name.
pub fn is_ip(host: &str) -> bool {
    host.trim_matches(|c| c == '[' || c == ']').parse::<IpAddr>().is_ok()
}

fn is_private_ip(host: &str) -> bool {
    match host.trim_matches(|c| c == '[' || c == ']').parse::<IpAddr>() {
        Ok(IpAddr::V4(ip)) => ip.is_loopback() || ip.is_private() || ip.is_link_local(),
        Ok(IpAddr::V6(ip)) => ip.is_loopback() || (ip.segments()[0] & 0xfe00) == 0xfc00 || (ip.segments()[0] & 0xffc0) == 0xfe80,
        Err(_) => false,
    }
}

/// The name a server gets when it doesn't tell one. Never the IP itself (names are shown to friends):
/// "Local server" on your own network, else "FiveM server".
pub fn default_name(address: &str) -> String {
    if let Some(code) = join_code_of(address) {
        return format!("cfx.re/join/{code}");
    }
    let host = if address.starts_with('[') {
        address.split_inclusive(']').next().unwrap_or(address)
    } else {
        address.split(':').next().unwrap_or(address)
    };
    if !is_ip(host) {
        host.to_string()
    } else if is_private_ip(host) {
        "Local server".into()
    } else {
        "FiveM server".into()
    }
}

/// The `<scheme>://connect/…` join link for a normalised address (`fivem` for Legacy, `cfx` for Enhanced), or None when
/// it holds anything unexpected. The link is handed to Windows, so only the characters an address can have get through.
pub fn connect_url(address: &str, scheme: &str) -> Option<String> {
    if !matches!(scheme, "fivem" | "cfx") {
        return None;
    }
    let n = normalize(address)?;
    let safe = n.address.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | ':' | '/' | '-'));
    safe.then(|| format!("{scheme}://connect/{}", n.address))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_every_form() {
        let code = |s: &str| normalize(s).map(|n| (n.address, n.join_code));
        assert_eq!(code("https://cfx.re/join/AbC123/"), Some(("cfx.re/join/abc123".into(), Some("abc123".into()))));
        assert_eq!(code("vqqq6gr"), Some(("cfx.re/join/vqqq6gr".into(), Some("vqqq6gr".into()))));
        assert_eq!(code("https://Play.Example.com:30120/"), Some(("play.example.com:30120".into(), None)));
        assert_eq!(code("85.1.2.3:30120"), Some(("85.1.2.3:30120".into(), None)));
        assert_eq!(code("not a server"), None);
        assert_eq!(code(""), None);
    }

    #[test]
    fn picture_links_are_not_servers() {
        assert!(!can_be_server("cdn.discordapp.com"));
        assert!(!can_be_server("i.imgur.com:443"));
        assert!(can_be_server("cfx.re/join/abc123"));
        assert!(can_be_server("play.example.nl:30120"));
    }

    #[test]
    fn endpoints_match_across_forms() {
        assert!(matches("cfx.re/join/abc123", Some("https://join.example.nl:30120/,10.0.0.1:30120"), "join.example.nl"));
        assert!(matches("cfx.re/join/abc123", None, "https://cfx.re/join/abc123"));
        assert!(!matches("cfx.re/join/abc123", Some("join.example.nl:30121"), "join.example.nl"));
    }

    #[test]
    fn default_names_never_show_an_ip() {
        assert_eq!(default_name("cfx.re/join/abc123"), "cfx.re/join/abc123");
        assert_eq!(default_name("play.example.nl:30120"), "play.example.nl");
        assert_eq!(default_name("192.168.1.20:30120"), "Local server");
        assert_eq!(default_name("85.1.2.3:30120"), "FiveM server");
    }

    #[test]
    fn connect_urls_are_safe() {
        assert_eq!(connect_url("abc123", "fivem").as_deref(), Some("fivem://connect/cfx.re/join/abc123"));
        assert_eq!(connect_url("1.2.3.4:30120", "fivem").as_deref(), Some("fivem://connect/1.2.3.4:30120"));
        assert_eq!(connect_url("abc123", "cfx").as_deref(), Some("cfx://connect/cfx.re/join/abc123"), "Enhanced");
        assert_eq!(connect_url("x\" & calc", "fivem"), None);
        assert_eq!(connect_url("abc123", "calc"), None, "only FiveM's own schemes");
    }
}
