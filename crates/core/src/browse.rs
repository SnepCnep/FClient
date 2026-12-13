//! The public Cfx.re server list (the "Browse servers" page): one download of the whole list, then searching,
//! filtering and paging it locally.
//!
//! The list is the stream FiveM's own browser downloads: length-prefixed protobuf messages, read by hand here.

use crate::fivem::Edition;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use regex::Regex;
use std::sync::LazyLock;
use std::time::Duration;

const STREAM_URL: &str = "https://frontend.cfx-services.net/api/servers/streamRedir/";
const MAX_FRAME: usize = 16 * 1024 * 1024;
const MAX_BODY: usize = 64 * 1024 * 1024;
static COLOR_CODES: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\^\d").unwrap());
const DEFAULT_LIMIT: usize = 50;
const MAX_LIMIT: usize = 200;

/// One server from the list.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ListedServer {
    /// The join code, e.g. `988avyy`.
    pub code: String,
    /// `cfx.re/join/<code>`, the form saved servers use.
    pub address: String,
    pub name: String,
    pub description: String,
    pub players: u32,
    pub max_players: u32,
    /// e.g. `nl-NL`; None when the server sets none (or `root-AQ`).
    pub locale: Option<String>,
    pub tags: Vec<String>,
    pub icon_url: Option<String>,
    /// The listing's wide banner, on Cfx.re's image host.
    pub banner_url: Option<String>,
    /// Legacy or Enhanced, from the listing's `gamename` (RedM servers share the list and are left out).
    pub edition: Edition,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Sort {
    #[default]
    Players,
    Name,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Query {
    pub text: String,
    pub locale: Option<String>,
    pub tag: Option<String>,
    /// Only Legacy or only Enhanced servers.
    pub edition: Option<Edition>,
    pub hide_empty: bool,
    pub hide_full: bool,
    pub sort: Sort,
    pub offset: usize,
    pub limit: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Facet {
    pub value: String,
    pub count: usize,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Page {
    /// Servers matching the query.
    pub total: usize,
    /// Servers in the whole list.
    pub all: usize,
    /// `limit` matches from `offset`.
    pub servers: Vec<ListedServer>,
    pub locales: Vec<Facet>,
    pub tags: Vec<Facet>,
    pub fetched_at: DateTime<Utc>,
}

/// Walks the fields of one protobuf message. Every method returns None on malformed data.
struct Reader<'a> {
    data: &'a [u8],
    pos: usize,
}

enum Value<'a> {
    Varint(u64),
    Bytes(&'a [u8]),
    /// A 32 or 64-bit value, which nothing here uses.
    Fixed,
}

impl<'a> Reader<'a> {
    fn new(data: &'a [u8]) -> Self {
        Reader { data, pos: 0 }
    }

    fn varint(&mut self) -> Option<u64> {
        let mut result = 0u64;
        for shift in (0..64).step_by(7) {
            let b = *self.data.get(self.pos)?;
            self.pos += 1;
            result |= u64::from(b & 0x7f) << shift;
            if b & 0x80 == 0 {
                return Some(result);
            }
        }
        None
    }

    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let end = self.pos.checked_add(n).filter(|e| *e <= self.data.len())?;
        let bytes = &self.data[self.pos..end];
        self.pos = end;
        Some(bytes)
    }

    /// The next field: its number and value. Outer None = malformed, inner None = end of the message.
    fn next(&mut self) -> Option<Option<(u64, Value<'a>)>> {
        if self.pos >= self.data.len() {
            return Some(None);
        }
        let tag = self.varint()?;
        let value = match tag & 7 {
            0 => Value::Varint(self.varint()?),
            1 => {
                self.take(8)?;
                Value::Fixed
            }
            2 => {
                let len = usize::try_from(self.varint()?).ok()?;
                Value::Bytes(self.take(len)?)
            }
            5 => {
                self.take(4)?;
                Value::Fixed
            }
            _ => return None,
        };
        Some(Some((tag >> 3, value)))
    }
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

/// `Server { string EndPoint = 1; ServerData Data = 2; }`
fn read_server(message: &[u8]) -> Option<ListedServer> {
    let (mut code, mut data) = (None, None);
    let mut reader = Reader::new(message);
    while let Some((field, value)) = reader.next()? {
        match (field, value) {
            (1, Value::Bytes(b)) => code = Some(text(b)),
            (2, Value::Bytes(b)) => data = Some(b),
            _ => {}
        }
    }
    let code = crate::address::normalize(&code?)?.join_code?;
    let data = data.filter(|d| !d.is_empty())?;

    // ServerData { sv_maxclients = 1; clients = 2; hostname = 4; iconVersion = 11; map<string,string> vars = 12; … }
    let (mut max, mut players, mut icon) = (0u32, 0u32, None);
    let (mut icon_url, mut banner_url) = (None, None);
    let mut game = String::new();
    let mut hostname = String::new();
    let (mut project, mut description, mut locale, mut tags) = (String::new(), String::new(), String::new(), String::new());
    let mut reader = Reader::new(data);
    while let Some((field, value)) = reader.next()? {
        match (field, value) {
            (1, Value::Varint(v)) => max = u32::try_from(v).unwrap_or(0),
            (2, Value::Varint(v)) => players = u32::try_from(v).unwrap_or(0),
            (4, Value::Bytes(b)) => hostname = text(b),
            (11, Value::Varint(v)) => icon = Some(v),
            (12, Value::Bytes(entry)) => {
                let (key, value) = read_map_entry(entry)?;
                match key.as_str() {
                    "sv_projectName" => project = value,
                    "sv_projectDesc" => description = value,
                    "locale" => locale = value,
                    "tags" => tags = value,
                    "icon_url" => icon_url = crate::cfx::cfx_image(&value),
                    "banner_detail" => banner_url = crate::cfx::cfx_image(&value),
                    "gamename" => game = value,
                    _ => {}
                }
            }
            _ => {}
        }
    }

    let edition = Edition::of_game(&game)?;
    let mut name = crate::cfx::clean(&one_line(if project.trim().is_empty() { &hostname } else { &project }));
    if name.is_empty() {
        name = code.clone();
    }
    let locale = locale.trim();
    Some(ListedServer {
        address: format!("cfx.re/join/{code}"),
        icon_url: icon_url.or_else(|| icon.map(|v| format!("https://frontend.cfx-services.net/api/servers/icon/{code}/{v}.png"))),
        banner_url,
        code,
        name,
        description: clean_long(&description, 300),
        players,
        max_players: max,
        locale: (!locale.is_empty() && !locale.to_ascii_lowercase().starts_with("root")).then(|| locale.to_string()),
        tags: split_tags(&tags),
        edition,
    })
}

fn read_map_entry(entry: &[u8]) -> Option<(String, String)> {
    let (mut key, mut value) = (String::new(), String::new());
    let mut reader = Reader::new(entry);
    while let Some((field, v)) = reader.next()? {
        match (field, v) {
            (1, Value::Bytes(b)) => key = text(b),
            (2, Value::Bytes(b)) => value = text(b),
            _ => {}
        }
    }
    Some((key, value))
}

fn one_line(text: &str) -> String {
    text.replace(['\n', '\r'], " ")
}

/// Like `cfx::clean` (colour codes, trimmed) but with a longer limit.
fn clean_long(text: &str, max: usize) -> String {
    let stripped = one_line(&COLOR_CODES.replace_all(text, ""));
    let stripped = stripped.trim();
    if stripped.chars().count() > max {
        format!("{}…", stripped.chars().take(max).collect::<String>().trim_end())
    } else {
        stripped.to_string()
    }
}

fn split_tags(tags: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for tag in tags.split(',') {
        let tag = tag.trim().to_lowercase();
        let len = tag.chars().count();
        if (1..=30).contains(&len) && !out.contains(&tag) {
            out.push(tag);
            if out.len() == 12 {
                break;
            }
        }
    }
    out
}

/// Reads the stream: each server is a 4-byte little-endian length, then a protobuf `Server` message. Unreadable
/// servers are skipped; a truncated or absurd frame ends the list.
pub fn parse_stream(bytes: &[u8]) -> Vec<ListedServer> {
    let mut list = Vec::with_capacity(40_000);
    let mut rest = bytes;
    while let Some((header, after)) = rest.split_first_chunk::<4>() {
        let len = u32::from_le_bytes(*header) as usize;
        if len > MAX_FRAME || len > after.len() {
            break;
        }
        let (frame, next) = after.split_at(len);
        list.extend(read_server(frame));
        rest = next;
    }
    list
}

/// Downloads and parses the whole list (about 20 MB).
pub async fn fetch(http: &reqwest::Client) -> Result<Vec<ListedServer>, String> {
    let fail = |what: &str| format!("Couldn't load the server list: {what}");
    let mut response = http
        .get(STREAM_URL)
        .timeout(Duration::from_secs(60))
        .send()
        .await
        .map_err(|e| if e.is_timeout() { fail("it took too long to download.") } else { fail("check your internet connection.") })?;
    if !response.status().is_success() {
        return Err(fail(&format!("Cfx.re answered with error {}.", response.status().as_u16())));
    }
    if response.content_length().is_some_and(|n| n > MAX_BODY as u64) {
        return Err(fail("the list is unexpectedly large."));
    }
    let mut body = Vec::with_capacity(response.content_length().unwrap_or(0).min(MAX_BODY as u64) as usize);
    while let Some(chunk) =
        response.chunk().await.map_err(|e| if e.is_timeout() { fail("it took too long to download.") } else { fail("the download was interrupted.") })?
    {
        if body.len() + chunk.len() > MAX_BODY {
            return Err(fail("the list is unexpectedly large."));
        }
        body.extend_from_slice(&chunk);
    }
    let list = parse_stream(&body);
    if list.is_empty() {
        return Err(fail("the list was empty."));
    }
    Ok(list)
}

/// Filters, sorts and pages `list`. Facets (languages, tags) always count the whole list.
pub fn query(list: &[ListedServer], q: &Query, fetched_at: DateTime<Utc>) -> Page {
    let words: Vec<String> = q.text.split_whitespace().map(str::to_lowercase).collect();
    let tag = q.tag.as_deref().map(str::to_lowercase);
    let matches = |s: &ListedServer| {
        if (q.hide_empty && s.players == 0) || (q.hide_full && s.max_players > 0 && s.players >= s.max_players) {
            return false;
        }
        if q.locale.as_ref().is_some_and(|l| s.locale.as_ref() != Some(l))
            || tag.as_ref().is_some_and(|t| !s.tags.contains(t))
            || q.edition.is_some_and(|e| s.edition != e)
        {
            return false;
        }
        if words.is_empty() {
            return true;
        }
        let (name, description) = (s.name.to_lowercase(), s.description.to_lowercase());
        words.iter().all(|w| {
            name.contains(w.as_str()) || description.contains(w.as_str()) || s.code == *w || s.tags.iter().any(|t| t.contains(w.as_str()))
        })
    };
    let mut found: Vec<&ListedServer> = list.iter().filter(|s| matches(s)).collect();
    match q.sort {
        Sort::Players => found.sort_by_cached_key(|s| (std::cmp::Reverse(s.players), s.name.to_lowercase())),
        Sort::Name => found.sort_by_cached_key(|s| (s.name.to_lowercase(), std::cmp::Reverse(s.players))),
    }

    let limit = if q.limit == 0 { DEFAULT_LIMIT } else { q.limit.min(MAX_LIMIT) };
    let servers = found.iter().skip(q.offset).take(limit).map(|s| (*s).clone()).collect();
    Page {
        total: found.len(),
        all: list.len(),
        servers,
        locales: facets(list.iter().filter_map(|s| s.locale.as_deref()), 30),
        tags: facets(list.iter().flat_map(|s| s.tags.iter().map(String::as_str)), 40),
        fetched_at,
    }
}

/// The `take` most common values, most common first (ties alphabetically).
fn facets<'a>(values: impl Iterator<Item = &'a str>, take: usize) -> Vec<Facet> {
    let mut counts: HashMap<&str, usize> = HashMap::new();
    for v in values {
        *counts.entry(v).or_default() += 1;
    }
    let mut all: Vec<Facet> = counts.into_iter().map(|(value, count)| Facet { value: value.to_string(), count }).collect();
    all.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.value.cmp(&b.value)));
    all.truncate(take);
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    fn varint(mut v: u64, out: &mut Vec<u8>) {
        while v >= 0x80 {
            out.push((v as u8 & 0x7f) | 0x80);
            v >>= 7;
        }
        out.push(v as u8);
    }
    fn field_varint(f: u64, v: u64, out: &mut Vec<u8>) {
        varint(f << 3, out);
        varint(v, out);
    }
    fn field_bytes(f: u64, b: &[u8], out: &mut Vec<u8>) {
        varint(f << 3 | 2, out);
        varint(b.len() as u64, out);
        out.extend_from_slice(b);
    }
    fn var(key: &str, value: &str, out: &mut Vec<u8>) {
        let mut entry = Vec::new();
        field_bytes(1, key.as_bytes(), &mut entry);
        field_bytes(2, value.as_bytes(), &mut entry);
        field_bytes(12, &entry, out);
    }

    #[derive(Default)]
    struct Spec<'a> {
        code: &'a str,
        hostname: &'a str,
        players: u64,
        max: u64,
        icon: Option<u64>,
        vars: Vec<(&'a str, &'a str)>,
    }

    fn frame(s: &Spec) -> Vec<u8> {
        let mut data = Vec::new();
        field_varint(1, s.max, &mut data);
        field_varint(2, s.players, &mut data);
        // Fields that must be skipped, one per wire type.
        data.extend([3 << 3 | 1, 1, 2, 3, 4, 5, 6, 7, 8]);
        field_bytes(5, b"ignored", &mut data);
        data.extend([6 << 3 | 5, 1, 2, 3, 4]);
        field_varint(9, 300, &mut data);
        if !s.hostname.is_empty() {
            field_bytes(4, s.hostname.as_bytes(), &mut data);
        }
        if let Some(i) = s.icon {
            field_varint(11, i, &mut data);
        }
        var("sv_enforceGameBuild", "3095", &mut data);
        for (k, v) in &s.vars {
            var(k, v, &mut data);
        }
        field_bytes(20, b"tail", &mut data);
        let mut message = Vec::new();
        field_bytes(1, s.code.as_bytes(), &mut message);
        field_bytes(2, &data, &mut message);
        let mut out = (message.len() as u32).to_le_bytes().to_vec();
        out.extend(message);
        out
    }

    fn one(s: Spec) -> ListedServer {
        let list = parse_stream(&frame(&s));
        assert_eq!(list.len(), 1);
        list.into_iter().next().unwrap()
    }

    #[test]
    fn reads_fields_and_skips_the_rest() {
        let s = one(Spec {
            code: "988AVYY",
            hostname: "host",
            players: 12,
            max: 64,
            icon: Some(77),
            vars: vec![("sv_projectName", "Project"), ("sv_projectDesc", "A server"), ("locale", "nl-NL"), ("tags", "roleplay")],
        });
        assert_eq!(s.code, "988avyy");
        assert_eq!(s.address, "cfx.re/join/988avyy");
        assert_eq!((s.name.as_str(), s.description.as_str()), ("Project", "A server"));
        assert_eq!((s.players, s.max_players), (12, 64));
        assert_eq!(s.locale.as_deref(), Some("nl-NL"));
        assert_eq!(s.icon_url.as_deref(), Some("https://frontend.cfx-services.net/api/servers/icon/988avyy/77.png"));
    }

    #[test]
    fn name_falls_back_to_hostname_then_code() {
        let s = one(Spec { code: "abc123", hostname: "^1Red ^7Host", players: 1, vars: vec![("sv_projectName", "  ")], ..Spec::default() });
        assert_eq!(s.name, "Red Host");
        let s = one(Spec { code: "abc123", players: 1, ..Spec::default() });
        assert_eq!(s.name, "abc123");
        assert_eq!(s.icon_url, None);
    }

    #[test]
    fn icon_and_banner_come_from_the_listing_vars() {
        let s = one(Spec {
            code: "abc123",
            icon: Some(9),
            vars: vec![
                ("icon_url", "https://cfx-server-metadata.cfx-services.net/images/icon-1"),
                ("banner_detail", "https://cfx-server-metadata.cfx-services.net/images/banner-1"),
            ],
            ..Spec::default()
        });
        assert_eq!(s.icon_url.as_deref(), Some("https://cfx-server-metadata.cfx-services.net/images/icon-1"));
        assert_eq!(s.banner_url.as_deref(), Some("https://cfx-server-metadata.cfx-services.net/images/banner-1"));
        let s = one(Spec { code: "abc123", vars: vec![("icon_url", "http://elsewhere.example/i.png"), ("banner_detail", "x")], ..Spec::default() });
        assert_eq!((s.icon_url, s.banner_url), (None, None));
    }

    #[test]
    fn the_game_name_says_legacy_or_enhanced_and_redm_is_left_out() {
        assert_eq!(one(Spec { code: "abc123", vars: vec![("gamename", "gta5")], ..Spec::default() }).edition, Edition::Legacy);
        assert_eq!(one(Spec { code: "abc123", ..Spec::default() }).edition, Edition::Legacy, "no gamename: an old server");
        assert_eq!(one(Spec { code: "abc123", vars: vec![("gamename", "gta5enhanced")], ..Spec::default() }).edition, Edition::Enhanced);
        let redm = frame(&Spec { code: "abc123", vars: vec![("gamename", "rdr3")], ..Spec::default() });
        assert!(parse_stream(&redm).is_empty());
    }

    #[test]
    fn description_is_cleaned_and_capped() {
        let long = format!("^2{}", "x".repeat(400));
        let s = one(Spec { code: "abc123", vars: vec![("sv_projectDesc", &long)], ..Spec::default() });
        assert_eq!(s.description.chars().count(), 301);
        assert!(s.description.starts_with("xxx") && s.description.ends_with('…'));
    }

    #[test]
    fn tags_are_trimmed_lowercased_unique_and_limited() {
        let s = one(Spec { code: "abc123", vars: vec![("tags", " RP, rp ,,Cars,this-tag-is-way-too-long-to-be-kept")], ..Spec::default() });
        assert_eq!(s.tags, vec!["rp", "cars"]);
        let many = (0..20).map(|i| format!("t{i}")).collect::<Vec<_>>().join(",");
        let s = one(Spec { code: "abc123", vars: vec![("tags", &many)], ..Spec::default() });
        assert_eq!(s.tags.len(), 12);
    }

    #[test]
    fn root_locale_is_none() {
        assert_eq!(one(Spec { code: "abc123", vars: vec![("locale", "root-AQ")], ..Spec::default() }).locale, None);
        assert_eq!(one(Spec { code: "abc123", vars: vec![("locale", "")], ..Spec::default() }).locale, None);
    }

    #[test]
    fn skips_bad_codes_and_stops_at_a_truncated_frame() {
        let mut bytes = frame(&Spec { code: "abc123", players: 1, ..Spec::default() });
        bytes.extend(frame(&Spec { code: "no", players: 1, ..Spec::default() }));
        bytes.extend(frame(&Spec { code: "def456", players: 2, ..Spec::default() }));
        let mut cut = frame(&Spec { code: "ghi789", players: 3, ..Spec::default() });
        cut.truncate(cut.len() - 3);
        bytes.extend(cut);
        let codes: Vec<_> = parse_stream(&bytes).into_iter().map(|s| s.code).collect();
        assert_eq!(codes, vec!["abc123", "def456"]);
        assert!(parse_stream(&[1, 2]).is_empty());
        assert!(parse_stream(&u32::MAX.to_le_bytes()).is_empty());
    }

    fn server(code: &str, name: &str, players: u32, max: u32, locale: Option<&str>, tags: &[&str]) -> ListedServer {
        ListedServer {
            code: code.into(),
            address: format!("cfx.re/join/{code}"),
            name: name.into(),
            description: format!("about {name}"),
            players,
            max_players: max,
            locale: locale.map(Into::into),
            tags: tags.iter().map(|t| t.to_string()).collect(),
            icon_url: None,
            banner_url: None,
            edition: Edition::Legacy,
        }
    }

    fn sample() -> Vec<ListedServer> {
        vec![
            server("aaaaaa", "Zeta", 10, 32, Some("nl-NL"), &["rp", "cars"]),
            server("bbbbbb", "alpha", 10, 32, Some("en-US"), &["rp"]),
            server("cccccc", "Beta", 0, 32, Some("nl-NL"), &["racing"]),
            server("dddddd", "Full one", 32, 32, None, &[]),
        ]
    }

    fn names(page: &Page) -> Vec<&str> {
        page.servers.iter().map(|s| s.name.as_str()).collect()
    }

    #[test]
    fn sorts_by_players_or_name() {
        let now = Utc::now();
        let page = query(&sample(), &Query::default(), now);
        assert_eq!(names(&page), ["Full one", "alpha", "Zeta", "Beta"]);
        let page = query(&sample(), &Query { sort: Sort::Name, ..Query::default() }, now);
        assert_eq!(names(&page), ["alpha", "Beta", "Full one", "Zeta"]);
        assert_eq!((page.total, page.all, page.fetched_at), (4, 4, now));
    }

    #[test]
    fn filters() {
        let q = |f: fn(&mut Query)| {
            let mut query_ = Query::default();
            f(&mut query_);
            query(&sample(), &query_, Utc::now())
        };
        assert_eq!(q(|q| q.hide_empty = true).total, 3);
        assert_eq!(q(|q| q.hide_full = true).total, 3);
        assert_eq!(names(&q(|q| q.locale = Some("nl-NL".into()))), ["Zeta", "Beta"]);
        assert_eq!(q(|q| q.locale = Some("nl".into())).total, 0);
        assert_eq!(names(&q(|q| q.tag = Some("rp".into()))), ["alpha", "Zeta"]);
        assert_eq!(q(|q| q.tag = Some("r".into())).total, 0);
        let mut list = sample();
        list[2].edition = Edition::Enhanced;
        let only = |edition| query(&list, &Query { edition: Some(edition), ..Query::default() }, Utc::now());
        assert_eq!(names(&only(Edition::Enhanced)), ["Beta"]);
        assert_eq!(only(Edition::Legacy).total, 3);
        // Words: all must match name, description or tag; the code only exactly.
        assert_eq!(names(&q(|q| q.text = "ABOUT rac".into())), ["Beta"]);
        assert_eq!(names(&q(|q| q.text = "cccccc".into())), ["Beta"]);
        assert_eq!(q(|q| q.text = "cccc".into()).total, 0);
        assert_eq!(q(|q| q.text = "alpha beta".into()).total, 0);
    }

    #[test]
    fn pages() {
        let list: Vec<_> = (0..300).map(|i| server(&format!("c{i:05}"), &format!("s{i:03}"), 1, 0, None, &[])).collect();
        let q = |offset, limit| query(&list, &Query { sort: Sort::Name, offset, limit, ..Query::default() }, Utc::now());
        assert_eq!(q(0, 0).servers.len(), 50);
        assert_eq!(q(0, 1000).servers.len(), 200);
        let page = q(290, 50);
        assert_eq!((page.servers.len(), page.total, page.servers[0].name.as_str()), (10, 300, "s290"));
        assert!(q(300, 10).servers.is_empty());
        assert_eq!(q(500, 10).total, 300);
    }

    #[test]
    fn facets_cover_the_whole_list() {
        let q = Query { text: "zeta".into(), ..Query::default() };
        let page = query(&sample(), &q, Utc::now());
        assert_eq!(page.total, 1);
        assert_eq!(page.locales, vec![Facet { value: "nl-NL".into(), count: 2 }, Facet { value: "en-US".into(), count: 1 }]);
        assert_eq!(page.tags[0], Facet { value: "rp".into(), count: 2 });
        assert_eq!(page.tags[1], Facet { value: "cars".into(), count: 1 });
        assert_eq!(page.tags.len(), 3);

        let many: Vec<_> = (0..60).map(|i| server(&format!("c{i:05}"), "n", 1, 0, Some(&format!("l{i:02}")), &[&format!("t{i:02}")])).collect();
        let page = query(&many, &Query::default(), Utc::now());
        assert_eq!((page.locales.len(), page.tags.len()), (30, 40));
    }

    /// Real download from Cfx.re; run with `cargo test -p fclient-core live_list -- --ignored --nocapture`.
    #[tokio::test]
    #[ignore]
    async fn live_list() {
        let start = std::time::Instant::now();
        let list = fetch(&crate::cfx::client()).await.unwrap();
        println!("{} servers in {:?}", list.len(), start.elapsed());
        let page = query(&list, &Query { limit: 3, ..Query::default() }, Utc::now());
        println!("{:#?}\n{:?}\n{:?}", page.servers, &page.locales[..5], &page.tags[..5]);
    }
}
