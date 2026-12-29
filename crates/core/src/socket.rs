//! The private socket the Linux window asks the service over.
use crate::local::{Answer, Request, State};
use crate::setup::{Ask, View};
use anyhow::{Context, Result, anyhow, ensure};
use serde::de::DeserializeOwned;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::time::Duration;
use std::{env, fs, thread};

pub fn path() -> Result<PathBuf> {
    let dir = env::var_os("XDG_RUNTIME_DIR").context("XDG_RUNTIME_DIR is not set")?;
    Ok(PathBuf::from(dir).join("hubclip.sock"))
}

/// Asks the service at `path` and waits for its answer.
pub fn ask(path: &Path, request: &Request) -> Result<State> {
    exchange(path, request)
}

/// Asks the wizard. Its answer can hold the digits, so it stays apart from
/// the state.
pub fn ask_setup(path: &Path, ask: Ask) -> Result<View> {
    exchange(path, &Request::Setup(ask))
}

fn exchange<T: DeserializeOwned>(path: &Path, request: &Request) -> Result<T> {
    let mut stream = UnixStream::connect(path).context("HubClip is not running")?;
    stream.set_read_timeout(Some(Duration::from_secs(20)))?;
    let mut line = serde_json::to_vec(request)?;
    line.push(b'\n');
    stream.write_all(&line)?;
    let mut answer = String::new();
    BufReader::new(stream).read_line(&mut answer)?;
    ensure!(!answer.is_empty(), "HubClip did not answer");
    serde_json::from_str::<Result<T, String>>(&answer)?.map_err(|e| anyhow!(e))
}

/// Answers windows until the socket fails.
pub fn serve(path: &Path, answer: &(dyn Fn(Request) -> Result<Answer> + Sync)) -> Result<()> {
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

fn reply(mut stream: UnixStream, answer: &dyn Fn(Request) -> Result<Answer>) -> Result<()> {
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
    use crate::detector::Side;
    use crate::local::Preferences;
    use anyhow::bail;

    #[test]
    fn asks_and_answers_over_a_private_socket() {
        let path = env::temp_dir().join(format!("hubclip-local-{}", std::process::id()));
        let at = path.clone();
        thread::spawn(move || {
            serve(&at, &|request| match request {
                Request::Prefer(p) => Ok(Answer::State(State {
                    entries: vec![],
                    folder: "/images".into(),
                    name: "PC".into(),
                    side: Some(Side::Here),
                    tv_reachable: Some(true),
                    tv_name: Some("Sample TV".into()),
                    follows: true,
                    linked: None,
                    preferences: p.within_bounds(),
                    version: String::new(),
                    update: None,
                    needs_setup: true,
                    screens: Vec::new(),
                })),
                Request::Setup(Ask::Look) => Ok(Answer::Setup(View {
                    step: crate::setup::Step::Code,
                    digits: Some(crate::setup::Digits("123456".into())),
                    ..View::default()
                })),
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
        assert_eq!(state.tv_name.as_deref(), Some("Sample TV"));
        assert!(state.needs_setup);
        let view = ask_setup(&path, Ask::Look).unwrap();
        assert!(view.digits.is_some());
        assert!(!format!("{view:?}").contains("123456"));
        assert!(!serde_json::to_string(&state).unwrap().contains("digits"));
        let error = ask(&path, &Request::ShowOnTv).unwrap_err();
        assert_eq!(error.to_string(), "the TV is off");
        fs::remove_file(&path).unwrap();
    }
}
