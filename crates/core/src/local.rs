//! How a window on the same computer talks to the running service.
//!
//! One JSON line asks, one answers, over a socket only this user can open.
use crate::clipboard::Entry;
use crate::detector::Side;
use crate::update;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Serialize, Deserialize)]
pub enum Request {
    State,
    /// Puts an entry on the clipboard.
    Copy(String),
    Pin(String, bool),
    Remove(String),
    /// Forgets everything that is not pinned.
    Clear,
    Prefer(Preferences),
    /// Answers once the TV has.
    ShowOnTv,
    /// Answers once the TV's viewer has chosen.
    Pair,
    /// Looks for a new version now and installs it.
    Update,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Preferences {
    pub limit: usize,
    pub language: Language,
    /// 0 is solid, 1 has no tint. The settings show the opposite, opacity.
    pub transparency: f64,
    /// Leaves out what password managers mark as secret.
    pub skips_private: bool,
    /// Looks for new versions and installs them.
    pub updates: bool,
}

/// What the window is written in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Language {
    System,
    Chinese,
    English,
}

impl Default for Preferences {
    fn default() -> Self {
        Preferences {
            limit: 200,
            language: Language::System,
            // GNOME cannot blur what is behind the window.
            transparency: if cfg!(windows) { 0.3 } else { 0.0 },
            skips_private: true,
            updates: true,
        }
    }
}

impl Preferences {
    pub fn within_bounds(mut self) -> Self {
        self.limit = self.limit.clamp(5, 200);
        self.transparency = self.transparency.clamp(0.0, 1.0);
        self
    }
}

fn yes() -> bool {
    true
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct State {
    pub entries: Vec<Entry>,
    /// Holds each image as a file named after its entry.
    pub folder: PathBuf,
    /// This computer's name, as entries give it.
    pub name: String,
    pub side: Option<Side>,
    pub tv_reachable: Option<bool>,
    /// Whether a TV is set up to follow the hub.
    #[serde(default = "yes")]
    pub follows: bool,
    /// None if no other computer is linked.
    pub linked: Option<bool>,
    pub preferences: Preferences,
    /// The service's version.
    #[serde(default)]
    pub version: String,
    /// None if this copy does not update itself.
    #[serde(default)]
    pub update: Option<update::Status>,
}
