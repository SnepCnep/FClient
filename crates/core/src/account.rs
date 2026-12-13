//! What the app keeps per signed-in account: a copy of the account's data (from the last sync) and the outbox of
//! changes the backend hasn't confirmed yet. Saved to disk, so nothing is lost when the app or PC stops.

use crate::playtime::Session;
use crate::protocol::{
    Announcement, FriendList, Have, Me, PresenceServer, Rejection, RecentSession, ServerDoc, SessionOut, SyncResponse,
    Timing, Total,
};
use chrono::{DateTime, Local, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::{BTreeMap, HashMap};
use uuid::Uuid;

/// At most this many sessions per sync (the backend accepts 200).
pub const SESSIONS_PER_SYNC: usize = 100;
/// At most this many servers per sync (the backend accepts 100).
pub const SERVERS_PER_SYNC: usize = 100;
/// Playtime used without an account that's brought into an account: the backend refuses sessions older than 90 days.
pub const OFFLINE_SESSION_DAYS: i64 = 89;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct AccountData {
    pub me: Option<Me>,
    pub rev: Option<i64>,
    pub servers: Vec<ServerDoc>,
    /// The synced settings (see `Settings::synced`).
    pub settings: Map<String, Value>,
    pub playtime: crate::protocol::Playtime,
    pub friends: FriendList,
    pub friends_hash: Option<String>,
    pub announcement: Option<Announcement>,
    pub timing: Timing,
    pub outbox: Outbox,
    /// After the next successful sync (when the account's own servers are known), bring in what was used without an
    /// account on this PC. Kept on disk, so it survives a restart before that sync.
    pub bring_offline: bool,
}

/// What [`AccountData::merge_offline`] brought in.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Merged {
    /// Servers the account didn't have yet.
    pub servers: usize,
    pub sessions: usize,
    /// Sessions older than the backend takes (they stay in the offline file's backup).
    pub too_old: usize,
    pub settings: bool,
}

/// Changes waiting for the backend. Each change has a generation number, so an edit made while a sync was in flight
/// isn't forgotten when that sync's acknowledgement arrives.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Outbox {
    /// Finished sessions not acknowledged yet.
    pub sessions: Vec<Session>,
    /// The running session, saved every 30 s (crash safety) and sent along with syncs that happen anyway.
    pub open: Option<Session>,
    /// Changed servers: id → generation.
    pub servers: BTreeMap<Uuid, u64>,
    /// Settings changed at this generation.
    pub settings: Option<u64>,
    pub generation: u64,
}

/// What one request carried, to match the acknowledgement against.
#[derive(Debug, Clone, Default)]
pub struct Sent {
    pub servers: HashMap<Uuid, u64>,
    pub settings: Option<u64>,
}

/// The parts of a sync request that come from the account's data.
#[derive(Debug, Clone)]
pub struct Payload {
    pub have: Have,
    pub sessions: Vec<SessionOut>,
    pub servers: Vec<ServerDoc>,
    pub settings: Option<Map<String, Value>>,
    pub sent: Sent,
}

impl AccountData {
    // ---------- local changes ----------

    fn next_generation(&mut self) -> u64 {
        self.outbox.generation += 1;
        self.outbox.generation
    }

    /// Adds or replaces a saved server and queues it.
    pub fn put_server(&mut self, server: ServerDoc) {
        let generation = self.next_generation();
        self.outbox.servers.insert(server.id, generation);
        match self.servers.iter_mut().find(|s| s.id == server.id) {
            Some(existing) => *existing = server,
            None => self.servers.push(server),
        }
    }

    pub fn server(&self, id: Uuid) -> Option<&ServerDoc> {
        self.servers.iter().find(|s| s.id == id)
    }

    /// The saved server for an address (also through its connect endpoints), removed ones included.
    pub fn server_by_address(&self, address: &str) -> Option<&ServerDoc> {
        self.servers.iter().find(|s| crate::address::matches(&s.address, s.endpoints.as_deref(), address))
    }

    pub fn set_settings(&mut self, settings: Map<String, Value>) {
        let generation = self.next_generation();
        self.outbox.settings = Some(generation);
        self.settings = settings;
    }

    pub fn finish_session(&mut self, session: Session) {
        if self.outbox.open.as_ref().is_some_and(|o| o.id == session.id) {
            self.outbox.open = None;
        }
        self.outbox.sessions.retain(|s| s.id != session.id);
        self.outbox.sessions.push(session);
    }

    pub fn checkpoint(&mut self, open: Option<Session>) {
        self.outbox.open = open;
    }

    pub fn has_unsent(&self) -> bool {
        !self.outbox.sessions.is_empty() || !self.outbox.servers.is_empty() || self.outbox.settings.is_some()
    }

    // ---------- sync ----------

    /// What to send now. The running session rides along (marked open).
    pub fn payload(&self) -> Payload {
        let mut sessions: Vec<SessionOut> = self
            .outbox
            .sessions
            .iter()
            .take(SESSIONS_PER_SYNC)
            .map(|s| SessionOut { session: s.clone(), open: false })
            .collect();
        if let Some(open) = &self.outbox.open {
            if open.duration() >= crate::playtime::MIN_SESSION {
                sessions.push(SessionOut { session: open.clone(), open: true });
            }
        }
        let dirty: Vec<(Uuid, u64)> = self.outbox.servers.iter().take(SERVERS_PER_SYNC).map(|(id, g)| (*id, *g)).collect();
        let servers = dirty.iter().filter_map(|(id, _)| self.server(*id).cloned()).collect();
        Payload {
            have: Have {
                rev: self.rev,
                friends: self.friends_hash.clone(),
                announcement: self.announcement.as_ref().map(|a| a.id.clone()),
            },
            sessions,
            servers,
            settings: self.outbox.settings.map(|_| self.settings.clone()),
            sent: Sent { servers: dirty.into_iter().collect(), settings: self.outbox.settings },
        }
    }

    /// Applies a successful response: clears what was acknowledged or rejected, takes the backend's data where
    /// nothing local is pending. Returns the rejections, for the log.
    pub fn apply(&mut self, sent: &Sent, response: SyncResponse) -> Vec<Rejection> {
        let SyncResponse { rev, me, ack, rejected, data, friends, announcement, timing } = response;
        let dropped = |kind: &str| -> Vec<Uuid> {
            rejected.iter().filter(|r| r.kind == kind).filter_map(|r| r.id.as_deref()?.parse().ok()).collect()
        };

        let done: Vec<Uuid> = ack.sessions.iter().copied().chain(dropped("session")).collect();
        self.outbox.sessions.retain(|s| !done.contains(&s.id));

        for id in ack.servers.iter().chain(dropped("server").iter()) {
            if self.outbox.servers.get(id) == sent.servers.get(id) {
                self.outbox.servers.remove(id);
            }
        }
        let settings_done = ack.settings || rejected.iter().any(|r| r.kind == "settings");
        if settings_done && self.outbox.settings == sent.settings {
            self.outbox.settings = None;
        }

        if let Some(data) = data {
            // Servers: the backend's list, with local changes it hasn't confirmed on top.
            let local: Vec<ServerDoc> =
                self.servers.iter().filter(|s| self.outbox.servers.contains_key(&s.id)).cloned().collect();
            self.servers = data.servers;
            for server in local {
                match self.servers.iter_mut().find(|s| s.id == server.id) {
                    Some(existing) => *existing = server,
                    None => self.servers.push(server),
                }
            }
            if self.outbox.settings.is_none() {
                self.settings = data.settings;
            }
            self.playtime = data.playtime;
        }
        if let Some(section) = friends {
            self.friends = section.list;
            self.friends_hash = Some(section.hash);
        }
        if let Some(announcement) = announcement {
            self.announcement = announcement;
        }
        self.rev = Some(rev);
        self.me = Some(me);
        self.timing = timing;
        rejected
    }

    // ---------- used without an account ----------

    /// Something worth bringing into an account: servers or playtime.
    pub fn has_offline_data(&self) -> bool {
        self.servers.iter().any(|s| !s.removed) || !self.outbox.sessions.is_empty() || self.outbox.open.is_some()
    }

    /// Adds what was used without an account to this account's outbox, so the next syncs upload it. A server the
    /// account already has (same address) isn't added twice: its playtime goes to the account's copy. The offline
    /// settings are taken only when the account has none of its own yet.
    pub fn merge_offline(&mut self, offline: &AccountData, now: DateTime<Utc>) -> Merged {
        let mut merged = Merged::default();
        let mut ids: HashMap<Uuid, Uuid> = HashMap::new();
        for server in &offline.servers {
            match self.server_by_address(&server.address).cloned() {
                Some(existing) => {
                    ids.insert(server.id, existing.id);
                    if existing.removed && !server.removed {
                        self.put_server(ServerDoc { removed: false, ..existing });
                    }
                }
                None => {
                    ids.insert(server.id, server.id);
                    self.put_server(server.clone());
                    merged.servers += usize::from(!server.removed);
                }
            }
        }
        let oldest = now - chrono::Duration::days(OFFLINE_SESSION_DAYS);
        for session in offline.outbox.sessions.iter().chain(offline.outbox.open.iter()) {
            if session.started_at < oldest {
                merged.too_old += 1;
                continue;
            }
            let server_id = session.server_id.map(|id| ids.get(&id).copied().unwrap_or(id));
            self.finish_session(Session { server_id, ..session.clone() });
            merged.sessions += 1;
        }
        if self.settings.is_empty() && self.outbox.settings.is_none() && !offline.settings.is_empty() {
            self.set_settings(offline.settings.clone());
            merged.settings = true;
        }
        merged
    }

    // ---------- what the UI shows ----------

    /// Backend totals plus what this PC hasn't sent yet (and the running session), without counting anything twice.
    pub fn playtime_view(&self, today: NaiveDate) -> PlaytimeView {
        let mut totals: HashMap<Option<Uuid>, Total> =
            self.playtime.totals.iter().map(|t| (t.server_id, t.clone())).collect();
        let mut recent: Vec<RecentSession> = self.playtime.recent.clone();

        let local = self.outbox.sessions.iter().chain(self.outbox.open.iter());
        for session in local {
            let known = recent.iter().position(|r| r.id == session.id);
            let (seconds, new) = match known {
                Some(i) => {
                    let before = recent[i].ended_at - recent[i].started_at;
                    recent[i].ended_at = session.ended_at;
                    ((session.duration() - before).num_seconds(), false)
                }
                None => {
                    recent.push(RecentSession {
                        id: session.id,
                        server_id: session.server_id,
                        started_at: session.started_at,
                        ended_at: session.ended_at,
                    });
                    (session.duration().num_seconds(), true)
                }
            };
            let total = totals.entry(session.server_id).or_insert(Total {
                server_id: session.server_id,
                seconds: 0,
                sessions: 0,
                last_played_at: None,
            });
            total.seconds += seconds;
            total.sessions += i64::from(new);
            total.last_played_at = total.last_played_at.max(Some(session.ended_at));
        }

        // The last 14 local days, oldest first; a session counts on the day it started.
        let mut days: Vec<DayTotal> =
            (0..14).rev().map(|ago| DayTotal { day: today - chrono::Days::new(ago), seconds: 0 }).collect();
        for s in &recent {
            let day = s.started_at.with_timezone(&Local).date_naive();
            if let Some(d) = days.iter_mut().find(|d| d.day == day) {
                d.seconds += (s.ended_at - s.started_at).num_seconds();
            }
        }

        let mut totals: Vec<Total> = totals.into_values().collect();
        totals.sort_by_key(|t| std::cmp::Reverse(t.seconds));
        PlaytimeView { totals, days }
    }

    /// The presence to send: what FiveM is doing, filtered by the user's privacy settings.
    pub fn presence_server(&self, server_id: Option<Uuid>) -> Option<PresenceServer> {
        let share = self.settings.get("shareActivity").and_then(Value::as_bool).unwrap_or(true);
        let server = self.server(server_id?)?;
        share.then(|| PresenceServer { name: server.name.clone(), address: server.address.clone() })
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DayTotal {
    pub day: NaiveDate,
    pub seconds: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlaytimeView {
    /// Per server (None = unknown server), most played first.
    pub totals: Vec<Total>,
    /// The last 14 days, oldest first.
    pub days: Vec<DayTotal>,
}

/// A new server document for an address the user added (or FiveM's history showed).
pub fn new_server(address: &str, name: Option<&str>, auto_added: bool, now: DateTime<Utc>) -> Option<ServerDoc> {
    let n = crate::address::normalize(address)?;
    let name = name.map(str::trim).filter(|n| !n.is_empty()).map(str::to_string);
    Some(ServerDoc {
        id: Uuid::new_v4(),
        name: name.unwrap_or_else(|| crate::address::default_name(&n.address)),
        address: n.address,
        is_pinned: false,
        auto_added,
        removed: false,
        added_at: now,
        endpoints: None,
        edition: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::{Ack, Data, Playtime};
    use chrono::Duration;

    fn t(minutes: i64) -> DateTime<Utc> {
        DateTime::from_timestamp(1_800_000_000, 0).unwrap() + Duration::minutes(minutes)
    }

    fn me() -> Me {
        Me { id: "u".into(), username: "alice".into(), role: "user".into(), friend_key: "ABCD-EFGH".into(), avatar_version: None }
    }

    fn response(ack: Ack, data: Option<Data>) -> SyncResponse {
        SyncResponse {
            rev: 7,
            me: me(),
            ack,
            rejected: vec![],
            data,
            friends: None,
            announcement: None,
            timing: Timing::default(),
        }
    }

    fn session(server_id: Option<Uuid>, from: i64, to: i64) -> Session {
        Session { id: Uuid::new_v4(), server_id, started_at: t(from), ended_at: t(to) }
    }

    #[test]
    fn acknowledged_changes_leave_the_outbox() {
        let mut account = AccountData::default();
        let server = new_server("abc123", Some("Example RP"), false, t(0)).unwrap();
        account.put_server(server.clone());
        let finished = session(Some(server.id), 0, 60);
        account.finish_session(finished.clone());
        account.checkpoint(Some(session(None, 61, 90)));

        let payload = account.payload();
        assert_eq!(payload.servers, vec![server.clone()]);
        assert_eq!(payload.sessions.len(), 2);
        assert!(payload.sessions[1].open);

        let ack = Ack { sessions: vec![finished.id], servers: vec![server.id], settings: false };
        account.apply(&payload.sent, response(ack, None));
        assert!(!account.has_unsent());
        assert!(account.outbox.open.is_some(), "the running session stays until it ends");
        assert_eq!(account.rev, Some(7));
    }

    #[test]
    fn an_edit_during_a_sync_is_not_lost() {
        let mut account = AccountData::default();
        let mut server = new_server("abc123", None, false, t(0)).unwrap();
        account.put_server(server.clone());
        let payload = account.payload();

        server.is_pinned = true; // while the request is in flight
        account.put_server(server.clone());
        let ack = Ack { sessions: vec![], servers: vec![server.id], settings: false };
        let stale = Data { servers: vec![ServerDoc { is_pinned: false, ..server.clone() }], settings: Map::new(), playtime: Playtime::default() };
        account.apply(&payload.sent, response(ack, Some(stale)));

        assert!(account.outbox.servers.contains_key(&server.id));
        assert!(account.server(server.id).unwrap().is_pinned, "the local edit wins until it's confirmed");
    }

    #[test]
    fn unsent_settings_are_kept_over_the_backends_copy() {
        let mut account = AccountData::default();
        let mut mine = Map::new();
        mine.insert("theme".into(), "light".into());
        account.set_settings(mine.clone());
        let mut theirs = Map::new();
        theirs.insert("theme".into(), "dark".into());
        let data = Data { servers: vec![], settings: theirs, playtime: Playtime::default() };
        account.apply(&Sent::default(), response(Ack::default(), Some(data)));
        assert_eq!(account.settings, mine);
        assert!(account.outbox.settings.is_some());
    }

    #[test]
    fn the_view_counts_local_sessions_once() {
        let server = Uuid::new_v4();
        let mut account = AccountData::default();
        let uploaded = session(Some(server), 0, 30);
        account.playtime = Playtime {
            totals: vec![Total { server_id: Some(server), seconds: 1800, sessions: 1, last_played_at: Some(t(30)) }],
            recent: vec![RecentSession { id: uploaded.id, server_id: Some(server), started_at: t(0), ended_at: t(30) }],
        };
        // The same session, now longer (still running), and one the backend hasn't seen.
        account.checkpoint(Some(Session { ended_at: t(50), ..uploaded.clone() }));
        account.finish_session(session(Some(server), 60, 70));

        let today = t(0).with_timezone(&Local).date_naive();
        let view = account.playtime_view(today);
        assert_eq!(view.totals, vec![Total { server_id: Some(server), seconds: 3600, sessions: 2, last_played_at: Some(t(70)) }]);
        assert_eq!(view.days.len(), 14);
        assert_eq!(view.days.iter().map(|d| d.seconds).sum::<i64>(), 3600);
    }

    #[test]
    fn offline_use_is_brought_into_an_account_once_per_server() {
        let now = t(0) + Duration::days(200);
        let mut offline = AccountData::default();
        let shared = new_server("abc123", Some("Example RP"), false, t(0)).unwrap();
        let fresh = new_server("xyz789", Some("New RP"), false, t(0)).unwrap();
        offline.put_server(shared.clone());
        offline.put_server(fresh.clone());
        let recent = Session { id: Uuid::new_v4(), server_id: Some(shared.id), started_at: now - Duration::days(3), ended_at: now - Duration::days(3) + Duration::hours(2) };
        let on_fresh = Session { id: Uuid::new_v4(), server_id: Some(fresh.id), started_at: now - Duration::days(1), ended_at: now - Duration::days(1) + Duration::hours(1) };
        let ancient = Session { id: Uuid::new_v4(), server_id: Some(shared.id), started_at: now - Duration::days(120), ended_at: now - Duration::days(120) + Duration::hours(1) };
        for s in [&recent, &on_fresh, &ancient] {
            offline.finish_session(s.clone());
        }
        let mut theme = Map::new();
        theme.insert("theme".into(), "light".into());
        offline.set_settings(theme.clone());
        assert!(offline.has_offline_data());

        // The account already saved the same server (its own id) and has settings of its own.
        let mut account = AccountData::default();
        let mine = new_server("abc123", Some("Example RP"), false, t(0)).unwrap();
        account.servers.push(mine.clone());
        let mut dark = Map::new();
        dark.insert("theme".into(), "dark".into());
        account.settings = dark.clone();

        let merged = account.merge_offline(&offline, now);
        assert_eq!(merged, Merged { servers: 1, sessions: 2, too_old: 1, settings: false });
        assert_eq!(account.servers.len(), 2, "the shared server has no second copy");
        let sent: Vec<_> = account.outbox.sessions.iter().map(|s| (s.id, s.server_id)).collect();
        assert_eq!(sent, vec![(recent.id, Some(mine.id)), (on_fresh.id, Some(fresh.id))]);
        assert!(account.outbox.servers.contains_key(&fresh.id));
        assert_eq!(account.settings, dark, "the account's own settings win");

        // A brand-new account takes the offline settings.
        let mut new_account = AccountData::default();
        assert!(new_account.merge_offline(&offline, now).settings);
        assert_eq!(new_account.settings, theme);
        assert!(new_account.outbox.settings.is_some());
        assert!(!AccountData::default().has_offline_data());
    }

    #[test]
    fn presence_respects_share_activity() {
        let mut account = AccountData::default();
        let server = new_server("abc123", Some("Example RP"), false, t(0)).unwrap();
        account.put_server(server.clone());
        assert_eq!(account.presence_server(Some(server.id)).unwrap().name, "Example RP");
        let mut settings = Map::new();
        settings.insert("shareActivity".into(), false.into());
        account.set_settings(settings);
        assert_eq!(account.presence_server(Some(server.id)), None);
    }
}
