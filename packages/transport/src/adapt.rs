//! How many bits the picture may use, from what the screens report.
//!
//! Additive increase, multiplicative decrease: back off quickly when packets
//! go missing or the round trip climbs, creep back up when it's calm. Several
//! screens can share one encoder, so the slowest of them decides.

use deskspan_protocol::Telemetry;
use std::collections::HashMap;
use std::time::{Duration, Instant};

/// Never below this share of the wanted bitrate, or this many bits.
const FLOOR: f64 = 0.15;
const FLOOR_BPS: f64 = 1_000_000.0;
/// More than this many packets lost in a second is trouble.
const LOST: u64 = 5;
/// A screen that stops reporting stops counting.
const STALE: Duration = Duration::from_secs(5);

struct Screen {
    /// Share of the wanted bitrate, 0..=1.
    share: f64,
    lost: u64,
    /// The best round trip seen: what this road can do when it's idle.
    best_rtt: f64,
    seen: Instant,
}

#[derive(Default)]
pub struct Adapt {
    screens: HashMap<u64, Screen>,
}

impl Adapt {
    /// One report (about once a second) from a screen.
    pub fn report(&mut self, session: u64, t: &Telemetry, now: Instant) {
        let s = self.screens.entry(session).or_insert(Screen {
            share: 1.0,
            lost: t.lost.unwrap_or(0),
            best_rtt: f64::INFINITY,
            seen: now,
        });
        s.seen = now;
        let lost = t.lost.unwrap_or(s.lost);
        // Totals start again when the picture does.
        let new_lost = lost.saturating_sub(s.lost);
        s.lost = lost;
        let mut slow = false;
        if let Some(rtt) = t.rtt_ms {
            s.best_rtt = s.best_rtt.min(rtt);
            slow = rtt > s.best_rtt * 3.0 + 30.0;
        }
        s.share = if new_lost > LOST || slow {
            s.share * 0.75
        } else {
            s.share + 0.05
        }
        .clamp(FLOOR, 1.0);
    }

    pub fn left(&mut self, session: u64) {
        self.screens.remove(&session);
    }

    /// The bitrate to encode at now.
    pub fn target(&mut self, wanted: u32, now: Instant) -> u32 {
        self.screens
            .retain(|_, s| now.saturating_duration_since(s.seen) < STALE);
        let share = self.screens.values().map(|s| s.share).fold(1.0, f64::min);
        let wanted = f64::from(wanted);
        (wanted * share).max(FLOOR_BPS.min(wanted)) as u32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(rtt: f64, lost: u64) -> Telemetry {
        Telemetry {
            rtt_ms: Some(rtt),
            lost: Some(lost),
            ..Telemetry::default()
        }
    }
    const WANTED: u32 = 8_000_000;

    #[test]
    fn backs_off_on_loss_and_recovers() {
        let (mut a, now) = (Adapt::default(), Instant::now());
        a.report(1, &t(4.0, 100), now);
        assert_eq!(a.target(WANTED, now), WANTED, "old losses don't count");
        a.report(1, &t(4.0, 140), now);
        assert_eq!(a.target(WANTED, now), 6_000_000);
        for _ in 0..6 {
            a.report(1, &t(4.0, 140), now);
        }
        assert_eq!(a.target(WANTED, now), WANTED);
    }

    #[test]
    fn a_growing_round_trip_counts_but_a_slow_road_alone_does_not() {
        let (mut a, now) = (Adapt::default(), Instant::now());
        a.report(1, &t(60.0, 0), now);
        a.report(1, &t(70.0, 0), now);
        assert_eq!(a.target(WANTED, now), WANTED);
        a.report(1, &t(400.0, 0), now);
        assert!(a.target(WANTED, now) < WANTED);
    }

    #[test]
    fn the_slowest_screen_decides_until_it_leaves() {
        let (mut a, now) = (Adapt::default(), Instant::now());
        a.report(1, &t(4.0, 0), now);
        for i in 0..40 {
            a.report(2, &t(4.0, i * 50), now);
        }
        assert_eq!(a.target(WANTED, now), 1_200_000);
        a.left(2);
        assert_eq!(a.target(WANTED, now), WANTED);
        for i in 0..9 {
            a.report(3, &t(4.0, i * 50), now);
        }
        assert_eq!(a.target(WANTED, now + STALE), WANTED, "went quiet");
    }

    #[test]
    fn a_restarted_counter_is_not_a_loss() {
        let (mut a, now) = (Adapt::default(), Instant::now());
        a.report(1, &t(4.0, 900), now);
        a.report(1, &t(4.0, 0), now);
        assert_eq!(a.target(WANTED, now), WANTED);
    }
}
