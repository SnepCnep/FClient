//! Measures play time per server. A pure state machine: the app feeds it what it sees (the game process running,
//! a join), with the time, and gets back what happened. Nothing here touches the network: finished sessions go to
//! the outbox and are sent with the next sync that happens anyway.

use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// A join clicked while FiveM is closed counts if the game starts within this time.
pub const JOIN_WINDOW: Duration = Duration::minutes(10);
/// Shorter sessions (a crash at the loading screen) aren't kept.
pub const MIN_SESSION: Duration = Duration::seconds(30);
/// No tick for this long while the game "ran" = the PC slept: the session ends where the ticks stopped.
pub const GAP: Duration = Duration::minutes(2);

/// A stretch of play, as sent to the backend.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Session {
    pub id: Uuid,
    pub server_id: Option<Uuid>,
    pub started_at: DateTime<Utc>,
    pub ended_at: DateTime<Utc>,
}

impl Session {
    pub fn duration(&self) -> Duration {
        self.ended_at - self.started_at
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// The game started: a session is running (server may still be unknown).
    Started { server_id: Option<Uuid> },
    /// The running session now knows its server (joined soon after the game started).
    ServerKnown { server_id: Uuid },
    /// A session ended and is long enough to keep.
    Finished(Session),
    /// A session ended too short to keep.
    Discarded,
}

#[derive(Debug, Default)]
pub struct Tracker {
    current: Option<Session>,
    pending_join: Option<(Uuid, DateTime<Utc>)>,
}

impl Tracker {
    /// Continues a session saved before a crash or restart, if the game still runs and it's recent.
    pub fn resume(checkpoint: Option<Session>, game_running: bool, now: DateTime<Utc>) -> (Self, Vec<Event>) {
        match checkpoint {
            Some(s) if game_running && now - s.ended_at < GAP => (Self { current: Some(s), pending_join: None }, vec![]),
            Some(s) => (Self::default(), vec![keep_or_discard(s)]),
            None => (Self::default(), vec![]),
        }
    }

    /// The session in progress (its `ended_at` is the last time the game was seen).
    pub fn current(&self) -> Option<&Session> {
        self.current.as_ref()
    }

    /// Call every few seconds with whether the game runs and whether tracking is on.
    pub fn tick(&mut self, now: DateTime<Utc>, game_running: bool, enabled: bool) -> Vec<Event> {
        let mut events = Vec::new();
        if let Some(current) = &self.current {
            if !enabled || !game_running || now - current.ended_at > GAP {
                events.extend(self.end());
            }
        }
        if !enabled || !game_running {
            return events;
        }
        match &mut self.current {
            Some(current) => current.ended_at = now,
            None => {
                let server_id = self.pending_join.take().filter(|(_, at)| now - *at < JOIN_WINDOW).map(|(id, _)| id);
                events.extend(self.start(server_id, now));
            }
        }
        events
    }

    /// FClient is about to join `server_id`. While the game is closed it counts once the game starts.
    pub fn expect_join(&mut self, server_id: Uuid, now: DateTime<Utc>) -> Vec<Event> {
        if self.current.is_some() {
            self.joined(server_id, now)
        } else {
            self.pending_join = Some((server_id, now));
            vec![]
        }
    }

    /// The player is on `server_id` now (seen in FiveM's history, or a join through FClient).
    pub fn joined(&mut self, server_id: Uuid, now: DateTime<Utc>) -> Vec<Event> {
        let Some(current) = &mut self.current else { return vec![] };
        if current.server_id == Some(server_id) {
            return vec![];
        }
        if current.server_id.is_none() && current.duration() < JOIN_WINDOW {
            // The game only just started (main menu, loading): it all counts for this server.
            current.server_id = Some(server_id);
            return vec![Event::ServerKnown { server_id }];
        }
        let mut events = self.end();
        events.extend(self.start(Some(server_id), now));
        events
    }

    /// Ends the running session (sign-out, quit).
    pub fn stop(&mut self) -> Vec<Event> {
        self.end()
    }

    fn start(&mut self, server_id: Option<Uuid>, now: DateTime<Utc>) -> Vec<Event> {
        self.current = Some(Session { id: Uuid::new_v4(), server_id, started_at: now, ended_at: now });
        vec![Event::Started { server_id }]
    }

    fn end(&mut self) -> Vec<Event> {
        self.current.take().map(keep_or_discard).into_iter().collect()
    }
}

fn keep_or_discard(session: Session) -> Event {
    if session.duration() >= MIN_SESSION { Event::Finished(session) } else { Event::Discarded }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(seconds: i64) -> DateTime<Utc> {
        DateTime::from_timestamp(1_800_000_000 + seconds, 0).unwrap()
    }

    fn finished(events: &[Event]) -> Vec<&Session> {
        events.iter().filter_map(|e| if let Event::Finished(s) = e { Some(s) } else { None }).collect()
    }

    #[test]
    fn a_session_runs_while_the_game_runs() {
        let mut tracker = Tracker::default();
        assert_eq!(tracker.tick(t(0), true, true), vec![Event::Started { server_id: None }]);
        for s in (5..=600).step_by(5) {
            assert!(tracker.tick(t(s), true, true).is_empty());
        }
        let events = tracker.tick(t(605), false, true);
        let done = finished(&events);
        assert_eq!(done.len(), 1);
        assert_eq!(done[0].duration(), Duration::seconds(600));
        assert!(tracker.current().is_none());
    }

    #[test]
    fn short_sessions_are_dropped() {
        let mut tracker = Tracker::default();
        tracker.tick(t(0), true, true);
        tracker.tick(t(10), true, true);
        assert_eq!(tracker.tick(t(15), false, true), vec![Event::Discarded]);
    }

    #[test]
    fn a_join_before_the_game_starts_counts_within_the_window() {
        let server = Uuid::new_v4();
        let mut tracker = Tracker::default();
        tracker.expect_join(server, t(0));
        assert_eq!(tracker.tick(t(120), true, true), vec![Event::Started { server_id: Some(server) }]);

        let mut late = Tracker::default();
        late.expect_join(server, t(0));
        assert_eq!(late.tick(t(11 * 60), true, true), vec![Event::Started { server_id: None }]);
    }

    #[test]
    fn joining_soon_after_start_claims_the_whole_session() {
        let server = Uuid::new_v4();
        let mut tracker = Tracker::default();
        tracker.tick(t(0), true, true);
        tracker.tick(t(60), true, true);
        assert_eq!(tracker.joined(server, t(60)), vec![Event::ServerKnown { server_id: server }]);
        assert_eq!(tracker.current().unwrap().started_at, t(0));
    }

    #[test]
    fn switching_servers_splits_the_session() {
        let (a, b) = (Uuid::new_v4(), Uuid::new_v4());
        let mut tracker = Tracker::default();
        tracker.expect_join(a, t(0));
        tracker.tick(t(0), true, true);
        for s in (5..=1200).step_by(5) {
            tracker.tick(t(s), true, true);
        }
        let events = tracker.joined(b, t(1200));
        assert_eq!(finished(&events)[0].server_id, Some(a));
        assert_eq!(events.last(), Some(&Event::Started { server_id: Some(b) }));
        assert!(tracker.joined(b, t(1205)).is_empty());
    }

    #[test]
    fn a_sleeping_pc_does_not_count_as_playtime() {
        let mut tracker = Tracker::default();
        for s in (0..=300).step_by(5) {
            tracker.tick(t(s), true, true);
        }
        // No ticks for 3 hours (sleep), the game is still "running" on wake.
        let events = tracker.tick(t(300 + 3 * 3600), true, true);
        assert_eq!(finished(&events)[0].ended_at, t(300));
        assert!(matches!(events.last(), Some(Event::Started { .. })));
    }

    #[test]
    fn turning_tracking_off_ends_the_session() {
        let mut tracker = Tracker::default();
        tracker.tick(t(0), true, true);
        tracker.tick(t(60), true, true);
        assert_eq!(finished(&tracker.tick(t(65), true, false)).len(), 1);
        assert!(tracker.tick(t(70), true, false).is_empty());
    }

    #[test]
    fn resumes_after_a_restart_or_finishes_the_leftover() {
        let checkpoint = Session { id: Uuid::new_v4(), server_id: None, started_at: t(0), ended_at: t(600) };
        let (tracker, events) = Tracker::resume(Some(checkpoint.clone()), true, t(630));
        assert!(events.is_empty());
        assert_eq!(tracker.current(), Some(&checkpoint));

        let (tracker, events) = Tracker::resume(Some(checkpoint.clone()), false, t(630));
        assert_eq!(events, vec![Event::Finished(checkpoint)]);
        assert!(tracker.current().is_none());
    }
}
