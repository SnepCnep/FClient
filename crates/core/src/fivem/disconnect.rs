//! Notices when you drop out of a server: a crash (the game process ended and FiveM wrote a new crash dump), a kick,
//! a ban or a lost connection (lines in FiveM's newest log). Only files and the process list are read, never memory.

use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::time::{Duration, Instant, SystemTime};

use regex::Regex;
use serde::{Deserialize, Serialize};

const MAX_LOG_BYTES_PER_TICK: u64 = 1024 * 1024;
const MAX_ATTEMPTS: usize = 3;
const ATTEMPT_WINDOW: Duration = Duration::from_secs(10 * 60);
const LOG_SESSION_SLACK: Duration = Duration::from_secs(30);
const DUMP_SLACK: Duration = Duration::from_secs(5);
/// Log file names (prefix, suffix) of FiveM Legacy and FiveM for GTAV Enhanced; other files there are ignored.
const LOG_PATTERNS: [(&str, &str); 2] = [("CitizenFX_log_", ".log"), ("fivem-for-gtav-enhanced.log-", ".log")];
const MAX_DETAIL_CHARS: usize = 140;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DisconnectKind {
    Crash,
    Kick,
    ConnectionLost,
    Ban,
}

/// Settings -> FiveM -> Auto reconnect.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ReconnectMode {
    #[default]
    Off,
    /// A crash.
    Crash,
    /// A crash or a lost connection.
    Both,
}

impl ReconnectMode {
    /// Never after a kick or ban: the server removed you on purpose.
    pub fn covers(self, kind: DisconnectKind) -> bool {
        match kind {
            DisconnectKind::Crash => matches!(self, Self::Crash | Self::Both),
            DisconnectKind::ConnectionLost => self == Self::Both,
            DisconnectKind::Kick | DisconnectKind::Ban => false,
        }
    }
}

static CONNECTION_LOST: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)disconnected from the udp server|connection (timed out|lost|interrupted)|timed out after \d+ seconds|lost connection to the server|server (is )?(restarting|shutting down|has shut down|closed)")
        .expect("valid regex")
});
static KICKED: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\b(you (were|have been) )?kicked( from the server)?\b").expect("valid regex"));
static BANNED: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\byou (are|were|have been) banned\b|\bbanned from (this|the) server\b").expect("valid regex")
});
static COLOR_CODES: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\^\d").expect("valid regex"));

/// What new log text means (ban beats kick beats lost connection), with the server's reason for kicks and bans.
pub fn classify(text: &str) -> Option<(DisconnectKind, Option<String>)> {
    let candidates: [(&Regex, DisconnectKind); 3] = [
        (&BANNED, DisconnectKind::Ban),
        (&KICKED, DisconnectKind::Kick),
        (&CONNECTION_LOST, DisconnectKind::ConnectionLost),
    ];
    for (regex, kind) in candidates {
        let Some(m) = regex.find(text) else { continue };
        // Kicks and bans carry the reason after the match; a lost connection only has one after an explicit "Reason:".
        let detail = if kind == DisconnectKind::ConnectionLost {
            labelled_reason(text, m.start())
        } else {
            reason_after(text, m.end())
        };
        return Some((kind, detail));
    }
    None
}

/// The rest of the log line after the match ("...kicked: AFK too long" -> "AFK too long"), cleaned up.
fn reason_after(text: &str, index: usize) -> Option<String> {
    let rest = &text[index..];
    let line = rest.split(['\r', '\n']).next().unwrap_or("");
    let line = line.trim_start_matches([' ', ':', '-', '.', ')']).trim();
    let cleaned = COLOR_CODES.replace_all(line, "");
    let mut rest = cleaned.trim();
    if rest.get(..6).is_some_and(|p| p.eq_ignore_ascii_case("reason")) {
        rest = rest[6..].trim_start_matches([' ', ':']).trim();
    }
    if rest.is_empty() {
        return None;
    }
    if rest.chars().count() > MAX_DETAIL_CHARS {
        let cut: String = rest.chars().take(MAX_DETAIL_CHARS - 1).collect();
        return Some(format!("{cut}…"));
    }
    Some(rest.to_string())
}

/// "Disconnected from the UDP server. Reason: [txAdmin] Server restarting.." -> "[txAdmin] Server restarting".
fn labelled_reason(text: &str, from: usize) -> Option<String> {
    let line = text[from..].split(['\r', '\n']).next().unwrap_or("");
    let at = line.to_ascii_lowercase().find("reason:")?;
    let reason = COLOR_CODES.replace_all(&line[at + "reason:".len()..], "");
    let reason = reason.trim().trim_end_matches('.').trim();
    (!reason.is_empty()).then(|| reason.chars().take(MAX_DETAIL_CHARS).collect())
}

fn created_or_modified(meta: &fs::Metadata) -> Option<SystemTime> {
    meta.created().or_else(|_| meta.modified()).ok()
}

/// Follows FiveM's newest log during one game session.
#[derive(Debug)]
pub struct LogTail {
    folder: PathBuf,
    file: Option<PathBuf>,
    position: u64,
    game_started: SystemTime,
}

impl LogTail {
    pub fn new(logs_folder: impl Into<PathBuf>, game_started: SystemTime) -> Self {
        Self { folder: logs_folder.into(), file: None, position: 0, game_started }
    }

    /// New text since the last call (None when nothing new, no log, or an IO error).
    pub fn read_new(&mut self) -> Option<String> {
        self.try_read().ok().flatten()
    }

    fn newest_log(&self) -> std::io::Result<Option<(PathBuf, fs::Metadata)>> {
        let mut best: Option<(PathBuf, fs::Metadata, SystemTime)> = None;
        for entry in fs::read_dir(&self.folder)? {
            let Ok(entry) = entry else { continue };
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if !LOG_PATTERNS.iter().any(|(pre, suf)| name.starts_with(pre) && name.ends_with(suf)) {
                continue;
            }
            let Ok(meta) = entry.metadata() else { continue };
            let modified = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
            if best.as_ref().is_none_or(|(_, _, t)| modified > *t) {
                best = Some((entry.path(), meta, modified));
            }
        }
        Ok(best.map(|(p, m, _)| (p, m)))
    }

    fn try_read(&mut self) -> std::io::Result<Option<String>> {
        let Some((path, meta)) = self.newest_log()? else { return Ok(None) };
        let len = meta.len();
        if self.file.as_deref() != Some(path.as_path()) {
            // A log from this game session is read from the start; an older one only from now on.
            let cutoff = self.game_started.checked_sub(LOG_SESSION_SLACK).unwrap_or(SystemTime::UNIX_EPOCH);
            let fresh = created_or_modified(&meta).is_some_and(|t| t >= cutoff);
            self.position = if fresh { 0 } else { len };
            self.file = Some(path.clone());
        }
        if len <= self.position {
            self.position = self.position.min(len);
            return Ok(None);
        }
        let start = self.position.max(len - MAX_LOG_BYTES_PER_TICK.min(len));
        // std opens with FILE_SHARE_READ | WRITE | DELETE on Windows, so FiveM keeps writing.
        let mut file = File::open(&path)?;
        file.seek(SeekFrom::Start(start))?;
        let mut buf = Vec::new();
        file.take(len - start).read_to_end(&mut buf)?;
        self.position = start + buf.len() as u64;
        Ok(Some(String::from_utf8_lossy(&buf).into_owned()))
    }
}

/// A crash dump written since the game started.
pub fn crashed_since(crashes_folder: &Path, game_started: SystemTime) -> bool {
    let cutoff = game_started.checked_sub(DUMP_SLACK).unwrap_or(SystemTime::UNIX_EPOCH);
    let Ok(entries) = fs::read_dir(crashes_folder) else { return false };
    entries.flatten().any(|e| {
        e.path().extension().is_some_and(|x| x.eq_ignore_ascii_case("dmp"))
            && e.metadata().and_then(|m| m.modified()).is_ok_and(|t| t >= cutoff)
    })
}

/// At most 3 rejoins per 10 minutes, so a server that keeps kicking you isn't hammered.
#[derive(Debug, Default)]
pub struct Attempts {
    taken: Vec<Instant>,
}

impl Attempts {
    pub fn take(&mut self, now: Instant) -> bool {
        self.taken.retain(|a| now.checked_duration_since(*a).is_none_or(|d| d <= ATTEMPT_WINDOW));
        if self.taken.len() >= MAX_ATTEMPTS {
            return false;
        }
        self.taken.push(now);
        true
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Disconnect {
    pub kind: DisconnectKind,
    /// The reason the server gave (a kick message), when FiveM logged one.
    pub detail: Option<String>,
}

/// Watches one game session after another; call [`Watcher::tick`] every few seconds.
#[derive(Debug, Default)]
pub struct Watcher {
    running: bool,
    tail: Option<LogTail>,
    game_started: Option<SystemTime>,
}

impl Watcher {
    /// Returns at most one [`Disconnect`] per event: log events while the game runs, a crash when it just stopped
    /// and a fresh dump appeared. A kick followed by a normal close (no dump) is not a crash.
    pub fn tick(
        &mut self,
        game_running: bool,
        game_started: Option<SystemTime>,
        logs_folder: &Path,
        crashes_folder: &Path,
    ) -> Option<Disconnect> {
        if game_running {
            if !self.running {
                let started = game_started.unwrap_or_else(SystemTime::now);
                self.game_started = Some(started);
                self.tail = Some(LogTail::new(logs_folder, started));
            }
            self.running = true;
            let text = self.tail.as_mut()?.read_new()?;
            let (kind, detail) = classify(&text)?;
            return Some(Disconnect { kind, detail });
        }
        if !self.running {
            return None;
        }
        self.running = false;
        self.tail = None;
        let started = self.game_started.take()?;
        crashed_since(crashes_folder, started).then_some(Disconnect { kind: DisconnectKind::Crash, detail: None })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use tempfile::tempdir;

    fn line(msg: &str) -> String {
        format!("[    123456] [b3258_GTAProcess]             MainThrd/ {msg}\n")
    }

    fn write(path: &Path, text: &str) {
        fs::write(path, text).unwrap();
    }

    fn append(path: &Path, text: &str) {
        let mut f = fs::OpenOptions::new().append(true).open(path).unwrap();
        f.write_all(text.as_bytes()).unwrap();
    }

    fn set_modified(path: &Path, t: SystemTime) {
        File::options().write(true).open(path).unwrap().set_modified(t).unwrap();
    }

    #[test]
    fn classifies_each_kind() {
        assert_eq!(classify(&line("^1You were kicked from the server: AFK too long")).unwrap().0, DisconnectKind::Kick);
        assert_eq!(classify(&line("You are banned from this server")).unwrap().0, DisconnectKind::Ban);
        assert_eq!(classify(&line("Connection timed out")).unwrap(), (DisconnectKind::ConnectionLost, None));
        assert_eq!(classify("timed out after 120 seconds").unwrap().0, DisconnectKind::ConnectionLost);
        assert_eq!(classify("The server is restarting").unwrap().0, DisconnectKind::ConnectionLost);
    }

    #[test]
    fn classifies_enhanced_log_line() {
        let l = "[09-12-2026 23:13:13] [    info] [                ] Disconnected from the UDP server. Reason: [txAdmin] Server restarting (admin request)..\n";
        assert_eq!(
            classify(l),
            Some((DisconnectKind::ConnectionLost, Some("[txAdmin] Server restarting (admin request)".into())))
        );
        let bare = "[09-12-2026 23:13:13] [    info] Disconnected from the UDP server.\n";
        assert_eq!(classify(bare), Some((DisconnectKind::ConnectionLost, None)));
    }

    #[test]
    fn tail_follows_enhanced_logs_and_ignores_others() {
        let dir = tempdir().unwrap();
        write(&dir.path().join("cef-2026.log"), "no\n");
        write(&dir.path().join("fivem-launcher-2026.log"), "no\n");
        let mut tail = LogTail::new(dir.path(), SystemTime::now());
        assert_eq!(tail.read_new(), None);
        write(&dir.path().join("fivem-for-gtav-enhanced.log-2026-12-09_23-09-27.log"), "yes\n");
        assert_eq!(tail.read_new().as_deref(), Some("yes\n"));
    }

    #[test]
    fn classify_precedence_and_plain_lines() {
        assert_eq!(classify("connection lost\nyou were kicked: x").unwrap().0, DisconnectKind::Kick);
        assert_eq!(classify("you were kicked: x\nYou have been banned: cheating").unwrap().0, DisconnectKind::Ban);
        assert_eq!(classify(&line("Loading resource spawnmanager")), None);
        assert_eq!(classify(""), None);
    }

    #[test]
    fn extracts_reason() {
        let (_, d) = classify(&line("^1You were kicked from the server: AFK too long")).unwrap();
        assert_eq!(d.as_deref(), Some("AFK too long"));
        let (_, d) = classify("Kicked from the server: Reason: ^3Bad ^2words.\nnext line").unwrap();
        assert_eq!(d.as_deref(), Some("Bad words."));
        let (_, d) = classify("You were kicked from the server").unwrap();
        assert_eq!(d, None);
        let long = "x".repeat(300);
        let (_, d) = classify(&format!("You were kicked from the server: {long}")).unwrap();
        let d = d.unwrap();
        assert_eq!(d.chars().count(), 140);
        assert!(d.ends_with('…'));
    }

    #[test]
    fn reconnect_covers_matrix() {
        use DisconnectKind::*;
        for k in [Crash, Kick, ConnectionLost, Ban] {
            assert!(!ReconnectMode::Off.covers(k));
        }
        assert!(ReconnectMode::Crash.covers(Crash));
        assert!(!ReconnectMode::Crash.covers(ConnectionLost));
        assert!(ReconnectMode::Both.covers(Crash));
        assert!(ReconnectMode::Both.covers(ConnectionLost));
        for m in [ReconnectMode::Crash, ReconnectMode::Both] {
            assert!(!m.covers(Kick));
            assert!(!m.covers(Ban));
        }
    }

    #[test]
    fn attempts_limit_and_window() {
        let mut a = Attempts::default();
        let t = Instant::now();
        assert!(a.take(t));
        assert!(a.take(t + Duration::from_secs(60)));
        assert!(a.take(t + Duration::from_secs(120)));
        assert!(!a.take(t + Duration::from_secs(180)));
        // The first attempt leaves the window.
        assert!(a.take(t + Duration::from_secs(601)));
        assert!(!a.take(t + Duration::from_secs(602)));
    }

    #[test]
    fn tail_reads_new_session_log_from_start_then_only_new() {
        let dir = tempdir().unwrap();
        let log = dir.path().join("CitizenFX_log_2026-01-01T000000.log");
        write(&log, "first\n");
        let mut tail = LogTail::new(dir.path(), SystemTime::now());
        assert_eq!(tail.read_new().as_deref(), Some("first\n"));
        assert_eq!(tail.read_new(), None);
        append(&log, "second\n");
        assert_eq!(tail.read_new().as_deref(), Some("second\n"));
        assert_eq!(tail.read_new(), None);
    }

    #[test]
    fn tail_reads_old_log_only_from_its_end() {
        let dir = tempdir().unwrap();
        let log = dir.path().join("CitizenFX_log_old.log");
        write(&log, "old kick\n");
        // The game started long after the log was created.
        let mut tail = LogTail::new(dir.path(), SystemTime::now() + Duration::from_secs(3600));
        assert_eq!(tail.read_new(), None);
        append(&log, "new\n");
        assert_eq!(tail.read_new().as_deref(), Some("new\n"));
    }

    #[test]
    fn tail_switches_to_newer_log() {
        let dir = tempdir().unwrap();
        let a = dir.path().join("CitizenFX_log_a.log");
        write(&a, "a1\n");
        let now = SystemTime::now();
        set_modified(&a, now - Duration::from_secs(100));
        let mut tail = LogTail::new(dir.path(), now);
        assert_eq!(tail.read_new().as_deref(), Some("a1\n"));
        let b = dir.path().join("CitizenFX_log_b.log");
        write(&b, "b1\n");
        set_modified(&b, now);
        assert_eq!(tail.read_new().as_deref(), Some("b1\n"));
        assert_eq!(tail.read_new(), None);
    }

    #[test]
    fn tail_reads_only_last_mib() {
        let dir = tempdir().unwrap();
        let log = dir.path().join("CitizenFX_log_big.log");
        let mut data = vec![b'a'; 2 * 1024 * 1024];
        data.extend_from_slice(b"END");
        fs::write(&log, &data).unwrap();
        let mut tail = LogTail::new(dir.path(), SystemTime::now());
        let text = tail.read_new().unwrap();
        assert_eq!(text.len() as u64, MAX_LOG_BYTES_PER_TICK);
        assert!(text.ends_with("END"));
        assert_eq!(tail.read_new(), None);
    }

    #[test]
    fn tail_without_folder_or_logs_is_none() {
        let dir = tempdir().unwrap();
        let mut tail = LogTail::new(dir.path().join("missing"), SystemTime::now());
        assert_eq!(tail.read_new(), None);
        let mut tail = LogTail::new(dir.path(), SystemTime::now());
        write(&dir.path().join("other.txt"), "x");
        assert_eq!(tail.read_new(), None);
    }

    #[test]
    fn crash_dump_detection() {
        let dir = tempdir().unwrap();
        let now = SystemTime::now();
        assert!(!crashed_since(dir.path(), now));
        let old = dir.path().join("old.dmp");
        write(&old, "x");
        set_modified(&old, now - Duration::from_secs(3600));
        assert!(!crashed_since(dir.path(), now));
        let txt = dir.path().join("new.txt");
        write(&txt, "x");
        assert!(!crashed_since(dir.path(), now));
        write(&dir.path().join("new.dmp"), "x");
        // Within the 5 s slack before the start still counts.
        assert!(crashed_since(dir.path(), now + Duration::from_secs(3)));
        assert!(crashed_since(dir.path(), now));
        assert!(!crashed_since(&dir.path().join("missing"), now));
    }

    #[test]
    fn watcher_kick_raised_once() {
        let logs = tempdir().unwrap();
        let crashes = tempdir().unwrap();
        let mut w = Watcher::default();
        let started = Some(SystemTime::now());
        assert_eq!(w.tick(true, started, logs.path(), crashes.path()), None);
        let log = logs.path().join("CitizenFX_log_1.log");
        write(&log, &line("Loading things"));
        assert_eq!(w.tick(true, started, logs.path(), crashes.path()), None);
        append(&log, &line("^1You were kicked from the server: AFK too long"));
        let d = w.tick(true, started, logs.path(), crashes.path()).unwrap();
        assert_eq!(d, Disconnect { kind: DisconnectKind::Kick, detail: Some("AFK too long".into()) });
        assert_eq!(w.tick(true, started, logs.path(), crashes.path()), None);
        // Closing normally afterwards is not a crash.
        assert_eq!(w.tick(false, None, logs.path(), crashes.path()), None);
    }

    #[test]
    fn watcher_crash_with_fresh_dump() {
        let logs = tempdir().unwrap();
        let crashes = tempdir().unwrap();
        let mut w = Watcher::default();
        let started = Some(SystemTime::now());
        assert_eq!(w.tick(true, started, logs.path(), crashes.path()), None);
        write(&crashes.path().join("crash.dmp"), "x");
        let d = w.tick(false, None, logs.path(), crashes.path()).unwrap();
        assert_eq!(d, Disconnect { kind: DisconnectKind::Crash, detail: None });
        assert_eq!(w.tick(false, None, logs.path(), crashes.path()), None);
    }

    #[test]
    fn watcher_stop_without_dump_is_none() {
        let logs = tempdir().unwrap();
        let crashes = tempdir().unwrap();
        let mut w = Watcher::default();
        assert_eq!(w.tick(true, Some(SystemTime::now()), logs.path(), crashes.path()), None);
        assert_eq!(w.tick(false, None, logs.path(), crashes.path()), None);
    }
}
