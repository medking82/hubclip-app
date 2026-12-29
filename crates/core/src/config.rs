//! Settings in `~/.config/hubclip/config.toml` and the TV pairing beside them.
//! On Windows the folder is `%APPDATA%\HubClip`, which other accounts cannot
//! read; elsewhere files are made readable by their owner only.
use crate::hub::Model;
use crate::local::Preferences;
use crate::monitor::Identity;
use crate::tv::Pairing;
use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use std::io::Write;
#[cfg(unix)]
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};
use std::{env, fs};

#[derive(Clone, Default, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Config {
    #[serde(default)]
    pub hub: Model,
    #[serde(default)]
    pub tv: TvConfig,
    #[serde(default)]
    pub clipboard: ClipboardConfig,
    #[serde(default, rename = "monitor")]
    pub monitors: Vec<MonitorConfig>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct MonitorConfig {
    #[serde(default = "yes")]
    pub enabled: bool,
    pub maker: String,
    pub model: u16,
    pub serial: u32,
    pub serial_text: Option<String>,
    pub name: Option<String>,
    pub input: u8,
}

impl MonitorConfig {
    pub fn identity(&self) -> Identity {
        Identity {
            maker: self.maker.clone(),
            model: self.model,
            serial: self.serial,
            serial_text: self.serial_text.clone(),
            name: self.name.clone(),
        }
    }
}

#[derive(Clone, Deserialize, PartialEq)]
#[serde(deny_unknown_fields, default)]
pub struct ClipboardConfig {
    /// Shares the clipboard once `clipboard-key` exists on both computers.
    pub sync: bool,
    /// The other computer's name or address. One of the two names the other;
    /// the one without this waits for it.
    pub peer: Option<String>,
}

impl Default for ClipboardConfig {
    fn default() -> Self {
        ClipboardConfig {
            sync: true,
            peer: None,
        }
    }
}

/// Each module has its own section with its own switch. Without this one there
/// is no TV.
#[derive(Clone, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct TvConfig {
    #[serde(default = "yes")]
    pub enabled: bool,
    pub host: String,
    /// The HDMI input this computer is plugged into.
    pub hdmi: u8,
    /// What the TV calls itself, if the wizard found out.
    #[serde(default)]
    pub name: Option<String>,
}

/// Without a TV in the settings that part stays off.
impl Default for TvConfig {
    fn default() -> Self {
        TvConfig {
            enabled: false,
            host: String::new(),
            hdmi: 1,
            name: None,
        }
    }
}

fn yes() -> bool {
    true
}

pub fn dir() -> Result<PathBuf> {
    #[cfg(windows)]
    let (base, folder) = ("APPDATA", "HubClip");
    #[cfg(unix)]
    let (base, folder) = ("HOME", ".config/hubclip");
    let base = env::var_os(base).with_context(|| format!("{base} is not set"))?;
    Ok(PathBuf::from(base).join(folder))
}

pub fn load() -> Result<Config> {
    load_in(&dir()?)
}

pub(crate) fn load_in(dir: &Path) -> Result<Config> {
    let path = dir.join("config.toml");
    let text = match fs::read_to_string(&path) {
        Ok(t) => t,
        // The clipboard works without any settings.
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(e).with_context(|| format!("reading {}", path.display())),
    };
    parse(&text).with_context(|| format!("in {}", path.display()))
}

pub(crate) fn parse(text: &str) -> Result<Config> {
    let c: Config = toml::from_str(text)?;
    ensure!((1..=4).contains(&c.tv.hdmi), "tv.hdmi must be 1 to 4");
    c.hub.validate().context("in the hub settings")?;
    for (i, monitor) in c.monitors.iter().enumerate() {
        let entry = i + 1;
        ensure!(
            monitor.maker.len() == 3 && monitor.maker.bytes().all(|b| b.is_ascii_uppercase()),
            "monitor entry {entry}: maker must be three capital letters"
        );
        let identity = monitor.identity();
        if let Some(first) = c.monitors[..i]
            .iter()
            .position(|m| m.identity() == identity)
        {
            anyhow::bail!(
                "monitor entries {} and {entry} have the same identity",
                first + 1
            );
        }
    }
    Ok(c)
}

pub fn load_pairing() -> Result<Option<Pairing>> {
    load_pairing_in(&dir()?)
}

pub(crate) fn load_pairing_in(dir: &Path) -> Result<Option<Pairing>> {
    match fs::read_to_string(dir.join("tv-pairing")) {
        Ok(t) => {
            let (key, certificate) = t
                .trim()
                .split_once('\n')
                .context("the TV pairing file is damaged")?;
            Ok(Some(Pairing {
                key: key.into(),
                certificate: certificate.into(),
            }))
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}

/// Creates a folder only this user can open.
pub(crate) fn private_dir(dir: &Path) -> Result<()> {
    let mut new = fs::DirBuilder::new();
    #[cfg(unix)]
    new.mode(0o700);
    Ok(new.recursive(true).create(dir)?)
}

pub fn save_pairing(p: &Pairing) -> Result<()> {
    let dir = dir()?;
    private_dir(&dir)?;
    let text = format!("{}\n{}\n", p.key, p.certificate);
    write_private(&dir.join("tv-pairing"), text.as_bytes())
}

/// Replaces a file whole, readable only by this user.
pub fn write_private(path: &Path, bytes: &[u8]) -> Result<()> {
    let parent = path.parent().filter(|p| !p.as_os_str().is_empty());
    // A fixed temporary name could collide with the target of a settings link.
    let mut new = tempfile::NamedTempFile::new_in(parent.unwrap_or_else(|| Path::new(".")))?;
    new.write_all(bytes)?;
    new.persist(path)?;
    Ok(())
}

/// What the window's settings hold; the defaults if they cannot be read.
pub fn load_preferences() -> Preferences {
    let text = dir().and_then(|d| Ok(fs::read(d.join("preferences.json"))?));
    text.ok()
        .and_then(|t| serde_json::from_slice::<Preferences>(&t).ok())
        .unwrap_or_default()
        .within_bounds()
}

pub fn save_preferences(p: &Preferences) -> Result<()> {
    let dir = dir()?;
    private_dir(&dir)?;
    write_private(
        &dir.join("preferences.json"),
        &serde_json::to_vec_pretty(p)?,
    )
}

/// The key both computers share, if they have been linked.
pub fn load_clipboard_key() -> Result<Option<[u8; 32]>> {
    load_clipboard_key_in(&dir()?)
}

pub(crate) fn load_clipboard_key_in(dir: &Path) -> Result<Option<[u8; 32]>> {
    let text = match fs::read_to_string(dir.join("clipboard-key")) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    let text = text.trim();
    ensure!(
        text.len() == 64 && text.is_ascii(),
        "the clipboard key is damaged"
    );
    let mut key = [0; 32];
    for (i, b) in key.iter_mut().enumerate() {
        *b = u8::from_str_radix(&text[2 * i..2 * i + 2], 16)
            .context("the clipboard key is damaged")?;
    }
    Ok(Some(key))
}

pub fn save_clipboard_key(key: &[u8; 32]) -> Result<PathBuf> {
    let dir = dir()?;
    private_dir(&dir)?;
    let path = dir.join("clipboard-key");
    let text: String = key.iter().map(|b| format!("{b:02x}")).collect();
    write_private(&path, text.as_bytes())?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checks_settings() {
        let c = parse("[tv]\nhost = \"tv.local\"\nhdmi = 2").unwrap();
        assert!(c.tv.enabled && c.tv.hdmi == 2 && c.hub == Model::default());
        assert!(!parse("").unwrap().tv.enabled);
        assert!(parse("[tv]\nhost = \"tv.local\"\nhdmi = 5").is_err());
        assert!(parse("[tv]\nhost = \"tv.local\"\nhdmi = 1\nhdim = 2").is_err());
    }

    #[test]
    fn a_hub_without_a_link_requires_explicit_permission_to_count_replugs() {
        let hub = "[hub]\nvendor = 0x1234\nhub_products = [0x5678]\nhub_version = 0x0100\n";
        let error = parse(hub).err().unwrap();
        assert!(format!("{error:#}").contains("replug_counts = true"));
        assert!(parse(&format!("{hub}replug_counts = false")).is_err());
        let c = parse(&format!("{hub}replug_counts = true")).unwrap();
        assert_eq!(c.hub.link_product, None);
        assert!(c.hub.replug_counts);
    }

    #[test]
    fn older_hub_settings_keep_the_link_and_use_its_hub_vendor() {
        let c = parse(
            "[hub]\nvendor = 0x05e3\nhub_products = [0x0610, 0x0625]\n\
             hub_version = 0x6604\nlink_product = 0x0627",
        )
        .unwrap();
        assert_eq!(c.hub, Model::default());
    }
}
