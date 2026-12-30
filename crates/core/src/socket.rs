//! How a window or the command line asks the running HubClip.
//!
//! On Linux and the Mac this is a socket only this user can open. Windows uses
//! a port that only this computer reaches, with a secret only this user can read.
use crate::local::{Answer, Request, State};
use crate::setup::{Ask, View};
use anyhow::{Context, Result, anyhow, ensure};
use serde::de::DeserializeOwned;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::thread;
use std::time::Duration;

#[cfg(any(windows, test))]
mod port;
#[cfg(unix)]
mod private;
#[cfg(windows)]
use port as system;
#[cfg(unix)]
use private as system;

/// The largest text is 1 MiB, and JSON can need six letters for one of its.
const LONGEST: u64 = 8 << 20;
const ASKING: Duration = Duration::from_secs(5);
const ANSWERING: Duration = Duration::from_secs(20);

type Answering<'a> = &'a (dyn Fn(Request) -> Result<Answer> + Sync);

pub fn path() -> Result<PathBuf> {
    system::path()
}

/// Asks the service at `path` and waits for its answer.
pub fn ask(path: &Path, request: &Request) -> Result<State> {
    exchange(system::connect(path)?, request)
}

/// Asks the wizard. Its answer can hold the digits, so it stays apart from
/// the state.
pub fn ask_setup(path: &Path, ask: Ask) -> Result<View> {
    exchange(system::connect(path)?, &Request::Setup(ask))
}

/// Answers until the socket fails. Two services never run at once.
pub fn serve(path: &Path, answer: Answering) -> Result<()> {
    system::serve(path, answer)
}

/// The same for good, starting again after a failure.
pub fn keep_serving(answer: Answering) {
    loop {
        if let Err(e) = path().and_then(|path| serve(&path, answer)) {
            crate::log!("command line: {e:#}; trying again in 5 s");
        }
        thread::sleep(Duration::from_secs(5));
    }
}

fn exchange<T: DeserializeOwned>(mut stream: impl Read + Write, request: &Request) -> Result<T> {
    let mut line = serde_json::to_vec(request)?;
    line.push(b'\n');
    stream.write_all(&line)?;
    let mut answer = String::new();
    BufReader::new(stream).read_line(&mut answer)?;
    ensure!(!answer.is_empty(), "HubClip did not answer");
    serde_json::from_str::<Result<T, String>>(&answer)?.map_err(|e| anyhow!(e))
}

fn reply(mut stream: impl Read + Write, answer: Answering) -> Result<()> {
    let mut line = String::new();
    BufReader::new((&mut stream).take(LONGEST)).read_line(&mut line)?;
    let request = serde_json::from_str(&line)
        .ok()
        .context("this version of HubClip does not know that request");
    let answer = request.and_then(answer).map_err(|e| format!("{e:#}"));
    let mut line = serde_json::to_vec(&answer)?;
    line.push(b'\n');
    Ok(stream.write_all(&line)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::detector::Side;
    use anyhow::bail;
    use std::fs;

    fn answer(request: Request) -> Result<Answer> {
        match request {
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
            Request::Add(text) => bail!("{} letters", text.len()),
            _ => bail!("the TV is off"),
        }
    }

    fn wait_for(path: &Path) {
        while !path.exists() {
            thread::sleep(Duration::from_millis(5));
        }
    }

    #[cfg(unix)]
    #[test]
    fn asks_and_answers_over_a_private_socket() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("hubclip.sock");
        let at = path.clone();
        thread::spawn(move || serve(&at, &answer));
        while ask(&path, &Request::State).is_err_and(|e| e.to_string() != "the TV is off") {
            thread::sleep(Duration::from_millis(5));
        }
        let mode = fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
        let wanted = crate::local::Preferences {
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
        // The longest text there can be, in the longest way to write it.
        let error = ask(&path, &Request::Add("\u{1}".repeat(1 << 20))).unwrap_err();
        assert_eq!(error.to_string(), "1048576 letters");
    }

    #[test]
    fn a_port_answers_only_who_can_read_its_secret() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("command-port");
        let at = path.clone();
        thread::spawn(move || port::serve(&at, &answer));
        wait_for(&path);
        let error = exchange::<State>(port::connect(&path).unwrap(), &Request::State).unwrap_err();
        assert_eq!(error.to_string(), "the TV is off");

        // Another user sees the port but not the file.
        let text = fs::read_to_string(&path).unwrap();
        let (number, _) = text.split_once(' ').unwrap();
        let guess = dir.path().join("guess");
        fs::write(&guess, format!("{number} {}", "00".repeat(32))).unwrap();
        assert!(port::connect(&guess).is_err());
        let number: u16 = number.parse().unwrap();
        let mut stranger = std::net::TcpStream::connect(("127.0.0.1", number)).unwrap();
        stranger
            .write_all(format!("{0}\n{0}\n\"State\"\n", "00".repeat(32)).as_bytes())
            .unwrap();
        let mut heard = String::new();
        let _ = stranger.read_to_string(&mut heard);
        assert!(!heard.contains("TV"), "{heard}");
    }

    #[test]
    fn a_stranger_on_a_port_left_behind_is_told_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("command-port");
        let stranger = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let number = stranger.local_addr().unwrap().port();
        fs::write(&path, format!("{number} {}", "17".repeat(32))).unwrap();
        let heard = thread::spawn(move || {
            let (mut stream, _) = stranger.accept().unwrap();
            let _ = stream.write_all(format!("{}\n", "00".repeat(32)).as_bytes());
            let mut heard = String::new();
            let _ = stream.read_to_string(&mut heard);
            heard
        });
        assert!(port::connect(&path).is_err());
        let heard = heard.join().unwrap();
        assert!(!heard.contains(&"17".repeat(32)));
        assert_eq!(heard.lines().count(), 1);
    }
}
