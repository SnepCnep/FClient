//! The v2 sync protocol's messages (docs/sync-protocol.md). Field names match the JSON exactly.

use crate::fivem::Edition;
use crate::playtime::Session;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use uuid::Uuid;

pub const PROTOCOL: u32 = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Reason {
    Start,
    Game,
    Change,
    Open,
    Poll,
    Keepalive,
    Quit,
}

#[derive(Debug, Clone, Serialize)]
pub struct ClientInfo {
    pub version: String,
    pub platform: &'static str,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Have {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rev: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub friends: Option<String>,
    /// Always sent: null means "I have none".
    pub announcement: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PresenceState {
    Online,
    Idle,
    Playing,
    Offline,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PresenceServer {
    pub name: String,
    pub address: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Presence {
    pub state: PresenceState,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub server: Option<PresenceServer>,
}

/// A saved server, exactly as the backend stores it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerDoc {
    pub id: Uuid,
    pub name: String,
    pub address: String,
    #[serde(default)]
    pub is_pinned: bool,
    #[serde(default)]
    pub auto_added: bool,
    #[serde(default)]
    pub removed: bool,
    pub added_at: DateTime<Utc>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub endpoints: Option<String>,
    /// FiveM for GTA V Legacy or Enhanced (the two don't mix). None = not known yet, treated as Legacy.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edition: Option<Edition>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionOut {
    #[serde(flatten)]
    pub session: Session,
    pub open: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct SyncRequest {
    pub protocol: u32,
    pub client: ClientInfo,
    pub reason: Reason,
    pub have: Have,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub presence: Option<Presence>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub sessions: Vec<SessionOut>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub servers: Vec<ServerDoc>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub settings: Option<Map<String, Value>>,
    pub friends: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Me {
    pub id: String,
    pub username: String,
    pub role: String,
    pub friend_key: String,
    pub avatar_version: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct Ack {
    #[serde(default)]
    pub sessions: Vec<Uuid>,
    #[serde(default)]
    pub servers: Vec<Uuid>,
    #[serde(default)]
    pub settings: bool,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Rejection {
    pub kind: String,
    pub id: Option<String>,
    pub error: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Total {
    pub server_id: Option<Uuid>,
    pub seconds: i64,
    pub sessions: i64,
    pub last_played_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecentSession {
    pub id: Uuid,
    pub server_id: Option<Uuid>,
    pub started_at: DateTime<Utc>,
    pub ended_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Playtime {
    pub totals: Vec<Total>,
    pub recent: Vec<RecentSession>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Data {
    pub servers: Vec<ServerDoc>,
    pub settings: Map<String, Value>,
    pub playtime: Playtime,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FriendPresence {
    pub state: PresenceState,
    pub server_name: Option<String>,
    pub server_address: Option<String>,
    pub since: Option<String>,
    pub last_seen: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Friend {
    pub user_id: String,
    pub username: String,
    pub avatar_version: Option<String>,
    pub discord: Option<String>,
    pub friends_since: Option<String>,
    pub presence: FriendPresence,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FriendRequest {
    pub id: String,
    pub user_id: String,
    pub username: String,
    pub avatar_version: Option<String>,
    pub created_at: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct FriendList {
    pub friends: Vec<Friend>,
    pub incoming: Vec<FriendRequest>,
    pub outgoing: Vec<FriendRequest>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct FriendsSection {
    pub hash: String,
    #[serde(flatten)]
    pub list: FriendList,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Announcement {
    pub id: String,
    pub text: String,
    pub link: Option<String>,
    pub link_text: Option<String>,
    pub tone: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Timing {
    pub active_seconds: u64,
    pub idle_seconds: u64,
    pub lease_seconds: u64,
}

impl Default for Timing {
    fn default() -> Self {
        Self { active_seconds: 120, idle_seconds: 900, lease_seconds: 1200 }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncResponse {
    pub rev: i64,
    pub me: Me,
    #[serde(default)]
    pub ack: Ack,
    #[serde(default)]
    pub rejected: Vec<Rejection>,
    pub data: Option<Data>,
    pub friends: Option<FriendsSection>,
    /// Missing = unchanged; null = taken down; an object = new.
    #[serde(default, deserialize_with = "present")]
    pub announcement: Option<Option<Announcement>>,
    pub timing: Timing,
}

/// Tells "missing" (None) apart from "null" (Some(None)).
fn present<'de, D, T>(d: D) -> Result<Option<Option<T>>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::<T>::deserialize(d).map(Some)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn request_matches_the_documented_shape() {
        let session = Session {
            id: Uuid::nil(),
            server_id: None,
            started_at: DateTime::from_timestamp(0, 0).unwrap(),
            ended_at: DateTime::from_timestamp(60, 0).unwrap(),
        };
        let req = SyncRequest {
            protocol: PROTOCOL,
            client: ClientInfo { version: "2.0.0".into(), platform: "windows" },
            reason: Reason::Keepalive,
            have: Have { rev: Some(4), friends: None, announcement: None },
            presence: Some(Presence { state: PresenceState::Online, server: None }),
            sessions: vec![SessionOut { session, open: true }],
            servers: vec![],
            settings: None,
            friends: true,
        };
        let json = serde_json::to_value(&req).unwrap();
        assert_eq!(json["reason"], "keepalive");
        assert_eq!(json["have"], serde_json::json!({ "rev": 4, "announcement": null }));
        assert_eq!(json["presence"], serde_json::json!({ "state": "online" }));
        assert_eq!(json["sessions"][0]["serverId"], Value::Null);
        assert_eq!(json["sessions"][0]["open"], true);
        assert_eq!(json["sessions"][0]["startedAt"], "1970-01-01T00:00:00Z");
        assert!(json.get("servers").is_none());
    }

    #[test]
    fn announcement_missing_null_and_set_are_different() {
        let base = r#""rev":1,"me":{"id":"u","username":"a","role":"user","friendKey":"ABCD-EFGH","avatarVersion":null},"timing":{"activeSeconds":120,"idleSeconds":900,"leaseSeconds":1200}"#;
        let parse = |extra: &str| serde_json::from_str::<SyncResponse>(&format!("{{{base}{extra}}}")).unwrap().announcement;
        assert_eq!(parse(""), None);
        assert_eq!(parse(r#","announcement":null"#), Some(None));
        assert!(matches!(parse(r#","announcement":{"id":"a","text":"t","link":null,"linkText":null,"tone":"info"}"#), Some(Some(_))));
    }
}
