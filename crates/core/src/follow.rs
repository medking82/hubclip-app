//! Brings the screens to this computer's inputs when the hub button is pressed.
//!
//! The connection to the TV stays open, because opening one takes longer than
//! the switch itself.
use crate::Event;
use crate::config::{self, MonitorConfig, TvConfig};
use crate::detector::Side;
use crate::hub::{self, Model};
use crate::screen::{self, Press, Screen, Switched};
use crate::tv::Tv;
use crate::{
    live::{Live, Snapshot},
    resolver::Resolver,
    stop::Stop,
};
use anyhow::Result;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::thread;
use std::time::{Duration, Instant};

mod monitors;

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

/// Follows the current hub and screen settings, waiting when no screen is set up.
pub fn run(live: &Live, dir: &Path, report: &dyn Report) {
    let resolver = Resolver::default();
    live.run(&Stop::default(), settings, |settings, stop| {
        report(Event::TvStarting {
            follows: settings.as_ref().is_some_and(|(_, tv, _)| tv.is_some()),
        });
        if let Some((model, tv, monitors)) = settings {
            run_fixed(
                &model,
                live,
                stop,
                report,
                tv.as_ref().map(|config| {
                    let resolver = &resolver;
                    move |stop: &Stop| screen::open_stoppable(config, dir, resolver, stop)
                }),
                &monitors,
            );
        }
    });
}

type Settings = (Model, Option<TvConfig>, Vec<MonitorConfig>);

pub(crate) fn settings(snapshot: &Snapshot) -> Option<Settings> {
    let config = &snapshot.config;
    let tv = config.tv.enabled.then(|| config.tv.clone());
    let monitors: Vec<_> = config
        .monitors
        .iter()
        .filter(|m| m.enabled)
        .cloned()
        .collect();
    (tv.is_some() || !monitors.is_empty()).then(|| (config.hub.clone(), tv, monitors))
}

type OpenTv<'a> = dyn Fn(&Stop) -> Result<Box<dyn Screen>> + Sync + 'a;
type Pressed<'a> = dyn FnMut(Instant, Duration, u64) + 'a;

fn run_fixed(
    model: &Model,
    live: &Live,
    stop: &Stop,
    report: &dyn Report,
    open_tv: Option<impl Fn(&Stop) -> Result<Box<dyn Screen>> + Sync>,
    monitors: &[MonitorConfig],
) {
    let open_tv = open_tv.as_ref().map(|open| open as &OpenTv<'_>);
    let open_monitor = monitors::backend(monitors, report);
    let screens = Screens {
        tv: open_tv,
        monitors,
        open_monitor,
    };
    while !stop.is_stopped() {
        let attempt = stop.child();
        let result = dispatch(
            model,
            live,
            &attempt,
            report,
            &screens,
            |report, pressed| hub::watch(model, live, &attempt, report, pressed),
        );
        if stop.is_stopped() {
            return;
        }
        let error = match result {
            Ok(Ok(())) => "the USB watch ended".into(),
            Ok(Err(e)) => format!("{e:#}"),
            Err(_) => "crashed".into(),
        };
        report(Event::Restarting {
            module: if open_tv.is_some() { "tv" } else { "hub" },
            error,
        });
        if stop.wait(RESTART) {
            return;
        }
    }
}

struct Screens<'a> {
    tv: Option<&'a OpenTv<'a>>,
    monitors: &'a [MonitorConfig],
    open_monitor: Option<&'a monitors::Open<'a>>,
}

fn dispatch(
    model: &Model,
    live: &Live,
    stop: &Stop,
    report: &dyn Report,
    screens: &Screens<'_>,
    watch: impl FnOnce(&dyn Fn(Event), &mut Pressed<'_>) -> Result<()> + Send,
) -> thread::Result<Result<()>> {
    let latest = AtomicU64::new(0);
    thread::scope(|scope| {
        let tv = screens.tv.map(|open| {
            let (send, receive) = mpsc::channel();
            scope.spawn(move || serve(model, &|| open(stop), live, stop, receive, report));
            send
        });
        let monitors = screens.open_monitor.map(|open| {
            monitors::spawn(scope, screens.monitors, open, live, stop, &latest, report)
        });
        let following = live
            .asking
            .following(monitors.as_ref().and_then(|monitors| monitors.handler()));
        let latest = &latest;
        let presses = monitors.clone();
        let watched = scope
            .spawn(move || {
                watch(
                    &|event| {
                        if let Event::Side(side) = event {
                            live.asking.report_side(side);
                        }
                        if matches!(event, Event::Side(Side::Away))
                            || (model.link_product.is_none()
                                && matches!(event, Event::Side(Side::Absent)))
                        {
                            latest.fetch_add(1, Ordering::AcqRel);
                            live.asking.cancel_waiting();
                        }
                        report(event);
                    },
                    &mut |at, recognised, generation| {
                        let number = latest.fetch_add(1, Ordering::AcqRel) + 1;
                        live.asking.cancel_waiting();
                        if let Some(tv) = &tv {
                            let _ = tv.send((at, recognised, generation));
                        }
                        if let Some(monitors) = &presses {
                            monitors.press(monitors::Queued {
                                at,
                                recognised,
                                generation,
                                number,
                            });
                        }
                    },
                )
            })
            .join();
        stop.stop();
        drop(following);
        if let Some(monitors) = monitors {
            monitors.stopped(live);
        }
        watched
    })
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
}

fn serve(
    model: &Model,
    open: &dyn Fn() -> Result<Box<dyn Screen>>,
    live: &Live,
    stop: &Stop,
    presses: Receiver<(Instant, Duration, u64)>,
    report: &dyn Report,
) {
    let mut link = Link::new(open);
    if !stop.is_stopped() {
        link.keep_alive(report);
    }
    let mut checked = Instant::now();
    while !stop.is_stopped() {
        match presses.recv_timeout(KEEP_ALIVE.saturating_sub(checked.elapsed())) {
            Ok((at, recognised, generation)) => {
                if let Some(result) = press(model, &mut link, live, stop, generation, report) {
                    report(match result {
                        Ok(outcome) => Event::Followed {
                            outcome,
                            recognised,
                            answered: at.elapsed(),
                        },
                        Err(e) => Event::FollowFailed(format!("{e:#}")),
                    });
                }
                checked = Instant::now();
            }
            Err(RecvTimeoutError::Timeout) => {
                if checked.elapsed() >= KEEP_ALIVE && !stop.is_stopped() {
                    link.keep_alive(report);
                    checked = Instant::now();
                }
            }
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}

fn press(
    model: &Model,
    link: &mut Link,
    live: &Live,
    stop: &Stop,
    generation: u64,
    report: &dyn Report,
) -> Option<Result<Switched>> {
    for attempt in 1..=3 {
        if stop.is_stopped() || !live.can_follow(generation) {
            return None;
        }
        let result = link.with(|screen| screen.show_following(Press::new(live, generation)));
        if stop.is_stopped() || !live.can_follow(generation) {
            return None;
        }
        match result {
            Ok(done) => return done.map(Ok),
            Err(e) if attempt == 3 => return Some(Err(e)),
            Err(e) => report(Event::Note(format!("attempt {attempt}: {e:#}"))),
        }
        // The button may have been pressed again meanwhile.
        match hub::current_side(model) {
            Ok(Side::Here) => {}
            Ok(_) => return Some(Err(anyhow::anyhow!("the hub has moved on"))),
            Err(e) => return Some(Err(e)),
        }
    }
    unreachable!()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use std::sync::Mutex;

    /// Answers until told not to.
    struct Fake(std::rc::Rc<Cell<bool>>);
    impl Screen for Fake {
        fn check(&mut self) -> Result<()> {
            self.show().map(drop)
        }
        fn show(&mut self) -> Result<Switched> {
            match self.0.get() {
                true => Ok(Switched::Done),
                false => anyhow::bail!("no answer"),
            }
        }
    }

    #[test]
    fn reading_the_pause_state_does_not_wait_for_a_hung_tv() {
        struct HangingTv(mpsc::Sender<()>, Receiver<()>);
        impl Screen for HangingTv {
            fn check(&mut self) -> Result<()> {
                Ok(())
            }
            fn show(&mut self) -> Result<Switched> {
                self.0.send(()).unwrap();
                self.1.recv_timeout(Duration::from_secs(5)).unwrap();
                Ok(Switched::Done)
            }
        }

        let live = Live::default();
        let generation = live.pause_state().generation;
        let (started, switching) = mpsc::channel();
        let (release, wait) = mpsc::channel();
        let (read, state) = mpsc::channel();
        let second = Duration::from_secs(1);
        thread::scope(|scope| {
            let live = &live;
            let screen = scope.spawn(move || {
                HangingTv(started, wait).show_following(Press::new(live, generation))
            });
            switching.recv_timeout(second).unwrap();
            scope.spawn(move || read.send(live.pause_state().generation).unwrap());
            let observed = state.recv_timeout(second);
            let (paused, guard) = mpsc::channel();
            scope.spawn(move || paused.send(live.pause()).unwrap());
            let deadline = Instant::now() + second;
            while live.can_follow(generation) && Instant::now() < deadline {
                thread::yield_now();
            }
            let invalidated = !live.can_follow(generation);
            let returned_early = guard.try_recv().is_ok();
            release.send(()).unwrap();

            assert_eq!(screen.join().unwrap().unwrap(), Some(Switched::Done));
            assert_eq!(observed.unwrap(), generation);
            assert!(invalidated);
            assert!(!returned_early);
            let pause = guard.recv_timeout(second).unwrap();
            let during = live.pause_state().generation;
            assert!(live.while_following(during, || ()).is_none());
            drop(pause);
            assert!(live.while_following(during, || ()).is_none());
        });
    }

    #[test]
    fn a_queued_press_cannot_switch_during_or_after_a_pause() {
        let live = Live::default();
        let stop = Stop::default();
        let model = Model::default();
        let opens = Cell::new(0);
        let open = || -> Result<Box<dyn Screen>> {
            opens.set(opens.get() + 1);
            Ok(Box::new(Fake(std::rc::Rc::new(Cell::new(true)))))
        };
        let mut link = Link::new(&open);
        let generation = live.pause_state().generation;
        let pause = live.pause();
        let report = |_: Event| {};
        assert!(press(&model, &mut link, &live, &stop, generation, &report).is_none());
        drop(pause);
        assert!(press(&model, &mut link, &live, &stop, generation, &report).is_none());
        assert_eq!(opens.get(), 0);
        let new_generation = live.pause_state().generation;
        assert!(
            press(&model, &mut link, &live, &stop, new_generation, &report)
                .unwrap()
                .is_ok()
        );
    }

    #[test]
    fn a_pause_during_reconnection_invalidates_the_press() {
        struct NoSwitch;
        impl Screen for NoSwitch {
            fn check(&mut self) -> Result<()> {
                Ok(())
            }
            fn show(&mut self) -> Result<Switched> {
                panic!("the old press reached the screen")
            }
        }

        let live = Live::default();
        let opens = Cell::new(0);
        let open = || -> Result<Box<dyn Screen>> {
            opens.set(opens.get() + 1);
            drop(live.pause());
            Ok(Box::new(NoSwitch))
        };
        let generation = live.pause_state().generation;
        assert!(
            press(
                &Model::default(),
                &mut Link::new(&open),
                &live,
                &Stop::default(),
                generation,
                &|_| {},
            )
            .is_none()
        );
        assert_eq!(opens.get(), 1);
    }

    #[test]
    fn a_failed_connection_is_reopened_and_changes_are_reported_once() {
        let answers = std::rc::Rc::new(Cell::new(true));
        let opened = Cell::new(0);
        let open = || -> Result<Box<dyn Screen>> {
            opened.set(opened.get() + 1);
            Ok(Box::new(Fake(answers.clone())))
        };
        let seen = Mutex::new(Vec::new());
        let report = |e: Event| seen.lock().unwrap().push(matches!(e, Event::TvConnected));
        let mut link = Link::new(&open);

        link.keep_alive(&report);
        link.keep_alive(&report);
        assert_eq!(link.with(|screen| screen.show()).unwrap(), Switched::Done);
        assert_eq!(opened.get(), 1);

        answers.set(false);
        assert!(link.with(|screen| screen.show()).is_err());
        link.keep_alive(&report);
        link.keep_alive(&report);
        answers.set(true);
        assert_eq!(link.with(|screen| screen.show()).unwrap(), Switched::Done);
        link.keep_alive(&report);
        assert_eq!(*seen.lock().unwrap(), [true, false, true]);
    }
}

#[cfg(test)]
#[path = "follow/monitor_tests.rs"]
mod monitor_tests;

#[cfg(test)]
#[path = "follow/asking_tests.rs"]
mod asking_tests;
