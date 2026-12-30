//! How a window on the same computer talks to the running service.
//!
//! One JSON line asks, one answers, over a socket only this user can open.
use crate::clipboard::Entry;
use crate::config::Config;
use crate::detector::Side;
use crate::discover::FALLBACK_NAME;
use crate::monitor::Identity;
use crate::setup;
use crate::update;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Serialize, Deserialize)]
pub enum Request {
    State,
    /// Puts an entry on the clipboard.
    Copy(String),
    /// Keeps and shares a text as if it was copied here.
    Add(String),
    /// The same with a PNG in this file.
    AddImage(PathBuf),
    Pin(String, bool),
    Remove(String),
    /// Forgets everything that is not pinned, on the other computer too, and
    /// empties the clipboard.
    Clear,
    Prefer(Preferences),
    /// Answers once the TV has.
    ShowOnTv,
    /// Answers once the TV's viewer has chosen.
    Pair,
    /// Looks for a new version now and installs it.
    Update,
    /// Answered with a `setup::View` rather than the state.
    Setup(setup::Ask),
    EnableScreen(ScreenId, bool),
    RemoveScreen(ScreenId),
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
    /// Forgets everything that is not pinned after each login.
    pub clears_at_login: bool,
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
            clears_at_login: true,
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
    /// The TV's own name, if known.
    #[serde(default)]
    pub tv_name: Option<String>,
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
    #[serde(default)]
    pub needs_setup: bool,
    #[serde(default)]
    pub screens: Vec<ScreenInfo>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ScreenId {
    Tv,
    Monitor(Identity),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScreenInfo {
    pub screen: ScreenId,
    pub name: String,
    pub input: u8,
    pub enabled: bool,
}

pub(crate) fn screens(config: &Config) -> Vec<ScreenInfo> {
    let tv = &config.tv;
    let tv = (!tv.host.is_empty()).then(|| ScreenInfo {
        screen: ScreenId::Tv,
        name: tv.name.as_deref().unwrap_or(FALLBACK_NAME).into(),
        input: tv.hdmi,
        enabled: tv.enabled,
    });
    tv.into_iter()
        .chain(config.monitors.iter().map(|monitor| {
            let identity = monitor.identity();
            ScreenInfo {
                name: identity.label(),
                screen: ScreenId::Monitor(identity),
                input: monitor.input,
                enabled: monitor.enabled,
            }
        }))
        .collect()
}

/// The request says which payload to read. Old state replies keep their JSON shape.
#[derive(Debug, Serialize)]
#[serde(untagged)]
pub enum Answer {
    State(State),
    Setup(setup::View),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn state_can_read_an_older_answer_without_a_tv_name() {
        let mut json = serde_json::json!({
            "entries": [],
            "folder": "images",
            "name": "Sample PC",
            "follows": true,
            "preferences": {},
        });
        let state: State = serde_json::from_value(json.clone()).unwrap();
        assert_eq!(state.tv_name, None);

        json["tv_name"] = "Sample TV".into();
        let state: State = serde_json::from_value(json).unwrap();
        assert_eq!(state.tv_name.as_deref(), Some("Sample TV"));
        assert_eq!(serde_json::to_value(state).unwrap()["tv_name"], "Sample TV");
    }
}
