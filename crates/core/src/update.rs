//! Finds, checks and installs new releases.
//!
//! A release has `update.json`: its first line is an Ed25519 signature of the
//! rest, which names each system's file with its size and SHA-256. Nothing is
//! used before the signature fits, and only a newer version is installed.
//! `packaging/release.sh` makes and signs it.
//!
//! To support another system, give it a name in `SYSTEM` and an `install`.
use crate::config;
use anyhow::{Context, Result, anyhow, bail, ensure};
use aws_lc_rs::signature::{ED25519, UnparsedPublicKey};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};
use ureq::tls::{RootCerts, TlsConfig};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
/// Both can be replaced when building, to try updating without publishing.
const SOURCE: &str = match option_env!("HUBCLIP_UPDATE_SOURCE") {
    Some(source) => source,
    None => "https://github.com/medking82/hubclip-app/releases/latest/download",
};
const KEY: &str = match option_env!("HUBCLIP_UPDATE_KEY") {
    Some(key) => key,
    None => include_str!("../update-key.pub"),
};
const SYSTEM: &str = if cfg!(target_os = "linux") {
    "linux-x86_64"
} else if cfg!(target_os = "macos") {
    "macos-arm64"
} else {
    "windows-x86_64"
};
const FIRST_LOOK: Duration = Duration::from_secs(60);
const BETWEEN_LOOKS: Duration = Duration::from_secs(6 * 3600);
const LARGEST: u64 = 300 << 20;

/// Only released copies update themselves. One built from source is updated
/// by building it again.
pub fn supported() -> bool {
    option_env!("HUBCLIP_RELEASE").is_some()
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Status {
    /// Not looked yet.
    Unknown,
    Looking,
    Newest,
    /// Waiting until nobody is using HubClip.
    Waiting(String),
    Installing(String),
    Failed(String),
}

/// What the updater needs from the program it is part of.
pub trait Host: Send + Sync {
    /// Whether to look and install without being asked.
    fn automatic(&self) -> bool;
    /// Whether a restart would go unnoticed now.
    fn quiet(&self) -> bool;
    fn changed(&self, status: &Status);
}

#[derive(Default)]
pub struct Updater {
    asked: Mutex<bool>,
    wake: Condvar,
}

impl Updater {
    /// Looks now, and installs what it finds without waiting for quiet.
    pub fn ask(&self) {
        *self.asked.lock().unwrap() = true;
        self.wake.notify_all();
    }

    /// Runs until an update replaces the program.
    pub fn run(self: &Arc<Self>, host: &dyn Host) {
        clean();
        let mut wait = FIRST_LOOK;
        loop {
            let asked = self.asked(wait);
            wait = BETWEEN_LOOKS;
            if !asked && !host.automatic() {
                continue;
            }
            if let Err(e) = self.look(host, asked) {
                crate::log!("update: {e:#}");
                host.changed(&Status::Failed(format!("{e:#}")));
            }
        }
    }

    /// Waits that long, or until asked. Says which.
    fn asked(&self, wait: Duration) -> bool {
        let until = Instant::now() + wait;
        let mut asked = self.asked.lock().unwrap();
        while !*asked {
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return false;
            }
            asked = self.wake.wait_timeout(asked, left).unwrap().0;
        }
        std::mem::take(&mut *asked)
    }

    fn look(&self, host: &dyn Host, asked: bool) -> Result<()> {
        host.changed(&Status::Looking);
        let Some(release) = find()? else {
            host.changed(&Status::Newest);
            return Ok(());
        };
        let file = release.download()?;
        let mut asked = asked;
        while !asked && !host.quiet() {
            host.changed(&Status::Waiting(release.version.clone()));
            asked = self.asked(Duration::from_secs(30));
        }
        crate::log!("update: installing {}", release.version);
        host.changed(&Status::Installing(release.version.clone()));
        install(&file)?;
        // The new version takes over from here.
        std::thread::sleep(Duration::from_secs(60));
        bail!("{} was installed but did not start", release.version)
    }
}

#[derive(Debug, Deserialize)]
struct Manifest {
    version: String,
    files: HashMap<String, Asset>,
}

#[derive(Clone, Debug, Deserialize)]
struct Asset {
    name: String,
    size: u64,
    sha256: String,
}

#[derive(Debug)]
struct Release {
    version: String,
    asset: Asset,
}

fn find() -> Result<Option<Release>> {
    let mut text = String::new();
    fetch("update.json")?
        .take(64 << 10)
        .read_to_string(&mut text)
        .context("reading the list of versions")?;
    read(&text, KEY, VERSION, SYSTEM)
}

/// The release in a signed list, if it is newer and has a file for `system`.
fn read(text: &str, key: &str, installed: &str, system: &str) -> Result<Option<Release>> {
    let (signature, list) = text.split_once('\n').context("not a list of versions")?;
    let key = from_hex(key).context("the update key is damaged")?;
    let signature = from_hex(signature).context("the signature is damaged")?;
    UnparsedPublicKey::new(&ED25519, key)
        .verify(list.as_bytes(), &signature)
        .map_err(|_| anyhow!("the update is not signed by HubClip"))?;
    let mut m: Manifest = serde_json::from_str(list).context("reading the list of versions")?;
    if number(&m.version)? <= number(installed)? {
        return Ok(None);
    }
    Ok(m.files.remove(system).map(|asset| Release {
        version: m.version,
        asset,
    }))
}

fn number(version: &str) -> Result<[u32; 3]> {
    let parts: Result<Vec<u32>, _> = version.split('.').map(str::parse).collect();
    parts
        .ok()
        .and_then(|p| p.try_into().ok())
        .with_context(|| format!("{version} is not a version"))
}

fn from_hex(text: &str) -> Option<Vec<u8>> {
    let text = text.trim();
    if !text.len().is_multiple_of(2) || !text.is_ascii() {
        return None;
    }
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).ok())
        .collect()
}

fn fetch(name: &str) -> Result<impl Read + use<>> {
    let tls = TlsConfig::builder()
        .root_certs(RootCerts::PlatformVerifier)
        .unversioned_rustls_crypto_provider(Arc::new(rustls::crypto::aws_lc_rs::default_provider()))
        .build();
    let agent = ureq::Agent::config_builder()
        .tls_config(tls)
        .user_agent("HubClip")
        .timeout_connect(Some(Duration::from_secs(15)))
        .timeout_global(Some(Duration::from_secs(900)))
        .build()
        .new_agent();
    let answer = agent
        .get(format!("{SOURCE}/{name}"))
        .call()
        .context("looking for updates")?;
    Ok(answer.into_body().into_reader())
}

fn folder() -> Result<PathBuf> {
    Ok(config::dir()?.join("update"))
}

/// Removes what an earlier update left behind.
fn clean() {
    if let Ok(folder) = folder() {
        let _ = fs::remove_dir_all(folder);
    }
}

impl Release {
    fn download(&self) -> Result<PathBuf> {
        let Asset { name, size, sha256 } = &self.asset;
        ensure!(*size <= LARGEST, "the update is too large");
        ensure!(
            !name.contains(['/', '\\']) && !name.starts_with('.'),
            "{name} is not a file name"
        );
        clean();
        let folder = folder()?;
        config::private_dir(&folder)?;
        let path = folder.join(name);
        copy(&mut fetch(name)?, &path, *size, sha256).context("downloading the update")?;
        Ok(path)
    }
}

/// Saves exactly the file the list promised.
fn copy(from: &mut dyn Read, to: &Path, size: u64, sha256: &str) -> Result<()> {
    let mut file = File::create_new(to)?;
    let mut hash = Sha256::new();
    let mut left = size;
    let mut buffer = vec![0; 64 << 10];
    loop {
        let n = from.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        left = left.checked_sub(n as u64).context("it is too long")?;
        hash.update(&buffer[..n]);
        file.write_all(&buffer[..n])?;
    }
    file.sync_all()?;
    let sum: String = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
    ensure!(left == 0 && sum == sha256, "it is damaged");
    Ok(())
}

/// The AppImage puts its files in place and restarts the service, as it does
/// when opened for the first time.
#[cfg(target_os = "linux")]
fn install(file: &Path) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(file, fs::Permissions::from_mode(0o700))?;
    run(std::process::Command::new(file)
        .arg("install")
        // The service may not mount it, so it unpacks itself.
        .env("APPIMAGE_EXTRACT_AND_RUN", "1")
        .env("TMPDIR", folder()?))
}

/// Puts the app from the disk image in this one's place, then starts it.
#[cfg(target_os = "macos")]
fn install(file: &Path) -> Result<()> {
    use std::process::Command;
    let program = std::env::current_exe()?;
    let app = program
        .ancestors()
        .find(|p| p.extension().is_some_and(|e| e == "app"))
        .context("HubClip is not running as an app")?;
    let beside = app.parent().context("the app has no folder")?;
    let (new, old) = (
        beside.join(".HubClip-new.app"),
        beside.join(".HubClip-old.app"),
    );
    let disk = folder()?.join("disk");
    let _ = fs::remove_dir_all(&new);
    let _ = fs::remove_dir_all(&old);
    fs::create_dir_all(&disk)?;
    run(Command::new("/usr/bin/hdiutil")
        .args([
            "attach",
            "-quiet",
            "-nobrowse",
            "-readonly",
            "-noautoopen",
            "-mountpoint",
        ])
        .args([&disk, file]))?;
    let copied = run(Command::new("/usr/bin/ditto").args([&disk.join("HubClip.app"), &new]));
    let _ = run(Command::new("/usr/bin/hdiutil")
        .args(["detach", "-quiet", "-force"])
        .arg(&disk));
    copied.context("copying the app. Is it in the Applications folder?")?;
    run(Command::new("/usr/bin/codesign")
        .args(["--verify", "--deep", "--strict"])
        .arg(&new))?;
    fs::rename(app, &old)?;
    if let Err(e) = fs::rename(&new, app) {
        fs::rename(&old, app)?;
        return Err(e.into());
    }
    let _ = fs::remove_dir_all(&old);
    // Started by the login service, which starts it again after a failure.
    if std::env::var("XPC_SERVICE_NAME").is_ok_and(|n| n == "com.medking82.hubclip") {
        std::process::exit(75);
    }
    Command::new("/bin/sh")
        .args(["-c", "sleep 1; exec /usr/bin/open \"$0\""])
        .arg(app)
        .spawn()?;
    std::process::exit(0)
}

/// Setup asks this program to quit, replaces it and starts the new one.
#[cfg(windows)]
fn install(file: &Path) -> Result<()> {
    std::process::Command::new(file)
        .arg("/quiet")
        .spawn()
        .context("starting Setup")?;
    Ok(())
}

#[cfg(unix)]
fn run(command: &mut std::process::Command) -> Result<()> {
    let name = command.get_program().to_string_lossy().into_owned();
    let out = command
        .output()
        .with_context(|| format!("starting {name}"))?;
    let why = String::from_utf8_lossy(&out.stderr);
    ensure!(
        out.status.success(),
        "{name}: {} {}",
        out.status,
        why.trim()
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use aws_lc_rs::signature::{Ed25519KeyPair, KeyPair};

    fn hex(b: &[u8]) -> String {
        b.iter().map(|b| format!("{b:02x}")).collect()
    }

    #[test]
    fn only_signed_and_newer_releases_count() {
        let pair = Ed25519KeyPair::generate().unwrap();
        let key = hex(pair.public_key().as_ref());
        let list = r#"{"version":"0.10.0","files":{"a":{"name":"f","size":1,"sha256":"00"}}}"#;
        let signed = format!("{}\n{list}", hex(pair.sign(list.as_bytes()).as_ref()));

        let found = read(&signed, &key, "0.9.9", "a").unwrap().unwrap();
        assert_eq!((found.version.as_str(), found.asset.size), ("0.10.0", 1));
        for installed in ["0.10.0", "0.10.1", "1.0.0"] {
            assert!(read(&signed, &key, installed, "a").unwrap().is_none());
        }
        assert!(read(&signed, &key, "0.9.9", "b").unwrap().is_none());

        let changed = signed.replace("0.10.0", "0.11.0");
        assert!(read(&changed, &key, "0.9.9", "a").is_err());
        let other = hex(Ed25519KeyPair::generate().unwrap().public_key().as_ref());
        assert!(read(&signed, &other, "0.9.9", "a").is_err());
        assert!(read(list, &key, "0.9.9", "a").is_err());
    }

    #[test]
    fn a_download_must_match_its_size_and_hash() {
        let dir = std::env::temp_dir().join(format!("hubclip-update-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let sum = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        let save = |name: &str, bytes: &[u8], size| copy(&mut &*bytes, &dir.join(name), size, sum);
        save("whole", b"abc", 3).unwrap();
        assert!(save("changed", b"abd", 3).is_err());
        assert!(save("short", b"ab", 3).is_err());
        assert!(save("long", b"abcd", 3).is_err());
        fs::remove_dir_all(&dir).unwrap();
    }
}
