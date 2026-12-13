//! Discord Rich Presence over the local IPC named pipe.
//! All pipe IO happens on one background thread; callers never block.

use serde_json::{json, Map, Value};
use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

pub const DEFAULT_APP_ID: &str = "1552420352850661568";
const RETRY_EVERY: Duration = Duration::from_secs(15);
const IDLE_WAIT: Duration = Duration::from_secs(60);
const MAX_FRAME: usize = 1 << 20;

const OP_HANDSHAKE: u32 = 0;
const OP_FRAME: u32 = 1;
const OP_CLOSE: u32 = 2;
const OP_PING: u32 = 3;
const OP_PONG: u32 = 4;

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Activity {
    pub details: String,
    pub state: Option<String>,
    pub started_at: Option<i64>,
    pub large_image: Option<String>,
    pub large_text: Option<String>,
    pub buttons: Vec<(String, String)>,
}

pub struct Presence {
    tx: Sender<Option<Activity>>,
}

impl Presence {
    pub fn start(app_id: Option<&str>) -> Presence {
        let id = app_id
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from)
            .or_else(|| option_env!("FCLIENT_DISCORD_APP_ID").filter(|s| !s.is_empty()).map(String::from))
            .unwrap_or_else(|| DEFAULT_APP_ID.to_string());
        let (tx, rx) = channel::<Option<Activity>>();
        let spawned = std::thread::Builder::new().name("discord-presence".into()).spawn(move || {
            let mut w = Worker { app_id: id, conn: None, sent: None, last_attempt: None, nonce: 0 };
            let mut wanted: Option<String> = None;
            loop {
                let wait = w.next_wait(&wanted);
                match rx.recv_timeout(wait) {
                    Ok(msg) => {
                        wanted = msg.map(|a| build_activity(&a).to_string());
                        // Coalesce anything queued meanwhile.
                        while let Ok(m) = rx.try_recv() {
                            wanted = m.map(|a| build_activity(&a).to_string());
                        }
                    }
                    Err(RecvTimeoutError::Timeout) => {}
                    Err(RecvTimeoutError::Disconnected) => {
                        w.reconcile(&None);
                        return;
                    }
                }
                w.reconcile(&wanted);
            }
        });
        if let Err(e) = spawned {
            log::debug!("discord: thread spawn failed: {e}");
        }
        Presence { tx }
    }

    pub fn set(&self, activity: Option<Activity>) {
        let _ = self.tx.send(activity);
    }
}

struct Worker {
    app_id: String,
    conn: Option<File>,
    sent: Option<String>,
    last_attempt: Option<Instant>,
    nonce: u64,
}

impl Worker {
    fn next_wait(&self, wanted: &Option<String>) -> Duration {
        let pending = wanted.is_some() && (self.conn.is_none() || self.sent != *wanted);
        if !pending {
            return IDLE_WAIT;
        }
        match self.last_attempt {
            Some(t) if self.conn.is_none() => RETRY_EVERY.saturating_sub(t.elapsed()).max(Duration::from_secs(1)),
            _ => Duration::from_millis(1),
        }
    }

    fn reconcile(&mut self, wanted: &Option<String>) {
        match wanted {
            None => {
                if self.conn.is_some() {
                    if self.sent.is_some() {
                        let _ = self.send_activity_json("null");
                    }
                    self.conn = None; // closing the pipe removes the activity
                }
                self.sent = None;
            }
            Some(json) => {
                if self.conn.is_some() && self.sent.as_ref() == Some(json) {
                    return;
                }
                if self.conn.is_none() {
                    if let Some(t) = self.last_attempt {
                        if t.elapsed() < RETRY_EVERY {
                            return;
                        }
                    }
                    self.last_attempt = Some(Instant::now());
                    match connect(&self.app_id) {
                        Ok(f) => {
                            log::info!("discord: rich presence connected");
                            self.conn = Some(f);
                            self.sent = None;
                        }
                        Err(e) => {
                            log::debug!("discord: connect failed: {e}");
                            return;
                        }
                    }
                }
                match self.send_activity_json(json) {
                    Ok(()) => self.sent = Some(json.clone()),
                    Err(e) => {
                        log::debug!("discord: send failed, disconnecting: {e}");
                        self.conn = None;
                        self.sent = None;
                    }
                }
            }
        }
    }

    fn send_activity_json(&mut self, activity_json: &str) -> std::io::Result<()> {
        self.nonce += 1;
        let nonce = format!("fc-{}-{}", std::process::id(), self.nonce);
        let activity: Value = serde_json::from_str(activity_json).unwrap_or(Value::Null);
        let payload = json!({
            "cmd": "SET_ACTIVITY",
            "args": { "pid": std::process::id(), "activity": activity },
            "nonce": nonce,
        });
        let f = self.conn.as_mut().ok_or_else(|| std::io::Error::other("not connected"))?;
        write_frame(f, OP_FRAME, payload.to_string().as_bytes())?;
        // Read and discard the reply (answering pings on the way).
        loop {
            let (op, body) = read_frame(f)?;
            match op {
                OP_PING => write_frame(f, OP_PONG, &body)?,
                OP_CLOSE => return Err(std::io::Error::other("closed by discord")),
                _ => {
                    if is_error(&body) {
                        log::debug!("discord: activity rejected: {}", String::from_utf8_lossy(&body));
                    }
                    return Ok(());
                }
            }
        }
    }
}

fn is_error(body: &[u8]) -> bool {
    serde_json::from_slice::<Value>(body)
        .map(|v| v.get("evt").and_then(Value::as_str) == Some("ERROR"))
        .unwrap_or(false)
}

fn connect(app_id: &str) -> std::io::Result<File> {
    let mut last = std::io::Error::other("no discord pipe");
    for i in 0..10 {
        let path = format!(r"\\.\pipe\discord-ipc-{i}");
        match OpenOptions::new().read(true).write(true).open(&path) {
            Ok(mut f) => match handshake(&mut f, app_id) {
                Ok(()) => return Ok(f),
                Err(e) => last = e,
            },
            Err(e) => last = e,
        }
    }
    Err(last)
}

fn handshake(f: &mut File, app_id: &str) -> std::io::Result<()> {
    let hello = json!({ "v": 1, "client_id": app_id });
    write_frame(f, OP_HANDSHAKE, hello.to_string().as_bytes())?;
    loop {
        let (op, body) = read_frame(f)?;
        match op {
            OP_PING => write_frame(f, OP_PONG, &body)?,
            OP_CLOSE => return Err(std::io::Error::other("handshake refused")),
            _ => {
                let v: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
                return match v.get("evt").and_then(Value::as_str) {
                    Some("READY") => Ok(()),
                    _ => Err(std::io::Error::other("handshake error")),
                };
            }
        }
    }
}

pub(crate) fn encode_frame(op: u32, body: &[u8]) -> Vec<u8> {
    let mut v = Vec::with_capacity(8 + body.len());
    v.extend_from_slice(&op.to_le_bytes());
    v.extend_from_slice(&(body.len() as u32).to_le_bytes());
    v.extend_from_slice(body);
    v
}

fn write_frame<W: Write>(w: &mut W, op: u32, body: &[u8]) -> std::io::Result<()> {
    w.write_all(&encode_frame(op, body))?;
    w.flush()
}

fn read_frame<R: Read>(r: &mut R) -> std::io::Result<(u32, Vec<u8>)> {
    let mut head = [0u8; 8];
    r.read_exact(&mut head)?;
    let op = u32::from_le_bytes([head[0], head[1], head[2], head[3]]);
    let len = u32::from_le_bytes([head[4], head[5], head[6], head[7]]) as usize;
    if len > MAX_FRAME {
        return Err(std::io::Error::other("frame too large"));
    }
    let mut body = vec![0u8; len];
    r.read_exact(&mut body)?;
    Ok((op, body))
}

fn strip_colour_codes(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        if c == '^' && it.peek().is_some_and(|n| n.is_ascii_digit()) {
            it.next();
        } else {
            out.push(c);
        }
    }
    out
}

fn truncate(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_string();
    }
    let mut t: String = s.chars().take(max - 1).collect();
    t.push('…');
    t
}

/// Clean a text to Discord's 2..=128 rule. Returns None if empty.
fn clean_text(s: &str, max: usize) -> Option<String> {
    let t = strip_colour_codes(s);
    let t = t.trim();
    if t.is_empty() {
        return None;
    }
    let mut t = truncate(t, max);
    if t.chars().count() < 2 {
        t.push('\u{00A0}');
    }
    Some(t)
}

fn valid_button(label: &str, url: &str) -> Option<Value> {
    let label = strip_colour_codes(label);
    let label = label.trim();
    let url = url.trim();
    if label.is_empty() || !url.starts_with("https://") || url.len() <= 8 || url.len() > 512 {
        return None;
    }
    Some(json!({ "label": truncate(label, 32), "url": url }))
}

pub(crate) fn build_activity(a: &Activity) -> Value {
    let mut m = Map::new();
    m.insert("details".into(), json!(clean_text(&a.details, 128).unwrap_or_else(|| "FClient".into())));
    if let Some(s) = a.state.as_deref().and_then(|s| clean_text(s, 128)) {
        m.insert("state".into(), json!(s));
    }
    if let Some(t) = a.started_at {
        m.insert("timestamps".into(), json!({ "start": t }));
    }
    let mut assets = Map::new();
    let img = a
        .large_image
        .as_deref()
        .map(str::trim)
        .filter(|u| u.starts_with("https://") && u.len() <= 256)
        .unwrap_or("fclient");
    assets.insert("large_image".into(), json!(img));
    if let Some(t) = a.large_text.as_deref().and_then(|s| clean_text(s, 128)) {
        assets.insert("large_text".into(), json!(t));
    }
    m.insert("assets".into(), Value::Object(assets));
    let buttons: Vec<Value> = a.buttons.iter().filter_map(|(l, u)| valid_button(l, u)).take(2).collect();
    if !buttons.is_empty() {
        m.insert("buttons".into(), Value::Array(buttons));
    }
    Value::Object(m)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn frame_roundtrip() {
        let bytes = encode_frame(1, b"{\"a\":1}");
        assert_eq!(&bytes[..4], &1u32.to_le_bytes());
        assert_eq!(&bytes[4..8], &7u32.to_le_bytes());
        let (op, body) = read_frame(&mut Cursor::new(bytes)).unwrap();
        assert_eq!(op, 1);
        assert_eq!(body, b"{\"a\":1}");
    }

    #[test]
    fn frame_rejects_huge_and_truncated() {
        let mut b = Vec::new();
        b.extend_from_slice(&1u32.to_le_bytes());
        b.extend_from_slice(&u32::MAX.to_le_bytes());
        assert!(read_frame(&mut Cursor::new(b)).is_err());
        let mut b = encode_frame(1, b"abcd");
        b.truncate(10);
        assert!(read_frame(&mut Cursor::new(b)).is_err());
    }

    #[test]
    fn minimal_activity() {
        let v = build_activity(&Activity { details: "In the menus".into(), ..Default::default() });
        assert_eq!(v["details"], "In the menus");
        assert!(v.get("state").is_none());
        assert!(v.get("timestamps").is_none());
        assert!(v.get("buttons").is_none());
        assert_eq!(v["assets"]["large_image"], "fclient");
        assert!(v["assets"].get("large_text").is_none());
        assert!(!v.to_string().contains("null"));
    }

    #[test]
    fn full_activity() {
        let v = build_activity(&Activity {
            details: "^1Spring^7bank".into(),
            state: Some("54 of 200 players".into()),
            started_at: Some(1_700_000_000),
            large_image: Some("https://x.test/logo.png".into()),
            large_text: Some("Logo".into()),
            buttons: vec![
                ("Join".into(), "https://a.test/j".into()),
                ("Bad".into(), "http://a.test".into()),
                ("Web".into(), "https://a.test".into()),
                ("Third".into(), "https://c.test".into()),
            ],
        });
        assert_eq!(v["details"], "Springbank");
        assert_eq!(v["timestamps"]["start"], 1_700_000_000);
        assert_eq!(v["assets"]["large_image"], "https://x.test/logo.png");
        let b = v["buttons"].as_array().unwrap();
        assert_eq!(b.len(), 2);
        assert_eq!(b[1]["label"], "Web");
    }

    #[test]
    fn truncation_and_padding() {
        let v = build_activity(&Activity {
            details: "x".repeat(300),
            state: Some("a".into()),
            large_image: Some("http://insecure".into()),
            buttons: vec![("L".repeat(50), "https://a.test".into())],
            ..Default::default()
        });
        let d = v["details"].as_str().unwrap();
        assert_eq!(d.chars().count(), 128);
        assert!(d.ends_with('…'));
        assert_eq!(v["state"].as_str().unwrap().chars().count(), 2);
        assert_eq!(v["assets"]["large_image"], "fclient");
        assert_eq!(v["buttons"][0]["label"].as_str().unwrap().chars().count(), 32);
    }

    #[test]
    fn empty_details_and_long_url() {
        let long = format!("https://a.test/{}", "p".repeat(600));
        let v = build_activity(&Activity {
            details: "^1 ".into(),
            state: Some("   ".into()),
            buttons: vec![("Ok".into(), long)],
            ..Default::default()
        });
        assert_eq!(v["details"], "FClient");
        assert!(v.get("state").is_none());
        assert!(v.get("buttons").is_none());
    }

    #[test]
    fn colour_codes() {
        assert_eq!(strip_colour_codes("^0a^9b^c ^"), "ab^c ^");
    }
}
