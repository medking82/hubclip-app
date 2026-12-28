//! What following the button needs from a screen.
//!
//! An LG TV is the only kind so far. Another brand of TV, or a monitor switched
//! over its cable, is added by implementing `Screen` and choosing it in `open`.
use crate::config::{self, TvConfig};
use crate::tv::Tv;
use anyhow::{Context, Result};
use std::time::Duration;

/// The TV answers within about 0.4 s; past this the connection is likely dead.
const ANSWER: Duration = Duration::from_millis(1500);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Switched {
    Done,
    AlreadyThere,
    /// It answers, but is not showing a picture.
    TvOff,
}

/// An open connection to a screen. After an error it is dropped and reopened.
pub trait Screen {
    /// Fails if the screen no longer answers. Also keeps the connection alive.
    fn check(&mut self) -> Result<()>;
    /// Shows this computer.
    fn show(&mut self) -> Result<Switched>;
}

pub fn open(config: &TvConfig) -> Result<Box<dyn Screen>> {
    let tv = connect(&config.host)?;
    tv.set_timeout(ANSWER)?;
    Ok(Box::new(LgTv {
        tv,
        hdmi: config.hdmi,
    }))
}

pub fn connect(host: &str) -> Result<Tv> {
    let pairing = config::load_pairing()?.context("not paired with the TV yet")?;
    Ok(Tv::connect(host, Some(&pairing), Duration::ZERO)?.0)
}

struct LgTv {
    tv: Tv,
    hdmi: u8,
}

impl Screen for LgTv {
    fn check(&mut self) -> Result<()> {
        self.tv.on_screen().map(drop)
    }
    fn show(&mut self) -> Result<Switched> {
        self.tv.show(self.hdmi)
    }
}
