//! Going cold (design §8.7e, T4). An agent's prompt cache lives for a while
//! after its last request; one left waiting past that has its whole context
//! written again, at the write price, on the next request. On the founder's
//! sessions those writes were 12.3 % of all spending (E17, 2026-12-27, 8
//! sessions). So the strip puts the waiting agents first, the one that goes
//! cold soonest leading, each with the minutes it has left.
//!
//! What fwterm can see is the program's own status (OSC 7501, `status.rs`).
//! A program that stops working (to wait for permission, an answer or the
//! next message, or because it finished or failed) makes no more requests,
//! so its clock starts then. Starting work stops it. A program never seen
//! working has made no request fwterm knows of, and gets no clock. How long
//! a cache lives depends on how the agent is paid for (Claude Code: an hour
//! on a subscription, five minutes on an API key; see prior-art), so it is a
//! setting, `cache_minutes`.
//!
//! Not seen: a single command that runs past the lifetime while the program
//! reports `working` also lets the cache go cold.

use crate::status::State;
use std::time::{Duration, Instant};

/// `cache_minutes` when the settings file says nothing: an hour, the main
/// conversation's lifetime on a Claude Code subscription.
pub const DEFAULT_MINUTES: u64 = 60;
/// The longest lifetime the setting accepts: a day.
pub const MAX_MINUTES: u64 = 24 * 60;

/// One pane's clock: whether its program was last seen working, and when
/// it stopped.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Warmth {
    working: bool,
    since: Option<Instant>,
}

impl Warmth {
    /// The pane's status became `state` at `now`; `None` when it shows none
    /// (cleared, the program left, its host died), which ends the clock.
    pub fn on(&mut self, state: Option<State>, now: Instant) {
        match state {
            Some(State::Working) => {
                self.working = true;
                self.since = None;
            }
            Some(_) => {
                if self.working {
                    self.since = Some(now);
                }
                self.working = false;
            }
            None => *self = Warmth::default(),
        }
    }

    /// Whether it waits on the human now: it stopped working and its
    /// status has not ended (T5 counts this time, warm or cold).
    pub fn waiting(&self) -> bool {
        self.since.is_some()
    }

    /// How long it has before it goes cold, while it waits and is still
    /// warm; `None` while it works, once it is cold, and with no clock.
    pub fn left(&self, now: Instant, life: Duration) -> Option<Duration> {
        let cold = self.since? + life;
        cold.checked_duration_since(now).filter(|d| !d.is_zero())
    }
}

/// The panes that wait with a warm cache, soonest cold first (equals by
/// pane number), as `(pane, time left)`. A zero `life` is `cache_minutes =
/// off`: none.
pub fn order(
    panes: impl IntoIterator<Item = (usize, Warmth)>,
    now: Instant,
    life: Duration,
) -> Vec<(usize, Duration)> {
    if life.is_zero() {
        return Vec::new();
    }
    let mut warm: Vec<(usize, Duration)> = panes
        .into_iter()
        .filter_map(|(pane, w)| Some((pane, w.left(now, life)?)))
        .collect();
    warm.sort_by_key(|&(pane, left)| (left, pane));
    warm
}

/// Time left as the strip shows it: whole minutes, rounded down so it never
/// promises more than there is, and `<1m` for the last one.
pub fn minutes(left: Duration) -> String {
    match left.as_secs() / 60 {
        0 => "<1m".into(),
        m => format!("{m}m"),
    }
}

/// The lifetime from the settings file's `cache_minutes`.
pub fn life(minutes: Option<u64>) -> Duration {
    Duration::from_secs(minutes.unwrap_or(DEFAULT_MINUTES) * 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIN: Duration = Duration::from_secs(60);

    /// Replays `(minute, pane, state)` reports, in order, into one clock
    /// per pane, as the window does when a pane's status changes.
    fn replay(events: &[(u64, usize, Option<State>)], panes: usize) -> (Instant, Vec<Warmth>) {
        let t0 = Instant::now();
        let mut w = vec![Warmth::default(); panes + 1];
        for &(m, pane, state) in events {
            w[pane].on(state, t0 + MIN * m as u32);
        }
        (t0, w)
    }

    fn at(w: &[Warmth]) -> impl Iterator<Item = (usize, Warmth)> + '_ {
        w.iter().copied().enumerate().skip(1)
    }

    #[test]
    fn the_waiting_agent_that_goes_cold_first_leads() {
        use State::*;
        let (t0, w) = replay(
            &[
                (0, 1, Some(Working)),
                (0, 2, Some(Working)),
                (0, 3, Some(Working)),
                (0, 4, Some(Idle)), // never seen working: no request known
                (2, 2, Some(Blocked)),
                (5, 1, Some(Done)),
                (6, 3, Some(Blocked)),
                (7, 3, Some(Working)), // answered: working again
                (8, 2, Some(Done)),    // still waiting: the clock runs on
                (9, 5, Some(Working)),
                (10, 5, Some(Error)),
            ],
            5,
        );
        let now = t0 + MIN * 12;
        let warm = order(at(&w), now, MIN * 60);
        assert_eq!(
            warm,
            [(2, MIN * 50), (1, MIN * 53), (5, MIN * 58)],
            "pane 2 waited longest; 3 works; 4 was never working"
        );
        // Five-minute caches: panes 2 and 1 are cold already; 5 has three
        // minutes.
        assert_eq!(order(at(&w), now, MIN * 5), [(5, MIN * 3)]);
        assert_eq!(order(at(&w), now, Duration::ZERO), [], "off");
    }

    #[test]
    fn equals_go_by_pane_and_a_status_gone_ends_the_clock() {
        use State::*;
        let (t0, w) = replay(
            &[
                (0, 2, Some(Working)),
                (0, 1, Some(Working)),
                (1, 2, Some(Done)),
                (1, 1, Some(Done)),
                (0, 3, Some(Working)),
                (1, 3, Some(Done)),
                (2, 3, None),
                (3, 3, Some(Idle)),
            ],
            3,
        );
        assert_eq!(
            order(at(&w), t0 + MIN * 2, MIN * 5),
            [(1, MIN * 4), (2, MIN * 4)]
        );
    }

    #[test]
    fn minutes_round_down_and_the_last_one_says_so() {
        assert_eq!(minutes(Duration::from_secs(59)), "<1m");
        assert_eq!(minutes(Duration::from_secs(60)), "1m");
        assert_eq!(minutes(Duration::from_secs(299)), "4m");
        assert_eq!(life(None), MIN * 60);
        assert_eq!(life(Some(5)), MIN * 5);
    }
}
