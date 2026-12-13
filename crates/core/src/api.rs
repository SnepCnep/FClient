//! The FClient backend: sign-in, the v2 sync, and the few direct actions (friend requests).

use crate::protocol::{Me, SyncRequest, SyncResponse};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use serde_json::json;
use std::time::Duration;

#[derive(Deserialize)]
struct RegisterChallenge {
    challenge: String,
    bits: u32,
}

#[derive(Debug, thiserror::Error)]
pub enum ApiError {
    #[error("Can't reach FClient's server. Changes are kept and sent later.")]
    Offline,
    /// 401: the session expired (or the password was wrong when signing in).
    #[error("{0}")]
    Unauthorized(String),
    /// 403: banned, or not allowed (a friend who doesn't accept requests).
    #[error("{0}")]
    Forbidden(String),
    /// 426: this client is too old for the backend.
    #[error("{message}")]
    TooOld { message: String, min_version: String },
    #[error("Too many requests. Try again in {0} s.")]
    RateLimited(u64),
    #[error("{message}")]
    Http { status: u16, message: String },
}

impl ApiError {
    /// Worth retrying later with the same data.
    pub fn is_temporary(&self) -> bool {
        matches!(self, ApiError::Offline | ApiError::RateLimited(_)) || matches!(self, ApiError::Http { status, .. } if *status >= 500)
    }

    pub fn retry_after(&self) -> Option<Duration> {
        match self {
            ApiError::RateLimited(seconds) => Some(Duration::from_secs(*seconds)),
            _ => None,
        }
    }
}

/// A 404 on the sync means the server answered but still runs an FClient server without v2 sync.
fn sync_route_missing(err: ApiError) -> ApiError {
    match err {
        ApiError::Http { status: 404, .. } => ApiError::Http {
            status: 404,
            message: "FClient's server doesn't support this version yet. Your playtime is kept on this PC and sent as soon as it does.".into(),
        },
        other => other,
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LoginResult {
    pub token: String,
    pub expires_at: String,
    pub user: Me,
    #[serde(default)]
    pub removal_cancelled: bool,
}

#[derive(Debug, Clone, Deserialize)]
pub struct DiscordStart {
    pub url: String,
    pub state: String,
    pub secret: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "status", rename_all = "lowercase")]
pub enum DiscordPoll {
    Pending,
    Done(LoginResult),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FriendRequestResult {
    /// "pending", or "accepted" when they had already asked you.
    pub status: String,
    pub username: String,
}

#[derive(Clone)]
pub struct Api {
    http: reqwest::Client,
    base: String,
}

impl Api {
    pub fn new(base_url: &str, version: &str) -> Self {
        let http = reqwest::Client::builder()
            .user_agent(format!("FClient/{version} (+https://github.com/SnepCnep/fclient)"))
            .timeout(Duration::from_secs(15))
            .connect_timeout(Duration::from_secs(6))
            .build()
            .expect("HTTP client");
        Self { http, base: base_url.trim_end_matches('/').to_string() }
    }

    pub fn base_url(&self) -> &str {
        &self.base
    }

    async fn send<T: DeserializeOwned>(&self, request: reqwest::RequestBuilder, token: Option<&str>) -> Result<T, ApiError> {
        let request = match token {
            Some(token) => request.bearer_auth(token),
            None => request,
        };
        let response = request.send().await.map_err(|_| ApiError::Offline)?;
        let status = response.status().as_u16();
        if (200..300).contains(&status) {
            if status == 204 {
                return serde_json::from_value(serde_json::Value::Null).map_err(|_| ApiError::Http { status, message: "Empty answer.".into() });
            }
            return response.json::<T>().await.map_err(|e| ApiError::Http { status, message: format!("Unexpected answer: {e}") });
        }
        let retry = response.headers().get("retry-after").and_then(|v| v.to_str().ok()?.parse().ok()).unwrap_or(30);
        let body: serde_json::Value = response.json().await.unwrap_or_default();
        let message = body["error"].as_str().unwrap_or("Something went wrong.").to_string();
        Err(match status {
            401 => ApiError::Unauthorized(message),
            403 => ApiError::Forbidden(message),
            426 => ApiError::TooOld { message, min_version: body["minVersion"].as_str().unwrap_or("").to_string() },
            429 | 503 => ApiError::RateLimited(retry),
            _ => ApiError::Http { status, message },
        })
    }

    fn post(&self, path: &str) -> reqwest::RequestBuilder {
        self.http.post(format!("{}{path}", self.base))
    }

    pub async fn login(&self, username: &str, password: &str) -> Result<LoginResult, ApiError> {
        let body = json!({ "username": username, "password": password, "remember": true });
        self.send(self.post("/api/auth/login").json(&body), None).await
    }

    /// Signing up: the backend's challenge first (instead of a captcha, see [`crate::work`]), solved here, then the
    /// account.
    pub async fn register(&self, username: &str, password: &str) -> Result<LoginResult, ApiError> {
        let RegisterChallenge { challenge, bits } = self.send(self.post("/api/auth/register/challenge").json(&json!({})), None).await?;
        let nonce = tokio::task::spawn_blocking({
            let challenge = challenge.clone();
            move || crate::work::solve(&challenge, bits)
        })
        .await
        .ok()
        .flatten()
        .ok_or_else(|| ApiError::Http { status: 400, message: "The server asked for too much work to sign up. Try again later.".into() })?;
        let body = json!({ "username": username, "password": password, "remember": true, "challenge": challenge, "nonce": nonce.to_string() });
        self.send(self.post("/api/auth/register").json(&body), None).await
    }

    /// Sign in with Discord: open `url` in the browser; after Discord the backend sends the browser to
    /// `http://127.0.0.1:<port>` (see [`crate::loopback`]) with a one-time code, which finishes it.
    pub async fn discord_start(&self, port: u16) -> Result<DiscordStart, ApiError> {
        self.send(self.post("/api/auth/discord/start").json(&json!({ "remember": true, "port": port })), None).await
    }

    /// Without `code`: still waiting, or why it failed. With the code from the browser: the session.
    pub async fn discord_poll(&self, start: &DiscordStart, code: Option<&str>) -> Result<DiscordPoll, ApiError> {
        let body = json!({ "state": start.state, "secret": start.secret, "code": code });
        self.send(self.post("/api/auth/discord/poll").json(&body), None).await
    }

    pub async fn logout(&self, token: &str) -> Result<(), ApiError> {
        self.send::<Option<serde_json::Value>>(self.post("/api/auth/logout"), Some(token)).await.map(|_| ())
    }

    pub async fn sync(&self, token: &str, request: &SyncRequest) -> Result<SyncResponse, ApiError> {
        self.send(self.post("/api/v2/sync").json(request), Some(token)).await.map_err(sync_route_missing)
    }

    /// The quit sync: short timeout, the app is closing.
    pub async fn sync_quick(&self, token: &str, request: &SyncRequest) -> Result<SyncResponse, ApiError> {
        self.send(self.post("/api/v2/sync").json(request).timeout(Duration::from_secs(3)), Some(token)).await.map_err(sync_route_missing)
    }

    pub async fn friend_request(&self, token: &str, query: &str) -> Result<FriendRequestResult, ApiError> {
        self.send(self.post("/api/friends/requests").json(&json!({ "query": query })), Some(token)).await
    }

    pub async fn accept_request(&self, token: &str, id: &str) -> Result<(), ApiError> {
        let path = format!("/api/friends/requests/{}/accept", urlencode(id));
        self.send::<Option<serde_json::Value>>(self.post(&path), Some(token)).await.map(|_| ())
    }

    /// Declines an incoming request or cancels your own.
    pub async fn dismiss_request(&self, token: &str, id: &str) -> Result<(), ApiError> {
        let url = format!("{}/api/friends/requests/{}", self.base, urlencode(id));
        self.send::<Option<serde_json::Value>>(self.http.delete(url), Some(token)).await.map(|_| ())
    }

    pub async fn remove_friend(&self, token: &str, user_id: &str) -> Result<(), ApiError> {
        let url = format!("{}/api/friends/{}", self.base, urlencode(user_id));
        self.send::<Option<serde_json::Value>>(self.http.delete(url), Some(token)).await.map(|_| ())
    }

    /// A friend's (or your own) picture as PNG bytes; fetch once per avatar version and cache it.
    pub async fn avatar(&self, token: &str, user_id: &str, version: &str) -> Result<Vec<u8>, ApiError> {
        let url = format!("{}/api/users/{}/avatar?v={}", self.base, urlencode(user_id), urlencode(version));
        let response = self.http.get(url).bearer_auth(token).send().await.map_err(|_| ApiError::Offline)?;
        if !response.status().is_success() {
            return Err(ApiError::Http { status: response.status().as_u16(), message: "No picture.".into() });
        }
        Ok(response.bytes().await.map_err(|_| ApiError::Offline)?.to_vec())
    }
}

/// Ids and versions only hold URL-safe characters; anything else is percent-encoded.
fn urlencode(value: &str) -> String {
    value
        .bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_path_parts() {
        assert_eq!(urlencode("a-b_c.d~1"), "a-b_c.d~1");
        assert_eq!(urlencode("../x y"), "..%2Fx%20y");
    }

    #[test]
    fn discord_poll_parses_both_states() {
        let pending: DiscordPoll = serde_json::from_str(r#"{"status":"pending"}"#).unwrap();
        assert!(matches!(pending, DiscordPoll::Pending));
        let done: DiscordPoll = serde_json::from_str(
            r#"{"status":"done","token":"t","expiresAt":"x","user":{"id":"u","username":"a","role":"user","friendKey":"ABCD-EFGH","avatarVersion":null,"hasPassword":false}}"#,
        )
        .unwrap();
        assert!(matches!(done, DiscordPoll::Done(LoginResult { ref token, .. }) if token == "t"));
    }
}
