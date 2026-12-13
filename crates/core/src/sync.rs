//! When to sync, and what to send. Pure logic (time is passed in), so the request budget in
//! docs/sync-protocol.md is enforced by tests, not by hope.

use crate::protocol::{Reason, Timing};
use std::time::{Duration, Instant};

/// Two syncs are at least this far apart (except `quit`).
pub const MIN_GAP: Duration = Duration::from_secs(5);
/// Opening the window right after a sync doesn't sync again.
pub const OPEN_SKIP: Duration = Duration::from_secs(30);
const GAME_DEBOUNCE: Duration = Duration::from_secs(5);
const CHANGE_DEBOUNCE: Duration = Duration::from_secs(10);
const FIRST_RETRY: Duration = Duration::from_secs(5);
const MAX_RETRY: Duration = Duration::from_secs(600);

#[derive(Debug, Clone, Copy)]
struct Pending {
    due: Instant,
    reason: Reason,
    /// The latest trigger merged into this one (a trigger during a running sync must survive its success).
    triggered: Instant,
}

#[derive(Debug)]
pub struct Scheduler {
    timing: Timing,
    last_sync: Option<Instant>,
    pending: Option<Pending>,
    retry_at: Option<Instant>,
    failures: u32,
    /// The backend asked us to stop (client too old) or we're signed out.
    paused: bool,
}

impl Scheduler {
    pub fn new(timing: Timing) -> Self {
        Self { timing, last_sync: None, pending: None, retry_at: None, failures: 0, paused: false }
    }

    pub fn timing(&self) -> Timing {
        self.timing
    }

    /// Something happened that the backend should hear about.
    pub fn trigger(&mut self, reason: Reason, now: Instant) {
        let debounce = match reason {
            Reason::Game => GAME_DEBOUNCE,
            Reason::Change => CHANGE_DEBOUNCE,
            Reason::Open if self.last_sync.is_some_and(|last| now.duration_since(last) < OPEN_SKIP) => return,
            _ => Duration::ZERO,
        };
        let due = now + debounce;
        self.pending = Some(match self.pending {
            // Quitting goes out now, whatever was waiting (it carries everything anyway).
            _ if reason == Reason::Quit => Pending { due: now, reason, triggered: now },
            Some(p) if p.due <= due => Pending { triggered: now, ..p },
            _ => Pending { due, reason, triggered: now },
        });
    }

    /// When the next sync should run and why. `window_visible` turns on polling for the friend list.
    pub fn next(&self, window_visible: bool) -> Option<(Instant, Reason)> {
        if self.paused {
            return None;
        }
        let mut candidates: Vec<(Instant, Reason)> = Vec::new();
        if let Some(p) = self.pending {
            candidates.push((p.due, p.reason));
        }
        if let Some(last) = self.last_sync {
            candidates.push((last + Duration::from_secs(self.timing.idle_seconds), Reason::Keepalive));
            if window_visible {
                candidates.push((last + Duration::from_secs(self.timing.active_seconds), Reason::Poll));
            }
        }
        let (mut at, reason) = candidates.into_iter().min_by_key(|(at, _)| *at)?;
        if reason != Reason::Quit {
            if let Some(last) = self.last_sync {
                at = at.max(last + MIN_GAP);
            }
            if let Some(retry) = self.retry_at {
                at = at.max(retry);
            }
        }
        Some((at, reason))
    }

    /// The sync that started at `started` went through.
    pub fn succeeded(&mut self, started: Instant, now: Instant, timing: Timing) {
        self.timing = timing;
        self.last_sync = Some(now);
        self.failures = 0;
        self.retry_at = None;
        if self.pending.is_some_and(|p| p.triggered <= started) {
            self.pending = None;
        }
    }

    /// It didn't: try again later (sooner if the server said when).
    pub fn failed(&mut self, now: Instant, retry_after: Option<Duration>) {
        self.failures += 1;
        let backoff = FIRST_RETRY.saturating_mul(1 << (self.failures - 1).min(10)).min(MAX_RETRY);
        self.retry_at = Some(now + retry_after.unwrap_or(backoff));
        if self.pending.is_none() {
            self.pending = Some(Pending { due: now, reason: Reason::Keepalive, triggered: now });
        }
    }

    pub fn set_paused(&mut self, paused: bool) {
        self.paused = paused;
    }

    /// Signed out: forget everything (the next sign-in starts fresh).
    pub fn reset(&mut self) {
        *self = Self::new(self.timing);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn secs(s: u64) -> Duration {
        Duration::from_secs(s)
    }

    fn synced(timing: Timing, now: Instant) -> Scheduler {
        let mut s = Scheduler::new(timing);
        s.trigger(Reason::Start, now);
        s.succeeded(now, now, timing);
        s
    }

    #[test]
    fn the_first_sync_is_the_start_trigger() {
        let now = Instant::now();
        let mut s = Scheduler::new(Timing::default());
        assert_eq!(s.next(false), None);
        s.trigger(Reason::Start, now);
        assert_eq!(s.next(false), Some((now, Reason::Start)));
    }

    #[test]
    fn in_the_tray_only_the_keepalive_runs() {
        let now = Instant::now();
        let s = synced(Timing::default(), now);
        assert_eq!(s.next(false), Some((now + secs(900), Reason::Keepalive)));
        assert_eq!(s.next(true), Some((now + secs(120), Reason::Poll)));
    }

    #[test]
    fn triggers_are_debounced_and_merged() {
        let now = Instant::now();
        let mut s = synced(Timing::default(), now);
        let later = now + secs(60);
        s.trigger(Reason::Change, later);
        s.trigger(Reason::Change, later + secs(3));
        assert_eq!(s.next(false), Some((later + secs(10), Reason::Change)));
        s.trigger(Reason::Game, later + secs(4));
        assert_eq!(s.next(false), Some((later + secs(9), Reason::Game)));
    }

    #[test]
    fn opening_the_window_right_after_a_sync_does_nothing() {
        let now = Instant::now();
        let mut s = synced(Timing::default(), now);
        s.trigger(Reason::Open, now + secs(10));
        assert_eq!(s.next(false).unwrap().1, Reason::Keepalive);
        s.trigger(Reason::Open, now + secs(40));
        assert_eq!(s.next(false), Some((now + secs(40), Reason::Open)));
    }

    #[test]
    fn syncs_keep_a_minimum_gap_except_quit() {
        let now = Instant::now();
        let mut s = synced(Timing::default(), now);
        s.trigger(Reason::Start, now + secs(1));
        assert_eq!(s.next(false), Some((now + MIN_GAP, Reason::Start)));
        s.trigger(Reason::Quit, now + secs(1));
        assert_eq!(s.next(false), Some((now + secs(1), Reason::Quit)));
    }

    #[test]
    fn failures_back_off_and_respect_retry_after() {
        let now = Instant::now();
        let mut s = synced(Timing::default(), now);
        s.trigger(Reason::Game, now + secs(100));
        let t = now + secs(105);
        s.failed(t, None);
        assert_eq!(s.next(false).unwrap().0, t + secs(5));
        s.failed(t, None);
        assert_eq!(s.next(false).unwrap().0, t + secs(10));
        s.failed(t, Some(secs(42)));
        assert_eq!(s.next(false).unwrap().0, t + secs(42));
        for _ in 0..20 {
            s.failed(t, None);
        }
        assert_eq!(s.next(false).unwrap().0, t + MAX_RETRY);
    }

    #[test]
    fn a_trigger_during_a_running_sync_survives_its_success() {
        let now = Instant::now();
        let mut s = synced(Timing::default(), now);
        let started = now + secs(100);
        s.trigger(Reason::Game, now + secs(95));
        s.trigger(Reason::Change, started + secs(1)); // while the request is in flight
        s.succeeded(started, started + secs(2), Timing::default());
        assert!(s.next(false).is_some_and(|(_, r)| r == Reason::Game));
    }

    #[test]
    fn the_backend_sets_the_pace() {
        let now = Instant::now();
        let slow = Timing { active_seconds: 300, idle_seconds: 1800, lease_seconds: 2400 };
        let mut s = synced(Timing::default(), now);
        s.succeeded(now, now, slow);
        assert_eq!(s.next(false), Some((now + secs(1800), Reason::Keepalive)));
    }

    /// The budget from docs/sync-protocol.md: one hour in the tray, playing, with one server switch.
    #[test]
    fn an_hour_of_playing_from_the_tray_costs_a_handful_of_requests() {
        let start = Instant::now();
        let mut s = Scheduler::new(Timing::default());
        s.trigger(Reason::Start, start);
        let mut requests = 0;
        let mut now = start;
        while now < start + secs(3600) {
            if now == start + secs(1200) {
                s.trigger(Reason::Game, now); // switched servers
            }
            if let Some((at, _)) = s.next(false) {
                if at <= now {
                    requests += 1;
                    s.succeeded(now, now, Timing::default());
                }
            }
            now += secs(5);
        }
        assert!(requests <= 6, "{requests} requests in an hour");
    }
}
