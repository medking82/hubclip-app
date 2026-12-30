//! A port of this computer for this user alone. A file only they can read
//! holds its number and a secret.
//!
//! The file may outlive a crash, and another user's program may then have the
//! port. So the caller first sends a random challenge, and only who knows the
//! secret can answer it; then the caller gives the secret itself.
#[cfg(windows)]
use super::ANSWERING;
use super::{ASKING, Answering, reply};
use crate::config;
use crate::pairing::random;
use anyhow::{Context, Result, ensure};
use aws_lc_rs::{constant_time, hmac};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::path::Path;
#[cfg(windows)]
use std::path::PathBuf;
use std::{fs, thread};

/// Letters of a secret or a challenge.
const LETTERS: usize = 64;

#[cfg(windows)]
pub(super) fn path() -> Result<PathBuf> {
    Ok(config::dir()?.join("command-port"))
}

pub(super) fn connect(path: &Path) -> Result<TcpStream> {
    let text = fs::read_to_string(path).context("HubClip is not running")?;
    let (port, secret) = text
        .trim()
        .split_once(' ')
        .context("HubClip's port file is damaged")?;
    let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port.parse()?))
        .context("HubClip is not running")?;
    stream.set_read_timeout(Some(ASKING))?;
    let challenge = letters()?;
    writeln!(stream, "{challenge}")?;
    let known = line(&stream).is_ok_and(|proof| same(&proof, &prove(secret, &challenge)));
    ensure!(known, "HubClip is not running");
    writeln!(stream, "{secret}")?;
    #[cfg(windows)]
    stream.set_read_timeout(Some(ANSWERING))?;
    Ok(stream)
}

pub(super) fn serve(path: &Path, answer: Answering) -> Result<()> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    let secret = letters()?;
    if let Some(dir) = path.parent() {
        config::private_dir(dir)?;
    }
    let text = format!("{} {secret}", listener.local_addr()?.port());
    config::write_private(path, text.as_bytes())?;
    thread::scope(|s| {
        for stream in listener.incoming() {
            // A caller that left again ends nothing.
            let Ok(stream) = stream else { continue };
            let secret = &secret;
            s.spawn(move || {
                let _ = admit(&stream, secret).and_then(|()| reply(stream, answer));
            });
        }
        Ok(())
    })
}

fn admit(mut stream: &TcpStream, secret: &str) -> Result<()> {
    stream.set_read_timeout(Some(ASKING))?;
    let challenge = line(stream)?;
    writeln!(stream, "{}", prove(secret, &challenge))?;
    ensure!(same(&line(stream)?, secret), "a stranger");
    Ok(())
}

/// Takes no more than its line, since the request follows it.
fn line(stream: &TcpStream) -> Result<String> {
    let mut text = String::new();
    BufReader::with_capacity(1, stream.take(LETTERS as u64 + 1)).read_line(&mut text)?;
    text.truncate(text.trim_end().len());
    ensure!(text.len() == LETTERS, "not a line of ours");
    Ok(text)
}

fn prove(secret: &str, challenge: &str) -> String {
    let key = hmac::Key::new(hmac::HMAC_SHA256, secret.as_bytes());
    hex(hmac::sign(&key, challenge.as_bytes()).as_ref())
}

fn same(a: &str, b: &str) -> bool {
    constant_time::verify_slices_are_equal(a.as_bytes(), b.as_bytes()).is_ok()
}

fn letters() -> Result<String> {
    let mut bytes = [0; LETTERS / 2];
    random(&mut bytes)?;
    Ok(hex(&bytes))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}
