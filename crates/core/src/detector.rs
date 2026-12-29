//! Decides whether a change in the hub's USB devices was a button press.
//!
//! The default hub leaves a small "link" device on the computer it is not
//! serving. Pressing the button removes that device and brings up the whole hub
//! about half a second later. Booting, plugging in a cable or powering the hub
//! brings the hub up without that sequence, so those never count.
//!
//! The link device can come too late to be seen, on Windows by seconds. Someone
//! who presses again before that is recognised with the help of the other
//! computer, which tells when the hub has left it.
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
/// Enough once the hub was gone altogether, as it is after a press. On Windows
/// the link device can come seconds late, just before someone presses again.
const RETURNED_SETTLE: Duration = Duration::from_millis(300);
/// A shorter disappearance can happen while the hub's devices reconnect.
const REPLUG_GAP: Duration = Duration::from_secs(1);
/// Longest wait between the link device going and the hub arriving (0.46 to 0.59 s seen).
const MAX_GAP: Duration = Duration::from_millis(1500);
/// After a wake from sleep USB devices reconnect on their own; ignore them.
const WAKE_QUIET: Duration = Duration::from_secs(10);
/// How long before the hub came here it may have left the other computer.
const LEFT_BEFORE: Duration = Duration::from_secs(3);
/// How long after that the other computer's word may still come.
const LEFT_AFTER: Duration = Duration::from_secs(2);

pub struct Detector {
    side: Side,
    since: Duration,
    /// How long `Away` must last this time.
    settle: Duration,
    left_away: Option<Duration>,
    quiet_until: Duration,
    replug_counts: bool,
    replug_since: Option<Duration>,
    /// When the hub came without the sequence of a press.
    unexplained: Option<Duration>,
    /// When the hub last went from here. It cannot have left the other
    /// computer before that and come here since.
    left_here: Option<Duration>,
}

impl Detector {
    /// The state found at start is only a baseline and never triggers.
    pub fn new(side: Side, now: Duration) -> Self {
        Self::with_replug_counts(side, now, false)
    }

    /// For hubs without a link device, allow a return after an observed loss.
    pub fn with_replug_counts(side: Side, now: Duration, replug_counts: bool) -> Self {
        Self {
            side,
            since: now,
            settle: AWAY_SETTLE,
            left_away: None,
            quiet_until: Duration::ZERO,
            replug_counts,
            replug_since: None,
            unexplained: None,
            left_here: None,
        }
    }

    pub fn side(&self) -> Side {
        self.side
    }

    pub fn woke(&mut self, now: Duration) {
        self.left_away = None;
        self.replug_since = None;
        self.unexplained = None;
        self.quiet_until = now + WAKE_QUIET;
    }

    /// Learning may leave half a press behind. Keep only the side and the
    /// wake quiet period when following resumes.
    pub(crate) fn baseline(&mut self, side: Side, now: Duration) {
        if self.side == Side::Here && side != Side::Here {
            self.left_here = Some(now);
        }
        self.side = side;
        self.since = now;
        self.settle = AWAY_SETTLE;
        self.left_away = None;
        self.replug_since = None;
        self.unexplained = None;
    }

    /// Records the current side. True means the button moved the hub here.
    pub fn observe(&mut self, side: Side, now: Duration) -> bool {
        if side == self.side {
            return false;
        }
        if self.side == Side::Here {
            self.left_here = Some(now);
        }
        let press = self.changed(side, now);
        let unexplained = side == Side::Here && !press && now >= self.quiet_until;
        self.unexplained = unexplained.then_some(now);
        press
    }

    /// The hub left the other computer at `left`. True means that explains why
    /// it came here: only the button moves it from one to the other.
    pub fn left_other(&mut self, left: Duration, now: Duration) -> bool {
        let explained = self.unexplained.is_some_and(|came| {
            self.left_here.is_none_or(|gone| left > gone)
                && left + LEFT_BEFORE >= came
                && left <= came + LEFT_AFTER
                && now <= came + LEFT_AFTER
        });
        if explained {
            self.unexplained = None;
        }
        explained
    }

    fn changed(&mut self, side: Side, now: Duration) -> bool {
        if self.replug_counts {
            let before = std::mem::replace(&mut self.side, side);
            let since = self.replug_since.take();
            if before == Side::Here && side == Side::Absent {
                self.replug_since = Some(now);
            }
            return side == Side::Here
                && now >= self.quiet_until
                && since.is_some_and(|since| now.saturating_sub(since) >= REPLUG_GAP);
        }
        if self.side == Side::Away {
            let settled = now.saturating_sub(self.since) >= self.settle;
            self.left_away = settled.then_some(now);
        }
        self.settle = match self.side {
            Side::Absent => RETURNED_SETTLE,
            _ => AWAY_SETTLE,
        };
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

    #[test]
    fn replug_mode_counts_a_full_second_away_after_the_hub_was_here() {
        let ms = Duration::from_millis;
        let mut d = Detector::with_replug_counts(Absent, ms(0), true);
        assert!(!d.observe(Here, ms(5000)));
        assert!(!d.observe(Absent, ms(6000)));
        assert!(!d.observe(Here, ms(6999)));
        assert!(!d.observe(Absent, ms(8000)));
        assert!(!d.observe(Absent, ms(8500)));
        assert!(d.observe(Here, ms(9000)));
        assert!(!d.observe(Here, ms(10000)));
        assert_eq!(run(Here, &[(6000, Absent), (7000, Here)]), NONE);
    }

    /// As measured on Windows: the hub goes, its link device takes 2.5 s to
    /// come, and it goes half a second before the hub is back.
    #[test]
    fn a_late_link_device_still_shows_a_press() {
        let press = [
            (6000, Absent),
            (8660, Away),
            (60_000, Absent),
            (60_518, Here),
        ];
        assert_eq!(run(Here, &press), [60_518]);
    }

    /// One departure explains one arrival, however the first was recognised.
    #[test]
    fn replugging_right_after_a_press_is_not_a_second_one() {
        let ms = Duration::from_millis;
        for link_device_seen in [false, true] {
            let mut d = Detector::new(Here, ms(0));
            assert!(!d.observe(Absent, ms(4000)));
            if link_device_seen {
                assert!(!d.observe(Away, ms(6500)));
                assert!(!d.observe(Absent, ms(8500)));
            }
            assert_eq!(d.observe(Here, ms(9000)), link_device_seen);
            assert_eq!(d.left_other(ms(8500), ms(9000)), !link_device_seen);
            assert!(!d.observe(Absent, ms(9200)));
            assert!(!d.observe(Here, ms(10_000)));
            assert!(!d.left_other(ms(8500), ms(10_000)));
            // A real press after that still counts.
            assert!(!d.observe(Absent, ms(11_000)));
            assert!(!d.observe(Here, ms(13_000)));
            assert!(d.left_other(ms(12_500), ms(13_000)));
        }
    }

    /// Seen on the owner's PC: 2.4 s on the other computer, and the link
    /// device not yet there when the hub was back.
    #[test]
    fn a_quick_return_counts_once_the_other_computer_saw_the_hub_leave() {
        let ms = Duration::from_millis;
        // The word comes before the hub, or a little after it.
        for told in [8500, 9900] {
            let mut d = Detector::new(Here, ms(0));
            assert!(!d.observe(Absent, ms(6000)));
            assert!(!d.left_other(ms(6000), ms(6000)));
            assert!(!d.observe(Here, ms(9000)));
            assert!(d.left_other(ms(told), ms(told.max(9000))));
            assert!(!d.left_other(ms(told), ms(told.max(9000))));
        }
    }

    #[test]
    fn a_link_device_seen_for_a_moment_does_not_hide_a_quick_return() {
        let ms = Duration::from_millis;
        let mut d = Detector::new(Here, ms(0));
        assert!(!d.observe(Absent, ms(6000)));
        assert!(!d.observe(Away, ms(8800)));
        assert!(!d.observe(Absent, ms(9000)));
        assert!(!d.observe(Here, ms(9500)));
        assert!(d.left_other(ms(9000), ms(9500)));
    }

    /// From the owner's log: 4.8 s on the other computer, and the link device
    /// there for less than a second before the hub came back.
    #[test]
    fn a_link_device_that_came_just_in_time_shows_a_press() {
        let press = [
            (6000, Absent),
            (10_600, Away),
            (11_300, Absent),
            (11_800, Here),
        ];
        assert_eq!(run(Here, &press), [11_800]);
        // Straight after the hub it may only be the last to go.
        let cable = [(6000, Away), (6700, Absent), (7600, Here)];
        assert_eq!(run(Here, &cable), NONE);
    }

    #[test]
    fn a_cable_put_back_does_not_count_for_an_old_or_late_word() {
        let ms = Duration::from_millis;
        for (left, now) in [(5000, 9000), (9000, 11_001), (11_500, 11_500)] {
            let mut d = Detector::new(Here, ms(0));
            assert!(!d.observe(Absent, ms(6000)));
            assert!(!d.observe(Here, ms(9000)));
            assert!(!d.left_other(ms(left), ms(now)));
        }
    }

    #[test]
    fn the_other_computers_word_changes_nothing_else() {
        let ms = Duration::from_millis;
        // Found here at start.
        assert!(!Detector::new(Here, ms(0)).left_other(ms(0), ms(100)));
        // Recognised already.
        let mut d = Detector::new(Away, ms(0));
        assert!(!d.observe(Absent, ms(5000)));
        assert!(d.observe(Here, ms(5500)));
        assert!(!d.left_other(ms(5000), ms(5600)));
        // Gone again.
        let mut d = Detector::new(Absent, ms(0));
        assert!(!d.observe(Here, ms(5000)));
        assert!(!d.observe(Absent, ms(5100)));
        assert!(!d.left_other(ms(5000), ms(5200)));
        // Just woken.
        let mut d = Detector::new(Here, ms(0));
        d.woke(ms(5000));
        assert!(!d.observe(Absent, ms(5100)));
        assert!(!d.observe(Here, ms(8000)));
        assert!(!d.left_other(ms(8000), ms(8000)));
        // The sleep came after the hub.
        let mut d = Detector::new(Absent, ms(0));
        assert!(!d.observe(Here, ms(5000)));
        d.woke(ms(5500));
        assert!(!d.left_other(ms(5000), ms(5600)));
    }

    #[test]
    fn replug_mode_ignores_wake_and_works_again_after_ten_seconds() {
        let s = Duration::from_secs;
        let mut d = Detector::with_replug_counts(Here, s(0), true);
        assert!(!d.observe(Absent, s(80)));
        d.woke(s(100));
        assert!(!d.observe(Here, s(101)));
        assert!(!d.observe(Absent, s(105)));
        assert!(!d.observe(Here, s(109)));
        assert!(!d.observe(Absent, s(110)));
        assert!(d.observe(Here, s(111)));
    }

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
