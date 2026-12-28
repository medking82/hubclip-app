//! The private socket the Linux window asks the service over.
use crate::local::{Request, State};
use anyhow::{Context, Result, anyhow, ensure};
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
    use crate::detector::Side;
    use crate::local::Preferences;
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
