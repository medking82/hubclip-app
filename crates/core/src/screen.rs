//! What following the button needs from a screen.
use crate::config::{self, TvConfig};
use crate::tv::Tv;
use crate::{live::Live, resolver::Resolver, stop::Stop};
use anyhow::{Context, Result};
use std::cell::Cell;
use std::path::Path;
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

/// A button press can expire while the screen is opening or answering.
#[derive(Clone, Copy)]
pub struct Press<'a> {
    live: &'a Live,
    generation: u64,
    sent: Option<&'a Cell<bool>>,
    still_current: Option<&'a dyn Fn() -> bool>,
}

impl<'a> Press<'a> {
    pub(crate) fn new(live: &'a Live, generation: u64) -> Self {
        Self {
            live,
            generation,
            still_current: None,
            sent: None,
        }
    }

    pub(crate) fn while_current(mut self, still_current: &'a dyn Fn() -> bool) -> Self {
        self.still_current = Some(still_current);
        self
    }

    pub(crate) fn track_send(mut self, sent: &'a Cell<bool>) -> Self {
        self.sent = Some(sent);
        self
    }

    /// Whether this press can still act on the screen.
    pub fn counts(self) -> bool {
        self.live.can_follow(self.generation) && self.is_current()
    }

    /// Runs the switch only if it is still valid, with pause waiting for it to finish.
    pub fn send<T>(self, send: impl FnOnce() -> T) -> Option<T> {
        if !self.counts() {
            return None;
        }
        self.live
            .while_following(self.generation, || {
                self.is_current().then(|| {
                    if let Some(sent) = self.sent {
                        sent.set(true);
                    }
                    send()
                })
            })
            .flatten()
    }

    fn is_current(self) -> bool {
        self.still_current.is_none_or(|here| here())
    }
}

/// An open connection to a screen. After an error it is dropped and reopened.
pub trait Screen {
    /// Reads the input once for a monitor switch the peer could not confirm.
    fn read_input(&mut self) -> Result<u8> {
        anyhow::bail!("this screen cannot read its input")
    }

    /// Fails if the screen no longer answers. Also keeps the connection alive.
    fn check(&mut self) -> Result<()>;
    /// Shows this computer.
    fn show(&mut self) -> Result<Switched>;

    /// Switches only while the press still counts.
    fn show_following(&mut self, press: Press<'_>) -> Result<Option<Switched>> {
        press.send(|| self.show()).transpose()
    }
}

pub fn open(config: &TvConfig) -> Result<Box<dyn Screen>> {
    open_in(config, &config::dir()?, None)
}

pub(crate) fn open_stoppable(
    config: &TvConfig,
    dir: &Path,
    resolver: &Resolver,
    stop: &Stop,
) -> Result<Box<dyn Screen>> {
    open_in(config, dir, Some((resolver, stop)))
}

fn open_in(
    config: &TvConfig,
    dir: &Path,
    cancel: Option<(&Resolver, &Stop)>,
) -> Result<Box<dyn Screen>> {
    let tv = connect_in(dir, &config.host, cancel)?;
    tv.set_timeout(ANSWER)?;
    Ok(Box::new(LgTv {
        tv,
        hdmi: config.hdmi,
    }))
}

pub fn connect(host: &str) -> Result<Tv> {
    connect_in(&config::dir()?, host, None)
}

fn connect_in(dir: &Path, host: &str, cancel: Option<(&Resolver, &Stop)>) -> Result<Tv> {
    let pairing = config::load_pairing_in(dir)?.context("not paired with the TV yet")?;
    Ok(Tv::connect_in(dir, host, Some(&pairing), Duration::ZERO, cancel)?.0)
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

    fn show_following(&mut self, press: Press<'_>) -> Result<Option<Switched>> {
        self.tv
            .show_if(self.hdmi, |send| press.send(send).transpose())
    }
}
