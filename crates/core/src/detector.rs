//! Decides whether a change in the hub's USB devices was a button press.
//!
//! The hub always leaves a small "link" device on the computer it is not
//! serving. Pressing the button removes that device and brings up the whole hub
//! about half a second later. Booting, plugging in a cable or powering the hub
//! brings the hub up without that sequence, so those never count.
use std::time::Duration;

/// Which side of the hub this computer is on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Side {
    /// Keyboard, mouse and microphone are on this computer.
    Here,
    /// The hub is connected but serves the other computer.
    Away,
    /// No sign of the hub: unplugged, unpowered, or between two states.
    Absent,
}

/// `Away` must last this long to count. Unplugging a cable while the hub is
/// here can show `Away` for some milliseconds as its devices vanish in turn.
const AWAY_SETTLE: Duration = Duration::from_secs(1);
/// Longest wait between the link device going and the hub arriving (0.46 to 0.59 s seen).
const MAX_GAP: Duration = Duration::from_millis(1500);
/// After a wake from sleep USB devices reconnect on their own; ignore them.
const WAKE_QUIET: Duration = Duration::from_secs(10);

pub struct Detector {
    side: Side,
    since: Duration,
    left_away: Option<Duration>,
    quiet_until: Duration,
}

impl Detector {
    /// The state found at start is only a baseline and never triggers.
    pub fn new(side: Side, now: Duration) -> Self {
        Self {
            side,
            since: now,
            left_away: None,
            quiet_until: Duration::ZERO,
        }
    }

    pub fn side(&self) -> Side {
        self.side
    }

    pub fn woke(&mut self, now: Duration) {
        self.left_away = None;
        self.quiet_until = now + WAKE_QUIET;
    }

    /// Records the current side. True means the button moved the hub here.
    pub fn observe(&mut self, side: Side, now: Duration) -> bool {
        if side == self.side {
            return false;
        }
        if self.side == Side::Away {
            let settled = now.saturating_sub(self.since) >= AWAY_SETTLE;
            self.left_away = settled.then_some(now);
        }
        self.side = side;
        self.since = now;
        if side == Side::Absent {
            return false;
        }
        let left = self.left_away.take();
        side == Side::Here
            && now >= self.quiet_until
            && left.is_some_and(|left| now.saturating_sub(left) <= MAX_GAP)
    }
}

#[cfg(test)]
mod tests {
    use super::Side::*;
    use super::*;

    const NONE: [u64; 0] = [];

    /// Feeds (milliseconds, side) steps and returns the times that triggered.
    fn run(start: Side, steps: &[(u64, Side)]) -> Vec<u64> {
        let mut d = Detector::new(start, Duration::ZERO);
        let hit = |&(ms, s): &(u64, Side)| d.observe(s, Duration::from_millis(ms)).then_some(ms);
        steps.iter().filter_map(hit).collect()
    }

    #[test]
    fn button_press_triggers_on_the_gaining_side_only() {
        // Timings from the PC kernel log.
        assert_eq!(run(Away, &[(9000, Absent), (9459, Here)]), [9459]);
        assert_eq!(run(Here, &[(9000, Absent), (9770, Away)]), NONE);
        assert_eq!(run(Away, &[(9000, Here)]), [9000]);
    }

    #[test]
    fn repeated_presses_each_trigger() {
        let steps = [
            (5000, Absent),
            (5460, Here),
            (9000, Absent),
            (9770, Away),
            (12000, Absent),
            (12460, Here),
        ];
        assert_eq!(run(Away, &steps), [5460, 12460]);
    }

    #[test]
    fn boot_and_power_on_do_not_trigger() {
        assert_eq!(run(Here, &[]), NONE);
        assert_eq!(run(Absent, &[(9000, Here)]), NONE);
        assert_eq!(run(Absent, &[(9000, Away)]), NONE);
    }

    #[test]
    fn replugging_the_cable_does_not_trigger() {
        // Hub here, with the link device briefly outliving the hub.
        assert_eq!(
            run(Here, &[(9000, Away), (9040, Absent), (9900, Here)]),
            NONE
        );
        // Hub away, back to away.
        assert_eq!(run(Away, &[(9000, Absent), (10000, Away)]), NONE);
        // Button pressed while unplugged: the return is too late to count.
        assert_eq!(run(Away, &[(9000, Absent), (15000, Here)]), NONE);
    }

    #[test]
    fn a_gap_is_used_once() {
        assert_eq!(
            run(
                Away,
                &[(9000, Absent), (9400, Away), (9500, Absent), (9900, Here)]
            ),
            NONE
        );
    }

    #[test]
    fn waking_from_sleep_does_not_trigger() {
        let s = Duration::from_secs;
        let mut d = Detector::new(Away, s(0));
        d.woke(s(100));
        assert!(!d.observe(Absent, s(101)));
        assert!(!d.observe(Here, s(102)));
        // Normal presses work again afterwards.
        assert!(!d.observe(Away, s(120)));
        assert!(!d.observe(Absent, s(130)));
        assert!(d.observe(Here, s(131)));
    }

    #[test]
    fn sleep_between_the_two_steps_does_not_trigger() {
        let mut d = Detector::new(Away, Duration::ZERO);
        d.observe(Absent, Duration::from_secs(9));
        d.woke(Duration::from_secs(9));
        assert!(!d.observe(Here, Duration::from_millis(9500)));
    }
}
