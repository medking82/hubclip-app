//! Identify and switch ordinary monitors over DDC/CI.
//! Only input select can be written, so switching cannot change other settings.

use crate::screen::{Press, Screen, Switched};
use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use std::fmt;
use std::num::NonZeroUsize;
use std::time::Duration;

#[cfg(any(
    target_os = "linux",
    target_os = "macos",
    all(test, target_os = "windows")
))]
mod i2c;
#[cfg(target_os = "linux")]
pub mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(any(target_os = "macos", test))]
mod macos_ddc;
pub mod system;
#[cfg(target_os = "windows")]
mod windows;
#[cfg(any(target_os = "windows", test))]
mod windows_paths;

#[cfg(any(target_os = "linux", target_os = "macos", test))]
const DDC_ADDRESS: u16 = 0x37;
#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
const INPUT: u8 = 0x60;
#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
const MAX_CAPABILITIES: usize = 4096;

/// One open DDC connection. Input select is VCP 0x60.
pub trait Ddc {
    fn read_input(&mut self) -> Result<u16>;
    fn write_input(&mut self, input: u8) -> Result<()>;
    /// The raw capabilities reply can contain bytes other than text.
    fn capabilities(&mut self) -> Result<Vec<u8>>;
}

/// The wizard can read from an open connection without getting its setter.
pub(crate) struct ReadOnly(Box<dyn Ddc>);

impl ReadOnly {
    pub(crate) fn new(connection: impl Ddc + 'static) -> Self {
        Self(Box::new(connection))
    }

    pub(crate) fn read_input(&mut self) -> Result<u8> {
        // Some monitors put junk in the high byte.
        self.0.read_input().map(|value| value as u8)
    }

    pub(crate) fn capabilities(&mut self) -> Result<Vec<u8>> {
        self.0.capabilities()
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Identity {
    pub maker: String,
    pub model: u16,
    pub serial: u32,
    pub serial_text: Option<String>,
    pub name: Option<String>,
}

impl Identity {
    pub(crate) fn label(&self) -> String {
        self.name
            .clone()
            .unwrap_or_else(|| format!("{} 0x{:04X}", self.maker, self.model))
    }

    pub fn from_edid(bytes: &[u8]) -> Result<Self> {
        const BLOCK: usize = 128;
        if bytes.len() < BLOCK || !bytes.len().is_multiple_of(BLOCK) {
            bail!("EDID must contain whole 128-byte blocks");
        }
        // Some systems only keep the first block, even when it lists extensions.
        let block = &bytes[..BLOCK];
        if !block.starts_with(&[0, 255, 255, 255, 255, 255, 255, 0]) {
            bail!("invalid EDID header");
        }
        if block.iter().copied().fold(0, u8::wrapping_add) != 0 {
            bail!("invalid EDID checksum");
        }

        let code = u16::from_be_bytes([block[8], block[9]]);
        let mut maker = String::with_capacity(3);
        for shift in [10, 5, 0] {
            let letter = ((code >> shift) & 0x1f) as u8;
            if !(1..=26).contains(&letter) {
                bail!("invalid EDID maker code");
            }
            maker.push(char::from(b'A' + letter - 1));
        }
        let mut identity = Self {
            maker,
            model: u16::from_le_bytes([block[10], block[11]]),
            serial: u32::from_le_bytes([block[12], block[13], block[14], block[15]]),
            serial_text: None,
            name: None,
        };
        let (descriptors, _) = block[54..126].as_chunks::<18>();
        for descriptor in descriptors {
            match descriptor {
                [0, 0, 0, 0xff, 0, text @ ..] if identity.serial_text.is_none() => {
                    identity.serial_text = descriptor_text(text);
                }
                [0, 0, 0, 0xfc, 0, text @ ..] if identity.name.is_none() => {
                    identity.name = descriptor_text(text);
                }
                _ => {}
            }
        }
        Ok(identity)
    }
}

fn descriptor_text(bytes: &[u8]) -> Option<String> {
    let text: String = bytes
        .iter()
        .copied()
        .take_while(|&byte| byte != b'\n')
        .filter(|byte| (b' '..=b'~').contains(byte))
        .map(char::from)
        .collect();
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_owned())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Found {
    /// Index in the list of monitors present.
    One(usize),
    Missing,
    Ambiguous,
}

pub fn find_monitor(saved: &Identity, present: &[Identity]) -> Found {
    find_identity(saved, present.iter())
}

fn find_identity<'a>(saved: &Identity, present: impl Iterator<Item = &'a Identity>) -> Found {
    let mut matches = present.enumerate().filter(|(_, id)| *id == saved);
    match (matches.next(), matches.next()) {
        (Some((index, _)), None) => Found::One(index),
        (Some(_), Some(_)) => Found::Ambiguous,
        (None, _) => Found::Missing,
    }
}

pub fn input_name(input: u8) -> Option<&'static str> {
    match input {
        0x0f => Some("DisplayPort 1"),
        0x10 => Some("DisplayPort 2"),
        0x11 => Some("HDMI 1"),
        0x12 => Some("HDMI 2"),
        0x1b => Some("USB-C"),
        _ => None,
    }
}

/// The advertised values for input select, in the order the monitor lists them.
pub fn capability_inputs(mut bytes: &[u8]) -> Vec<u8> {
    let mut inputs = Vec::new();
    while let Some(name) = token(&mut bytes) {
        if matches!(name, b"(" | b")") {
            continue;
        }
        let Some(mut features) = group(&mut bytes) else {
            continue;
        };
        if !name.eq_ignore_ascii_case(b"vcp") {
            continue;
        }
        loop {
            if group(&mut features).is_some() {
                continue;
            }
            let Some(feature) = token(&mut features) else {
                break;
            };
            // Skip other features' lists as a unit, even if they contain 60.
            if let Some(values) = group(&mut features)
                && feature.ends_with(b"60")
                && feature.len().is_multiple_of(2)
                && feature.iter().all(u8::is_ascii_hexdigit)
            {
                add_inputs(values, &mut inputs);
            }
        }
    }
    inputs
}

fn add_inputs(mut bytes: &[u8], inputs: &mut Vec<u8>) {
    loop {
        if group(&mut bytes).is_some() {
            continue;
        }
        let Some(value) = token(&mut bytes) else {
            break;
        };
        for hex in value.split(|byte| !byte.is_ascii_alphanumeric()) {
            if !hex.iter().all(u8::is_ascii_hexdigit) {
                continue;
            }
            let (pairs, _) = hex.as_chunks::<2>();
            for pair in pairs {
                if let Ok(pair) = std::str::from_utf8(pair)
                    && let Ok(input) = u8::from_str_radix(pair, 16)
                    && !inputs.contains(&input)
                {
                    inputs.push(input);
                }
            }
        }
    }
}

fn token<'a>(bytes: &mut &'a [u8]) -> Option<&'a [u8]> {
    let start = bytes.iter().position(u8::is_ascii_graphic)?;
    let rest = &bytes[start..];
    let end = if matches!(rest[0], b'(' | b')') {
        1
    } else {
        rest.iter()
            .position(|byte| !byte.is_ascii_graphic() || matches!(byte, b'(' | b')'))
            .unwrap_or(rest.len())
    };
    *bytes = &rest[end..];
    Some(&rest[..end])
}

fn group<'a>(bytes: &mut &'a [u8]) -> Option<&'a [u8]> {
    let start = bytes.iter().position(u8::is_ascii_graphic)?;
    let rest = bytes[start..].strip_prefix(b"(")?;
    let mut depth = 1;
    for (index, byte) in rest.iter().enumerate() {
        match byte {
            b'(' => depth += 1,
            b')' => {
                depth -= 1;
                if depth == 0 {
                    *bytes = &rest[index + 1..];
                    return Some(&rest[..index]);
                }
            }
            _ => {}
        }
    }
    // A truncated reply can still contain a usable list.
    *bytes = &[];
    Some(rest)
}

/// The monitor still reported another input after the switch was sent.
#[derive(Debug, PartialEq, Eq)]
pub struct Ignored {
    pub expected: u8,
    pub actual: u8,
}

impl fmt::Display for Ignored {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "monitor ignored the switch to input 0x{:02X}; it still shows 0x{:02X}",
            self.expected, self.actual
        )
    }
}

impl std::error::Error for Ignored {}

/// The switch was sent, and all read-back attempts failed.
#[derive(Debug, PartialEq, Eq)]
pub struct Unconfirmed {
    pub expected: u8,
}

impl fmt::Display for Unconfirmed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "monitor did not answer after switching to input 0x{:02X}",
            self.expected
        )
    }
}

impl std::error::Error for Unconfirmed {}

pub struct Monitor<C> {
    connection: C,
    input: u8,
    interval: Duration,
    reads: usize,
}

impl<C: Ddc> Monitor<C> {
    pub fn new(connection: C, input: u8) -> Self {
        Self {
            connection,
            input,
            interval: Duration::from_millis(500),
            reads: 6,
        }
    }

    /// Wait this long before each read back. A zero interval skips the wait.
    pub fn with_read_back(mut self, interval: Duration, reads: NonZeroUsize) -> Self {
        self.interval = interval;
        self.reads = reads.get();
        self
    }

    fn switch(&mut self, press: Option<Press<'_>>) -> Result<Option<Switched>> {
        let counts = || press.is_none_or(Press::counts);
        if !counts() {
            return Ok(None);
        }
        let current = self.connection.read_input();
        if !counts() {
            return Ok(None);
        }
        // Some monitors put junk in the high byte.
        if current? as u8 == self.input {
            return Ok(Some(Switched::AlreadyThere));
        }

        let mut send = || self.connection.write_input(self.input);
        // Pausing only has to wait for a write already in progress.
        let sent = match press {
            Some(press) => press.send(send),
            None => Some(send()),
        };
        let Some(sent) = sent.filter(|_| counts()) else {
            return Ok(None);
        };
        sent?;

        let mut last_input = None;
        for _ in 0..self.reads {
            if !counts() {
                return Ok(None);
            }
            if !self.interval.is_zero() {
                std::thread::sleep(self.interval);
                if !counts() {
                    return Ok(None);
                }
            }
            let read = self.connection.read_input();
            if !counts() {
                return Ok(None);
            }
            if let Ok(value) = read {
                let input = value as u8;
                if input == self.input {
                    return Ok(Some(Switched::Done));
                }
                last_input = Some(input);
            }
        }

        if let Some(actual) = last_input {
            return Err(Ignored {
                expected: self.input,
                actual,
            }
            .into());
        }
        Err(Unconfirmed {
            expected: self.input,
        }
        .into())
    }
}

impl<C: Ddc> Screen for Monitor<C> {
    fn read_input(&mut self) -> Result<u8> {
        self.connection.read_input().map(|input| input as u8)
    }

    fn check(&mut self) -> Result<()> {
        Ok(())
    }

    fn show(&mut self) -> Result<Switched> {
        self.switch(None)?.context("monitor switch was canceled")
    }

    fn show_following(&mut self, press: Press<'_>) -> Result<Option<Switched>> {
        self.switch(Some(press))
    }
}

#[cfg(test)]
mod tests;
