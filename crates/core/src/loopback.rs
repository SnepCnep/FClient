//! The app's half of "Sign in with Discord", done the way RFC 8252 (OAuth for native apps) asks: the app listens on a
//! random port of 127.0.0.1, and after Discord the backend sends the browser there with a one-time code. Only the app
//! that started the sign-in gets that code, so a sign-in link someone else started and sent you can't hand them your
//! account: their app never sees the code your browser brings to your own PC.

use reqwest::Url;
use std::io;
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{mpsc, Semaphore};

/// The path the backend redirects the browser to.
pub const PATH: &str = "/fclient/discord";
const MAX_REQUEST: usize = 8 * 1024;
/// How long one connection may take to send its request (and take the answer).
const CONNECTION_TIME: Duration = Duration::from_secs(3);
/// Connections handled at once; more are closed right away.
const MAX_CONNECTIONS: usize = 128;

/// What the browser brought back.
#[derive(Debug, PartialEq, Eq)]
pub enum Callback {
    Code(String),
    /// The sign-in didn't finish (the backend says why when the app polls).
    Failed,
}

pub struct Loopback {
    listener: TcpListener,
    pub port: u16,
}

impl Loopback {
    /// Listens on a free port of 127.0.0.1 (only this PC can connect).
    pub async fn bind() -> io::Result<Self> {
        let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
        let port = listener.local_addr()?.port();
        Ok(Self { listener, port })
    }

    /// Waits for the browser's redirect for `state`. Anything else (a favicon request, another state) gets a 404 and is
    /// ignored. Each connection is handled on its own and dropped after a few seconds, so connections that send nothing
    /// (a web page can open them) never hold up the browser's.
    pub async fn wait(&self, state: &str) -> io::Result<Callback> {
        let (found, mut callbacks) = mpsc::channel(1);
        let slots = Arc::new(Semaphore::new(MAX_CONNECTIONS));
        loop {
            tokio::select! {
                accepted = self.listener.accept() => {
                    let (stream, _) = accepted?;
                    let Ok(slot) = slots.clone().try_acquire_owned() else { continue };
                    let (found, state) = (found.clone(), state.to_string());
                    tokio::spawn(async move {
                        let _slot = slot;
                        if let Some(callback) = handle(stream, &state).await {
                            let _ = found.send(callback).await;
                        }
                    });
                }
                Some(callback) = callbacks.recv() => return Ok(callback),
            }
        }
    }
}

/// One connection: our callback (answered with a small page), or None after a 404 or a timeout.
async fn handle(mut stream: TcpStream, state: &str) -> Option<Callback> {
    let request = tokio::time::timeout(CONNECTION_TIME, read_request(&mut stream)).await.ok()?.ok()?;
    let callback = parse(&request, state);
    let (status, body) = match &callback {
        Some(Callback::Code(_)) => ("200 OK", page("Signed in", "Going back to FClient…", true)),
        Some(Callback::Failed) => ("200 OK", page("That didn't work", "Go back to FClient to see why.", false)),
        None => ("404 Not Found", String::new()),
    };
    let _ = tokio::time::timeout(CONNECTION_TIME, respond(&mut stream, status, &body)).await;
    callback
}

async fn read_request(stream: &mut TcpStream) -> io::Result<String> {
    let mut buffer = Vec::with_capacity(1024);
    let mut chunk = [0u8; 1024];
    while !buffer.windows(4).any(|w| w == b"\r\n\r\n") {
        let n = stream.read(&mut chunk).await?;
        if n == 0 || buffer.len() + n > MAX_REQUEST {
            break;
        }
        buffer.extend_from_slice(&chunk[..n]);
    }
    Ok(String::from_utf8_lossy(&buffer).into_owned())
}

async fn respond(stream: &mut TcpStream, status: &str, body: &str) -> io::Result<()> {
    let head = format!(
        "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nConnection: close\r\n\r\n",
        body.len()
    );
    stream.write_all(head.as_bytes()).await?;
    stream.write_all(body.as_bytes()).await?;
    stream.shutdown().await
}

/// `GET /fclient/discord?state=…&code=…` (or `&error=…`) for our state; None for anything else.
fn parse(request: &str, state: &str) -> Option<Callback> {
    let target = request.lines().next()?.strip_prefix("GET ")?.split(' ').next()?;
    let url = Url::parse(&format!("http://127.0.0.1{target}")).ok()?;
    if url.path() != PATH {
        return None;
    }
    let value = |key: &str| url.query_pairs().find(|(k, _)| k == key).map(|(_, v)| v.into_owned());
    if value("state")? != state {
        return None;
    }
    match value("code") {
        Some(code) if !code.is_empty() && code.len() <= 128 => Some(Callback::Code(code)),
        _ => Some(Callback::Failed),
    }
}

/// A small page in FClient's colours. Only fixed text goes in. With `close` the tab closes itself after a moment;
/// browsers only allow that for some tabs (not after you clicked through Discord's page, in most), so when it's still
/// open the text says it can be closed. FClient comes to the front meanwhile.
fn page(title: &str, text: &str, close: bool) -> String {
    let script = if close {
        "<script>setTimeout(function(){window.close();setTimeout(function(){document.getElementById('t').textContent='You can close this tab now.'},400)},900)</script>"
    } else {
        ""
    };
    format!(
        "<!doctype html><meta charset=\"utf-8\"><title>{title}</title><style>body{{font-family:system-ui,sans-serif;background:#0d0f14;color:#eceef2;display:grid;place-items:center;height:100vh;margin:0}}main{{background:#161a22;border:1px solid #252a35;border-radius:14px;padding:32px 40px;max-width:420px;text-align:center}}h1{{font-size:20px;margin:0 0 8px}}p{{color:#8a91a0;margin:0}}</style><main><h1>{title}</h1><p id=\"t\">{text}</p></main>{script}"
    )
}

/// The sign-in address the backend gave is Discord's own authorize page (anything else is never opened).
pub fn is_discord_authorize_url(url: &str) -> bool {
    Url::parse(url).is_ok_and(|u| u.scheme() == "https" && u.host_str() == Some("discord.com") && u.port().is_none() && u.path().starts_with("/oauth2/authorize"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_only_our_callback() {
        let get = |target: &str| format!("GET {target} HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n");
        assert_eq!(parse(&get("/fclient/discord?state=abc&code=xyz"), "abc"), Some(Callback::Code("xyz".into())));
        assert_eq!(parse(&get("/fclient/discord?state=abc&error=1"), "abc"), Some(Callback::Failed));
        assert_eq!(parse(&get("/fclient/discord?state=other&code=xyz"), "abc"), None, "another sign-in's state");
        assert_eq!(parse(&get("/favicon.ico"), "abc"), None);
        assert_eq!(parse("POST /fclient/discord?state=abc&code=x HTTP/1.1\r\n\r\n", "abc"), None);
        assert_eq!(parse("", "abc"), None);
    }

    #[test]
    fn opens_only_discords_authorize_page() {
        assert!(is_discord_authorize_url("https://discord.com/oauth2/authorize?client_id=1&state=x"));
        for bad in [
            "http://discord.com/oauth2/authorize",
            "https://discord.com.evil.example/oauth2/authorize",
            "https://evil.example/oauth2/authorize?discord.com",
            "file:///C:/Windows/System32/calc.exe",
            "\\\\attacker\\share\\x.exe",
            "ms-msdt:/id",
            "https://discord.com:8443/oauth2/authorize",
            "https://discord.com/login",
        ] {
            assert!(!is_discord_authorize_url(bad), "{bad}");
        }
    }

    #[tokio::test]
    async fn silent_connections_dont_hold_up_the_browser() {
        let loopback = Loopback::bind().await.unwrap();
        let port = loopback.port;
        let started = std::time::Instant::now();
        let browser = tokio::spawn(async move {
            // Ten connections that never send anything (as a web page could open), then the real redirect.
            let mut silent = Vec::new();
            for _ in 0..10 {
                silent.push(TcpStream::connect(("127.0.0.1", port)).await.unwrap());
            }
            let mut stream = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
            stream.write_all(b"GET /fclient/discord?state=s2&code=quick HTTP/1.1\r\nHost: x\r\n\r\n").await.unwrap();
            let mut reply = String::new();
            stream.read_to_string(&mut reply).await.unwrap();
            assert!(reply.starts_with("HTTP/1.1 200"));
            drop(silent);
        });
        assert_eq!(loopback.wait("s2").await.unwrap(), Callback::Code("quick".into()));
        assert!(started.elapsed() < Duration::from_secs(2), "answered without waiting for the silent ones");
        browser.await.unwrap();
    }

    #[tokio::test]
    async fn hands_back_the_code_from_the_browser() {
        let loopback = Loopback::bind().await.unwrap();
        let port = loopback.port;
        let browser = tokio::spawn(async move {
            // A stray request first, then the real redirect.
            for target in ["/favicon.ico", "/fclient/discord?state=s1&code=one-time"] {
                let mut stream = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
                stream.write_all(format!("GET {target} HTTP/1.1\r\nHost: x\r\n\r\n").as_bytes()).await.unwrap();
                let mut reply = String::new();
                stream.read_to_string(&mut reply).await.unwrap();
                assert!(reply.starts_with(if target.contains("state") { "HTTP/1.1 200" } else { "HTTP/1.1 404" }));
            }
        });
        assert_eq!(loopback.wait("s1").await.unwrap(), Callback::Code("one-time".into()));
        browser.await.unwrap();
    }
}
