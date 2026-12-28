//! How a window on the same computer talks to the running service.
//!
//! One JSON line asks, one answers, over a socket only this user can open.
use crate::clipboard::Entry;
use crate::detector::Side;
use crate::update;
use anyhow::{Context, Result, anyhow, ensure};
use serde::{Deserialize, Serialize};
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::time::Duration;
use std::{env, fs, thread};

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
    /// Looks for a new version now and installs it.
    Update,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Preferences {
    pub limit: usize,
    pub language: Language,
    /// 0 is solid, 1 has no tint.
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
            transparency: 0.0,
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

pub fn socket() -> Result<PathBuf> {
    let dir = env::var_os("XDG_RUNTIME_DIR").context("XDG_RUNTIME_DIR is not set")?;
    Ok(PathBuf::from(dir).join("hubclip.sock"))
}

/// Asks the service at `path` and waits for its answer.
pub fn ask(path: &Path, request: &Request) -> Result<State> {
    let mut stream = UnixStream::connect(path).context("HubClip is not running")?;
    stream.set_read_timeout(Some(Duration::from_secs(20)))?;
    let mut line = serde_json::to_vec(request)?;
    line.push(b'\n');
    stream.write_all(&line)?;
    let mut answer = String::new();
    BufReader::new(stream).read_line(&mut answer)?;
    ensure!(!answer.is_empty(), "HubClip did not answer");
    serde_json::from_str::<Result<State, String>>(&answer)?.map_err(|e| anyhow!(e))
}

/// Answers windows until the socket fails.
pub fn serve(path: &Path, answer: &(dyn Fn(Request) -> Result<State> + Sync)) -> Result<()> {
    // Left over from an earlier run; two services never run at once.
    let _ = fs::remove_file(path);
    let listener = UnixListener::bind(path)?;
    fs::set_permissions(path, fs::Permissions::from_mode(0o600))?;
    thread::scope(|s| {
        for stream in listener.incoming() {
            let stream = stream?;
            s.spawn(move || {
                // The window may close before it hears the answer.
                let _ = reply(stream, answer);
            });
        }
        Ok(())
    })
}

fn reply(mut stream: UnixStream, answer: &dyn Fn(Request) -> Result<State>) -> Result<()> {
    stream.set_read_timeout(Some(Duration::from_secs(5)))?;
    let mut line = String::new();
    BufReader::new((&stream).take(64 << 10)).read_line(&mut line)?;
    let answer = answer(serde_json::from_str(&line)?).map_err(|e| format!("{e:#}"));
    let mut line = serde_json::to_vec(&answer)?;
    line.push(b'\n');
    Ok(stream.write_all(&line)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use anyhow::bail;

    #[test]
    fn asks_and_answers_over_a_private_socket() {
        let path = env::temp_dir().join(format!("hubclip-local-{}", std::process::id()));
        let at = path.clone();
        thread::spawn(move || {
            serve(&at, &|request| match request {
                Request::Prefer(p) => Ok(State {
                    entries: vec![],
                    folder: "/images".into(),
                    name: "PC".into(),
                    side: Some(Side::Here),
                    tv_reachable: Some(true),
                    follows: true,
                    linked: None,
                    preferences: p.within_bounds(),
                    version: String::new(),
                    update: None,
                }),
                _ => bail!("the TV is off"),
            })
        });
        while UnixStream::connect(&path).is_err() {
            thread::sleep(Duration::from_millis(5));
        }
        let mode = fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
        let wanted = Preferences {
            limit: 500,
            ..Default::default()
        };
        let state = ask(&path, &Request::Prefer(wanted)).unwrap();
        assert_eq!(state.preferences.limit, 200);
        assert_eq!(state.side, Some(Side::Here));
        let error = ask(&path, &Request::ShowOnTv).unwrap_err();
        assert_eq!(error.to_string(), "the TV is off");
        fs::remove_file(&path).unwrap();
    }
}
