pub mod address;
pub mod clipboard;
pub mod config;
pub mod detector;
pub mod follow;
pub mod hub;
pub mod local;
pub mod once;
pub mod screen;
pub mod service;
#[cfg(unix)]
pub mod socket;
pub mod sync;
pub mod tv;
pub mod update;

use detector::Side;
use std::fmt;
use std::time::Duration;

/// What the running modules report, for logs and for the interface.
#[derive(Clone, Debug)]
pub enum Event {
    Side(Side),
    TvConnected,
    TvUnreachable(String),
    /// The button was pressed and the TV dealt with.
    Followed {
        outcome: screen::Switched,
        recognised: Duration,
        answered: Duration,
    },
    FollowFailed(String),
    /// Something for the log only.
    Note(String),
    /// A module failed and will start again.
    Restarting {
        module: &'static str,
        error: String,
    },
}

/// One log line.
impl fmt::Display for Event {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Event::Side(side) => write!(f, "hub: {side:?}"),
            Event::TvConnected => write!(f, "tv: connected"),
            Event::TvUnreachable(e) => write!(f, "tv: not reachable: {e}"),
            Event::Followed {
                outcome,
                recognised,
                answered,
            } => write!(
                f,
                "tv: button: {outcome:?}; recognised after {} ms, TV answered {} ms later",
                recognised.as_millis(),
                answered.as_millis()
            ),
            Event::FollowFailed(e) => write!(f, "tv: could not switch: {e}"),
            Event::Note(n) => write!(f, "note: {n}"),
            Event::Restarting { module, error } => write!(f, "{module}: {error}; restarting"),
        }
    }
}
