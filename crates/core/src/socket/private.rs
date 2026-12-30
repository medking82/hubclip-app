//! A socket file that only this user can open.
use super::{ANSWERING, ASKING, Answering, reply};
use crate::config;
use anyhow::{Context, Result};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::{env, fs, thread};

const FILE: &str = "hubclip.sock";

pub(super) fn path() -> Result<PathBuf> {
    if cfg!(target_os = "macos") {
        return Ok(config::dir()?.join(FILE));
    }
    if let Some(dir) = env::var_os("XDG_RUNTIME_DIR").filter(|dir| !dir.is_empty()) {
        return Ok(PathBuf::from(dir).join(FILE));
    }
    // Programs started outside a login, such as by another service, lack the
    // variable but not the folder.
    // SAFETY: only returns a number.
    let dir = PathBuf::from(format!("/run/user/{}", unsafe { libc::getuid() }));
    let dir = if dir.is_dir() { dir } else { config::dir()? };
    Ok(dir.join(FILE))
}

pub(super) fn connect(path: &Path) -> Result<UnixStream> {
    let stream = UnixStream::connect(path).context("HubClip is not running")?;
    stream.set_read_timeout(Some(ANSWERING))?;
    Ok(stream)
}

pub(super) fn serve(path: &Path, answer: Answering) -> Result<()> {
    if let Some(dir) = path.parent() {
        config::private_dir(dir)?;
    }
    // Left over from an earlier run.
    let _ = fs::remove_file(path);
    let listener = UnixListener::bind(path)?;
    fs::set_permissions(path, fs::Permissions::from_mode(0o600))?;
    thread::scope(|s| {
        for stream in listener.incoming() {
            let stream = stream?;
            stream.set_read_timeout(Some(ASKING))?;
            s.spawn(move || {
                // The window may close before it hears the answer.
                let _ = reply(stream, answer);
            });
        }
        Ok(())
    })
}
