pub mod address;
mod asking;
pub mod clipboard;
pub mod config;
pub mod detector;
pub mod discover;
pub mod follow;
pub mod hub;
pub mod learn;
pub mod links;
pub mod live;
pub mod local;
pub mod log;
pub mod login;
pub mod monitor;
pub mod nearby;
mod nearby_host;
pub mod once;
pub mod pairing;
mod resolver;
pub mod screen;
pub mod service;
pub mod settings;
mod settings_stamp;
pub mod setup;
pub mod sharing;
#[cfg(unix)]
pub mod socket;
mod socket_io;
mod stop;
pub mod sync;
pub mod trial;
pub mod tv;
pub mod update;
mod usb_events;
#[cfg(any(windows, test))]
mod usb_windows;

use detector::Side;
use std::fmt;
use std::time::Duration;

/// What the running modules report, for logs and for the interface.
#[derive(Clone, Debug)]
pub enum Event {
    Side(Side),
    TvStarting {
        follows: bool,
    },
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
            Event::TvStarting { .. } => write!(f, "tv: settings loaded"),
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
