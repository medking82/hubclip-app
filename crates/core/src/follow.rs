//! Brings the TV to this computer's input when the hub button is pressed.
//!
//! The connection to the TV stays open, because opening one takes longer than
//! the switch itself.
use crate::Event;
use crate::config::{self, Config, TvConfig};
use crate::detector::Side;
use crate::hub::{self, Model};
use crate::screen::{self, Screen, Switched};
use crate::tv::Tv;
use anyhow::{Result, bail};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::thread;
use std::time::{Duration, Instant};

const KEEP_ALIVE: Duration = Duration::from_secs(15);
const RESTART: Duration = Duration::from_secs(5);

/// Where events go. Called from the module's own threads.
pub trait Report: Fn(Event) + Send + Sync {}
impl<F: Fn(Event) + Send + Sync> Report for F {}

/// Pairs this computer with the TV, which asks its viewer to allow it.
pub fn pair(host: &str) -> Result<()> {
    let old = config::load_pairing()?;
    let (_, pairing) = Tv::connect(host, old.as_ref(), Duration::from_secs(180))?;
    config::save_pairing(&pairing)
}

/// Runs for good, starting again after a failure.
pub fn run(config: &Config, report: &dyn Report) {
    loop {
        let result = thread::scope(|s| {
            let (tx, rx) = mpsc::channel();
            s.spawn(move || serve(&config.hub, &config.tv, &rx, report));
            // Dropping the sender when the watch fails ends the thread above.
            s.spawn(move || {
                hub::watch(&config.hub, &|e| report(e), move |recognised| {
                    let _ = tx.send((Instant::now(), recognised));
                })
            })
            .join()
        });
        let error = match result {
            Ok(Ok(())) => "the USB watch ended".into(),
            Ok(Err(e)) => format!("{e:#}"),
            Err(_) => "crashed".into(),
        };
        report(Event::Restarting {
            module: "tv",
            error,
        });
        thread::sleep(RESTART);
    }
}

/// The screen's connection and whether it last worked.
struct Link<'a> {
    open: &'a dyn Fn() -> Result<Box<dyn Screen>>,
    screen: Option<Box<dyn Screen>>,
    reachable: Option<bool>,
}

impl<'a> Link<'a> {
    fn new(open: &'a dyn Fn() -> Result<Box<dyn Screen>>) -> Self {
        Link {
            open,
            screen: None,
            reachable: None,
        }
    }

    /// Uses the connection, opening it if needed. A failed one is dropped
    /// rather than reused.
    fn with<T>(&mut self, f: impl FnOnce(&mut dyn Screen) -> Result<T>) -> Result<T> {
        let mut screen = match self.screen.take() {
            Some(screen) => screen,
            None => (self.open)()?,
        };
        let done = f(screen.as_mut())?;
        self.screen = Some(screen);
        Ok(done)
    }

    fn keep_alive(&mut self, report: &dyn Report) {
        let result = self.with(|s| s.check());
        // A TV that is off is normal, so only changes are reported.
        if self.reachable != Some(result.is_ok()) {
            self.reachable = Some(result.is_ok());
            report(match result {
                Ok(()) => Event::TvConnected,
                Err(e) => Event::TvUnreachable(format!("{e:#}")),
            });
        }
    }

    fn show(&mut self) -> Result<Switched> {
        self.with(|s| s.show())
    }
}

fn serve(
    model: &Model,
    config: &TvConfig,
    presses: &Receiver<(Instant, Duration)>,
    report: &dyn Report,
) {
    let open = || screen::open(config);
    let mut link = Link::new(&open);
    link.keep_alive(report);
    loop {
        match presses.recv_timeout(KEEP_ALIVE) {
            Ok((at, recognised)) => report(match press(model, &mut link, report) {
                Ok(outcome) => Event::Followed {
                    outcome,
                    recognised,
                    answered: at.elapsed(),
                },
                Err(e) => Event::FollowFailed(format!("{e:#}")),
            }),
            Err(RecvTimeoutError::Timeout) => link.keep_alive(report),
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}

fn press(model: &Model, link: &mut Link, report: &dyn Report) -> Result<Switched> {
    let mut attempt = 1;
    loop {
        match link.show() {
            Ok(done) => return Ok(done),
            Err(e) if attempt == 3 => return Err(e),
            Err(e) => report(Event::Note(format!("attempt {attempt}: {e:#}"))),
        }
        attempt += 1;
        // The button may have been pressed again meanwhile.
        if hub::current_side(model)? != Side::Here {
            bail!("the hub has moved on");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use std::sync::Mutex;

    /// Answers until told not to.
    struct Fake(&'static Cell<bool>);
    impl Screen for Fake {
        fn check(&mut self) -> Result<()> {
            self.show().map(drop)
        }
        fn show(&mut self) -> Result<Switched> {
            match self.0.get() {
                true => Ok(Switched::Done),
                false => bail!("no answer"),
            }
        }
    }

    #[test]
    fn a_failed_connection_is_reopened_and_changes_are_reported_once() {
        let answers: &'static Cell<bool> = Box::leak(Box::new(Cell::new(true)));
        let opened = Cell::new(0);
        let open = || -> Result<Box<dyn Screen>> {
            opened.set(opened.get() + 1);
            Ok(Box::new(Fake(answers)))
        };
        let seen = Mutex::new(Vec::new());
        let report = |e: Event| seen.lock().unwrap().push(matches!(e, Event::TvConnected));
        let mut link = Link::new(&open);

        link.keep_alive(&report);
        link.keep_alive(&report);
        assert_eq!(link.show().unwrap(), Switched::Done);
        assert_eq!(opened.get(), 1);

        answers.set(false);
        assert!(link.show().is_err());
        link.keep_alive(&report);
        link.keep_alive(&report);
        answers.set(true);
        assert_eq!(link.show().unwrap(), Switched::Done);
        link.keep_alive(&report);
        assert_eq!(*seen.lock().unwrap(), [true, false, true]);
    }
}
