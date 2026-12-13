//! The servers you joined from FiveM's own menu: its "HistoryServers" IndexedDB store, which is a LevelDB folder.
//! The files are only read, with full sharing, so FiveM keeps using them.
//!
//! Current FiveM stores each server as a V8-serialised object: `address` (a bare join code such as `988avyy`, a host
//! or `ip:port`), `hostname` (the server's name) and `time` (when you joined). Those records are read first; older
//! versions stored plain join links, which a text scan finds.
//!
//! New writes are appended to `*.log`. Older entries get compacted into (usually compressed) `*.ldb` files and may no
//! longer be readable; that's fine for spotting new joins.

use crate::address;
use regex::Regex;
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::sync::LazyLock;
use std::time::SystemTime;

/// Join links, bare web hosts and `ip:port`. The "nothing path-like after the host" rule is checked in code
/// (picture links such as `https://cdn.discordapp.com/attachments/…` are in the history too).
static ADDRESS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)(?:https?://)?cfx\.re/join/[a-z0-9]{6,7}|https?://[a-z0-9.-]+\.[a-z]{2,}(?::\d{1,5})?/?|(?-u:\b)\d{1,3}(?:\.\d{1,3}){3}:\d{1,5}(?-u:\b)",
    )
    .unwrap()
});

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Snapshot {
    pub last_write: Option<SystemTime>,
    /// Normalised server addresses, oldest first (may repeat).
    pub addresses: Vec<String>,
    /// The server's name as FiveM showed it (colour codes removed), when the history has it.
    pub names: BTreeMap<String, String>,
    /// When you last joined each server, when the history records it (current FiveM does).
    pub joined: BTreeMap<String, SystemTime>,
}

impl Snapshot {
    pub fn newest(&self) -> Option<&str> {
        self.addresses.last().map(String::as_str)
    }

    pub fn name_of(&self, address: &str) -> Option<&str> {
        self.names.get(address).map(String::as_str)
    }

    pub fn joined_at(&self, address: &str) -> Option<SystemTime> {
        self.joined.get(address).copied()
    }
}

/// When the history files last changed (a cheap check before reading them).
pub fn last_write(folder: &Path) -> Option<SystemTime> {
    fs::read_dir(folder).ok()?.flatten().filter_map(|e| e.metadata().ok()?.modified().ok()).max()
}

pub fn read(folder: &Path) -> Snapshot {
    let Ok(entries) = fs::read_dir(folder) else { return Snapshot::default() };
    let mut files: Vec<_> = entries.flatten().map(|e| e.path()).collect();
    // Compacted tables first (older), then the logs (newest); each in name order.
    files.retain(|p| matches!(p.extension().and_then(|e| e.to_str()), Some("ldb" | "log")));
    files.sort_by_key(|p| (p.extension().and_then(|e| e.to_str()) == Some("log"), p.file_name().map(|n| n.to_owned())));

    // (when you joined, order found, address, name)
    let mut found: Vec<(Option<f64>, usize, String, Option<String>)> = Vec::new();
    for file in files {
        // std opens files with read/write/delete sharing on Windows, so FiveM is never blocked.
        let Ok(bytes) = fs::read(&file) else { continue };
        let records = records(&bytes);
        let index = time_index(&bytes);
        let mut raws: Vec<(Option<f64>, String, Option<String>)> = if !records.is_empty() {
            records.into_iter().map(|r| (r.time, r.address, r.name)).collect()
        } else if index.is_empty() {
            extract_in_order(&bytes).into_iter().map(|a| (None, a, None)).collect()
        } else {
            Vec::new()
        };
        raws.extend(index.into_iter().map(|(time, address)| (Some(time), address, None)));
        for (time, raw, name) in raws {
            if let Some(n) = address::normalize(&raw) {
                if address::can_be_server(&n.address) {
                    found.push((time, found.len(), n.address, name.map(|s| crate::cfx::clean(&s)).filter(|s| !s.is_empty())));
                }
            }
        }
    }
    // Records carry the time of the join: order by it (FiveM rewrites a record when you join it again). Without
    // times, file order is join order.
    if found.iter().all(|(time, ..)| time.is_some()) {
        found.sort_by(|a, b| a.0.unwrap_or(0.0).total_cmp(&b.0.unwrap_or(0.0)).then(a.1.cmp(&b.1)));
    }
    let mut names = BTreeMap::new();
    let mut joined = BTreeMap::new();
    let mut addresses = Vec::with_capacity(found.len());
    for (time, _, address, name) in found {
        let at = time.filter(|ms| ms.is_finite() && *ms > 0.0).map(|ms| std::time::UNIX_EPOCH + std::time::Duration::from_millis(ms as u64));
        if let Some(at) = at {
            let latest = joined.entry(address.clone()).or_insert(at);
            *latest = (*latest).max(at);
        }
        // "FXServer" is what a server is called when its owner never named it: no better than its address.
        if let Some(name) = name.filter(|n| !n.trim().is_empty() && !n.trim().eq_ignore_ascii_case("FXServer")) {
            names.insert(address.clone(), name);
        }
        addresses.push(address);
    }
    Snapshot { last_write: last_write(folder), addresses, names, joined }
}

/// One server object from FiveM's menu storage.
#[derive(Debug, Clone, PartialEq)]
struct Record {
    address: String,
    name: Option<String>,
    /// Milliseconds since 1970.
    time: Option<f64>,
}

/// The server objects in `bytes`, in file order: every `address` key with a string value, plus the `hostname` and
/// `time` that follow it in the same object.
/// FiveM's history store also keeps an index on join time. Each entry is the time as an IndexedDB date key (`0x02`,
/// then a little-endian f64 of milliseconds) followed by the server as a string key (`0x01`, its length, UTF-16BE).
/// Current FiveM compresses the records themselves, so this index is what still says which server you joined, and when.
fn time_index(bytes: &[u8]) -> Vec<(f64, String)> {
    let mut out = Vec::new();
    let mut i = 0;
    while i + 9 < bytes.len() {
        if bytes[i] == 0x02 {
            let ms = f64::from_le_bytes(bytes[i + 1..i + 9].try_into().unwrap_or_default());
            // 2014 to 2099: anything else is other data that happens to start with 0x02.
            if (1.4e12..4.1e12).contains(&ms) {
                if let Some((key, end)) = [0, 1].iter().find_map(|skip| string_key(bytes, i + 9 + skip)) {
                    out.push((ms, key));
                    i = end;
                    continue;
                }
            }
        }
        i += 1;
    }
    out
}

/// An IndexedDB string key at `at` (`0x01`, a length under 128, UTF-16BE), and where it ends.
fn string_key(bytes: &[u8], at: usize) -> Option<(String, usize)> {
    if *bytes.get(at)? != 0x01 {
        return None;
    }
    let len = usize::from(*bytes.get(at + 1)?);
    if !(3..=100).contains(&len) {
        return None;
    }
    let end = at + 2 + len * 2;
    let units: Vec<u16> = bytes.get(at + 2..end)?.chunks_exact(2).map(|c| u16::from_be_bytes([c[0], c[1]])).collect();
    let key = String::from_utf16(&units).ok()?;
    key.chars().all(|c| c.is_ascii_graphic()).then_some((key, end))
}

fn records(bytes: &[u8]) -> Vec<Record> {
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(key) = find_key(bytes, from, b"address") {
        let value_at = key + 2 + b"address".len();
        from = value_at;
        let Some((address, after)) = v8_string(bytes, value_at) else { continue };
        // This object's other fields come right after; stop at the next record.
        let end = find_key(bytes, after, b"address").unwrap_or(bytes.len()).min(after + 1024);
        let field = |name: &[u8]| find_key(&bytes[..end], after, name).map(|k| k + 2 + name.len());
        let name = field(b"hostname").and_then(|at| v8_string(bytes, at)).map(|(s, _)| s);
        let time = field(b"time").and_then(|at| v8_number(bytes, at));
        out.push(Record { address, name, time });
    }
    out
}

/// A V8 one-byte string holding `key` (tag `"`, its length, the text), at or after `from`.
fn find_key(bytes: &[u8], from: usize, key: &[u8]) -> Option<usize> {
    let mut pattern = vec![b'"', key.len() as u8];
    pattern.extend_from_slice(key);
    bytes.get(from..)?.windows(pattern.len()).position(|w| w == pattern.as_slice()).map(|i| from + i)
}

/// V8 writes lengths as base-128 varints.
fn varint(bytes: &[u8], mut at: usize) -> Option<(usize, usize)> {
    let mut value = 0usize;
    for shift in (0..35).step_by(7) {
        let byte = *bytes.get(at)?;
        at += 1;
        value |= usize::from(byte & 0x7f) << shift;
        if byte & 0x80 == 0 {
            return Some((value, at));
        }
    }
    None
}

/// A V8 string value at `at` (skipping alignment padding): one-byte (Latin-1), two-byte (UTF-16) or UTF-8.
/// Returns the text and where the next value starts.
fn v8_string(bytes: &[u8], mut at: usize) -> Option<(String, usize)> {
    while bytes.get(at) == Some(&0) {
        at += 1; // padding
    }
    let tag = *bytes.get(at)?;
    let (length, start) = varint(bytes, at + 1)?;
    let raw = bytes.get(start..start.checked_add(length)?)?;
    let text = match tag {
        b'"' => raw.iter().map(|&b| b as char).collect(),
        b'c' => String::from_utf16_lossy(&raw.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>()),
        b'S' => String::from_utf8_lossy(raw).into_owned(),
        _ => return None,
    };
    Some((text, start + length))
}

/// A V8 number or date (both a little-endian f64 after the tag).
fn v8_number(bytes: &[u8], at: usize) -> Option<f64> {
    match bytes.get(at)? {
        b'N' | b'D' => Some(f64::from_le_bytes(bytes.get(at + 1..at + 9)?.try_into().ok()?)),
        _ => None,
    }
}

/// Addresses in file order. Strings are stored as Latin-1 or UTF-16, so the bytes are scanned both ways.
pub fn extract_in_order(bytes: &[u8]) -> Vec<String> {
    let mut hits: Vec<(usize, String)> = Vec::new();
    // Addresses are ASCII: everything else becomes \x01, so text index i maps straight back to a byte offset.
    let mut scan = |text: &str, offset: usize, width: usize| {
        for m in ADDRESS.find_iter(text) {
            let value = m.as_str();
            if value.to_ascii_lowercase().starts_with("http") && !value.contains("cfx.re/join/") {
                let next = text[m.end()..].chars().next();
                if next.is_some_and(|c| c.is_ascii_alphanumeric() || "_%.-/?=&#".contains(c)) {
                    continue; // A link to a page or picture, not a server.
                }
            }
            let position = offset + m.start() * width;
            let value = if is_seven_char_code(value) && !length_prefix_is(bytes, position, value.len() * width) {
                value[..value.len() - 1].to_string()
            } else {
                value.to_string()
            };
            hits.push((position, value));
        }
    };

    let latin1: String = bytes.iter().map(|&b| if b.is_ascii() && b != 0 { b as char } else { '\x01' }).collect();
    scan(&latin1, 0, 1);
    for offset in 0..2 {
        let utf16: String = bytes[offset.min(bytes.len())..]
            .chunks_exact(2)
            .map(|c| match u16::from_le_bytes([c[0], c[1]]) {
                u @ 1..=0x7f => u as u8 as char,
                _ => '\x01',
            })
            .collect();
        scan(&utf16, offset, 2);
    }

    hits.sort_by_key(|(position, _)| *position);
    hits.into_iter().map(|(_, v)| v).collect()
}

fn is_seven_char_code(value: &str) -> bool {
    value.to_ascii_lowercase().contains("/join/") && value.rsplit('/').next().is_some_and(|code| code.len() == 7)
}

/// FiveM's menu stores values with V8's serializer: a string is its byte length followed by its characters. So the
/// byte before a stored string tells a 7-character join code from a 6-character one followed by another letter.
fn length_prefix_is(bytes: &[u8], position: usize, length: usize) -> bool {
    position > 0 && usize::from(bytes[position - 1]) == length
}

/// Spots joins by watching the history for new entries.
#[derive(Debug, Default)]
pub struct HistoryWatcher {
    last_write: Option<SystemTime>,
    count: Option<usize>,
}

impl HistoryWatcher {
    /// The history as it is now is the baseline: only joins after this count.
    pub fn new(baseline: &Snapshot) -> Self {
        Self { last_write: baseline.last_write, count: Some(baseline.addresses.len()) }
    }

    /// Starts watching, also when FClient starts while you're already on a server: the newest join, when it happened
    /// in this run of FiveM. Records carry their join time, which decides; FiveM also rewrites its files for other
    /// reasons, so the files' own time only counts for old histories without join times.
    pub fn start(baseline: &Snapshot, fivem_started: Option<SystemTime>) -> (Self, Option<String>) {
        let Some(started) = fivem_started else { return (Self::new(baseline), None) };
        let current = baseline.newest().filter(|newest| match baseline.joined_at(newest) {
            // A minute of slack: FiveM can write the record a moment before its game process shows up.
            Some(joined) => joined + std::time::Duration::from_secs(60) >= started,
            None => baseline.joined.is_empty() && baseline.last_write.is_some_and(|written| written >= started),
        });
        (Self::new(baseline), current.map(str::to_string))
    }

    /// Whether the files changed since the last look (read them only then).
    pub fn changed(&self, last_write: Option<SystemTime>) -> bool {
        last_write != self.last_write
    }

    /// The server just joined, if `snapshot` holds a new join. `current` is the address being played on now.
    pub fn check(&mut self, snapshot: &Snapshot, current: Option<&str>) -> Option<String> {
        let count = snapshot.addresses.len();
        let grew = self.count.is_some_and(|before| count > before);
        // FiveM compacted its files (fewer entries): a join can hide in that, so compare with where we are.
        let compacted = self.count.is_some_and(|before| count < before)
            && snapshot.newest().is_some_and(|newest| current.is_some_and(|c| c != newest));
        self.last_write = snapshot.last_write;
        self.count = Some(count);
        if grew || compacted { snapshot.newest().map(str::to_string) } else { None }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A V8-style string: its length byte, then the text.
    fn v8(text: &str) -> Vec<u8> {
        let mut out = vec![text.len() as u8];
        out.extend_from_slice(text.as_bytes());
        out
    }

    #[test]
    fn finds_addresses_in_latin1_and_utf16_in_file_order() {
        let mut bytes = vec![0u8, 7, 9];
        bytes.extend(v8("https://cfx.re/join/abc123"));
        bytes.extend([0, 0]);
        for unit in "85.1.2.3:30120".encode_utf16() {
            bytes.extend(unit.to_le_bytes());
        }
        bytes.extend([0, 0, 3]);
        bytes.extend(v8("https://play.example.nl:30120/"));
        let found: Vec<_> = extract_in_order(&bytes).into_iter().map(|a| address::normalize(&a).unwrap().address).collect();
        assert_eq!(found, ["cfx.re/join/abc123", "85.1.2.3:30120", "play.example.nl:30120"]);
    }

    #[test]
    fn picture_links_are_skipped() {
        let bytes = v8("https://cdn.discordapp.com/attachments/1/2/banner.png");
        assert!(extract_in_order(&bytes).is_empty());
    }

    #[test]
    fn a_seventh_letter_only_counts_when_the_length_byte_says_so() {
        // "abc123" followed directly by another value starting with "x".
        let mut bytes = vec![b"cfx.re/join/abc123".len() as u8];
        bytes.extend_from_slice(b"cfx.re/join/abc123xyz");
        assert_eq!(extract_in_order(&bytes), ["cfx.re/join/abc123"]);
        assert_eq!(extract_in_order(&v8("cfx.re/join/vqqq6gr")), ["cfx.re/join/vqqq6gr"]);
    }

    #[test]
    fn watcher_reports_only_new_joins() {
        let snap = |list: &[&str]| Snapshot { addresses: list.iter().map(|s| s.to_string()).collect(), ..Default::default() };
        let mut watcher = HistoryWatcher::new(&snap(&["cfx.re/join/aaaaaa"]));
        assert_eq!(watcher.check(&snap(&["cfx.re/join/aaaaaa"]), None), None);
        assert_eq!(watcher.check(&snap(&["cfx.re/join/aaaaaa", "cfx.re/join/bbbbbb"]), None).as_deref(), Some("cfx.re/join/bbbbbb"));
        // Compacted to fewer entries, newest is where we already are: no new join.
        assert_eq!(watcher.check(&snap(&["cfx.re/join/bbbbbb"]), Some("cfx.re/join/bbbbbb")), None);
    }

    #[test]
    fn a_join_from_before_fclient_started_is_the_current_server() {
        let started = SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_000);
        let at = |secs: u64| Some(SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(secs));
        let snap = |written: Option<SystemTime>| Snapshot {
            last_write: written,
            addresses: vec!["cfx.re/join/old111".into(), "cfx.re/join/now222".into()],
            ..Default::default()
        };

        // Joined after FiveM started, FClient opened later: that join is where you are.
        let (_, current) = HistoryWatcher::start(&snap(at(1_500)), Some(started));
        assert_eq!(current.as_deref(), Some("cfx.re/join/now222"));
        // The history is from an earlier run: you haven't joined anything yet.
        let (mut watcher, current) = HistoryWatcher::start(&snap(at(500)), Some(started));
        assert_eq!(current, None);
        // ... and the next join is still reported as usual.
        let mut later = snap(at(1_600));
        later.addresses.push("cfx.re/join/next33".into());
        assert_eq!(watcher.check(&later, None).as_deref(), Some("cfx.re/join/next33"));
        // Without a start time, nothing is guessed.
        assert_eq!(HistoryWatcher::start(&snap(at(1_500)), None).1, None);
    }

    /// One server object as current FiveM writes it: bare join code, name, join time (ms).
    fn record(address: &str, name: &str, time_ms: f64) -> Vec<u8> {
        let mut out = vec![b'o'];
        for (key, value) in [("address", address), ("hostname", name), ("title", "")] {
            out.push(b'"');
            out.extend(v8(key));
            out.push(b'"');
            out.extend(v8(value));
        }
        out.push(b'"');
        out.extend(v8("time"));
        out.push(b'D');
        out.extend(time_ms.to_le_bytes());
        out.push(b'{');
        out
    }

    #[test]
    fn reads_v8_server_records_with_names_in_join_order() {
        let dir = tempfile::tempdir().unwrap();
        // Rejoining rewrites the record, so file order isn't join order: the time is.
        let mut log = record("988avyy", "^1Springbank ^7Development", 1_765_000_002_000.0);
        log.extend([0, 0, 0]);
        log.extend(record("play.example.nl:30120", "Example RP", 1_765_000_001_000.0));
        fs::write(dir.path().join("000009.log"), log).unwrap();
        let snapshot = read(dir.path());
        assert_eq!(snapshot.addresses, ["play.example.nl:30120", "cfx.re/join/988avyy"]);
        assert_eq!(snapshot.newest(), Some("cfx.re/join/988avyy"));
        assert_eq!(snapshot.name_of("cfx.re/join/988avyy"), Some("Springbank Development"));
        assert_eq!(snapshot.name_of("play.example.nl:30120"), Some("Example RP"));
    }

    /// A join-time index entry as current FiveM writes it: date key, one byte, then the server's string key.
    fn index_entry(code: &str, time_ms: f64) -> Vec<u8> {
        let mut out = vec![0x12, 0x1e, 0x02];
        out.extend(time_ms.to_le_bytes());
        out.extend([0x00, 0x01, code.len() as u8]);
        for unit in code.encode_utf16() {
            out.extend(unit.to_be_bytes());
        }
        out.extend([0x01, 0x12]);
        out
    }

    #[test]
    fn the_join_time_index_names_servers_whose_records_are_compressed() {
        let dir = tempfile::tempdir().unwrap();
        // An old plain record, then tonight's join that only shows up in the index.
        let mut log = record("988avyy", "Springbank Development", 1_796_000_000_000.0);
        log.extend(b"HistoryServers\x0a\x16");
        log.extend(index_entry("yqr93k", 1_797_120_703_000.0));
        log.extend(index_entry("988avyy", 1_796_000_000_000.0));
        fs::write(dir.path().join("000003.log"), log).unwrap();
        let snapshot = read(dir.path());
        assert_eq!(snapshot.newest(), Some("cfx.re/join/yqr93k"));
        assert_eq!(snapshot.name_of("cfx.re/join/988avyy"), Some("Springbank Development"));
        assert_eq!(snapshot.name_of("cfx.re/join/yqr93k"), None);
        let joined = snapshot.joined_at("cfx.re/join/yqr93k").unwrap();
        assert_eq!(joined.duration_since(std::time::UNIX_EPOCH).unwrap().as_secs(), 1_797_120_703);

        // FClient started while you're on it: tonight's join is the current server, not the older named one.
        let started = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_797_120_629);
        assert_eq!(HistoryWatcher::start(&snapshot, Some(started)).1.as_deref(), Some("cfx.re/join/yqr93k"));
        // A game started after the last join: nothing is guessed.
        let later = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_797_130_000);
        assert_eq!(HistoryWatcher::start(&snapshot, Some(later)).1, None);
    }

    #[test]
    fn an_unnamed_fxserver_gets_no_name() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("000003.log"), record("adgdr9", "FXServer", 1_765_000_000_000.0)).unwrap();
        let snapshot = read(dir.path());
        assert_eq!(snapshot.addresses, ["cfx.re/join/adgdr9"]);
        assert_eq!(snapshot.name_of("cfx.re/join/adgdr9"), None);
    }

    #[test]
    fn reads_a_leveldb_folder() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("000005.ldb"), v8("cfx.re/join/old111")).unwrap();
        fs::write(dir.path().join("000007.log"), v8("cfx.re/join/new222")).unwrap();
        fs::write(dir.path().join("LOCK"), b"").unwrap();
        let snapshot = read(dir.path());
        assert_eq!(snapshot.addresses, ["cfx.re/join/old111", "cfx.re/join/new222"]);
        assert!(snapshot.last_write.is_some());
    }
}
