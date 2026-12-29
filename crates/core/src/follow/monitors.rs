use crate::Event;
use crate::asking::{Answer, Handler, Request};
use crate::config::MonitorConfig;
use crate::live::Live;
use crate::monitor::{Ignored, Unconfirmed};
use crate::screen::{Press, Screen, Switched};
use crate::stop::Stop;
use anyhow::Result;
use std::cell::Cell;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::thread::Scope;
use std::time::{Duration, Instant};

use super::Report;

mod asked;
use asked::{Asked, enqueue};

pub(super) type Open<'a> =
    dyn Fn(&MonitorConfig, Press<'_>) -> Result<Option<Box<dyn Screen>>> + Sync + 'a;

#[derive(Clone, Copy)]
pub(super) struct Queued {
    pub(super) at: Instant,
    pub(super) recognised: Duration,
    pub(super) generation: u64,
    pub(super) number: u64,
}

pub(super) fn backend(
    configs: &[MonitorConfig],
    report: &dyn Report,
) -> Option<&'static Open<'static>> {
    #[cfg(target_os = "linux")]
    {
        let _ = (configs, report);
        Some(&open_linux)
    }
    #[cfg(not(target_os = "linux"))]
    {
        for config in configs {
            report(Event::Note(format!(
                "monitor {}: monitors are not supported on this system yet",
                label(config)
            )));
        }
        None
    }
}

#[cfg(target_os = "linux")]
fn open_linux(config: &MonitorConfig, press: Press<'_>) -> Result<Option<Box<dyn Screen>>> {
    use crate::monitor::{Found, Monitor, find_monitor, linux};
    use anyhow::bail;
    use std::path::Path;

    let listed = linux::list_monitors(Path::new(linux::DRM_DIR))?;
    let identities: Vec<_> = listed
        .iter()
        .map(|monitor| monitor.identity.clone())
        .collect();
    let index = match find_monitor(&config.identity(), &identities) {
        Found::One(index) => index,
        Found::Missing => bail!("the monitor was not found"),
        Found::Ambiguous => bail!("more than one monitor has this identity"),
    };
    if !press.counts() {
        return Ok(None);
    }
    let connection = linux::open_monitor(&listed[index], Path::new(linux::DEVICE_DIR))?;
    Ok(Some(Box::new(Monitor::new(connection, config.input))))
}

enum Work {
    Press(Queued),
    Asked(Arc<Asked>),
}

struct Queue {
    config: MonitorConfig,
    send: Sender<Work>,
    asked: Mutex<Option<Arc<Asked>>>,
}

#[derive(Clone)]
pub(super) struct Workers {
    queues: Arc<Vec<Queue>>,
    stop: Stop,
}

impl Workers {
    pub(super) fn press(&self, press: Queued) {
        for queue in &*self.queues {
            let _ = queue.send.send(Work::Press(press));
        }
    }

    pub(super) fn stopped(&self, live: &Live) {
        for queue in &*self.queues {
            if let Some(asked) = queue.asked.lock().unwrap().take() {
                asked.answer(live, Answer::refused("monitor following stopped"));
            }
        }
    }

    pub(super) fn handler(&self) -> Option<Arc<Handler>> {
        if self.queues.is_empty() {
            return None;
        }
        let queues = self.queues.clone();
        let stop = self.stop.clone();
        Some(Arc::new(move |live, incoming| {
            enqueue(live, &stop, &queues, incoming);
        }))
    }
}

pub(super) fn spawn<'scope>(
    scope: &'scope Scope<'scope, '_>,
    configs: &'scope [MonitorConfig],
    open: &'scope Open<'scope>,
    live: &'scope Live,
    stop: &'scope Stop,
    latest: &'scope AtomicU64,
    report: &'scope dyn Report,
) -> Workers {
    let enabled = configs.len();
    let queues = configs
        .iter()
        .map(|config| {
            let (send, receive) = mpsc::channel();
            scope.spawn(move || {
                let _wake_on_stop = stop.wake_thread();
                let label = label(config);
                let mut peer_first = false;
                for work in receive {
                    let queued = match work {
                        Work::Press(queued) => queued,
                        Work::Asked(asked) => {
                            asked.run(config, open, live, stop);
                            continue;
                        }
                    };
                    let still_current =
                        || !stop.is_stopped() && latest.load(Ordering::Acquire) == queued.number;
                    let press = Press::new(live, queued.generation).while_current(&still_current);
                    if !press.counts() {
                        continue;
                    }
                    let handled = catch_unwind(AssertUnwindSafe(|| {
                        let attempted = follow(config, open, live, press, enabled, &mut peer_first);
                        if let Some(text) = attempted.filter(|_| press.counts()) {
                            report(Event::Note(format!(
                                "monitor {label}: {text}, {} ms after the press",
                                (queued.recognised + queued.at.elapsed()).as_millis()
                            )));
                        }
                    }));
                    if handled.is_err() {
                        report(Event::Restarting {
                            module: "monitor",
                            error: format!(
                                "{label} crashed, {} ms after the press",
                                (queued.recognised + queued.at.elapsed()).as_millis()
                            ),
                        });
                    }
                }
            });
            Queue {
                config: config.clone(),
                send,
                asked: Mutex::default(),
            }
        })
        .collect();
    Workers {
        queues: Arc::new(queues),
        stop: stop.clone(),
    }
}

fn label(config: &MonitorConfig) -> String {
    config.identity().label()
}

fn follow(
    config: &MonitorConfig,
    open: &Open<'_>,
    live: &Live,
    press: Press<'_>,
    enabled: usize,
    peer_first: &mut bool,
) -> Option<String> {
    let ask = || -> Option<Result<(&'static str, bool), String>> {
        let answer = live.asking.ask(Request::new(config, enabled), press)?;
        if !press.counts() {
            return None;
        }
        Some(match answer {
            Ok(Answer::Switched) => Ok(("switched by the other computer", true)),
            Ok(Answer::AlreadyThere) => Ok(("already on this input", false)),
            Ok(Answer::Unconfirmed) => {
                let input = open(config, press).and_then(|screen| {
                    screen
                        .filter(|_| press.counts())
                        .map(|mut screen| screen.read_input())
                        .transpose()
                });
                if !press.counts() {
                    return None;
                }
                if matches!(input, Ok(Some(input)) if input == config.input) {
                    Ok(("switched by the other computer", true))
                } else {
                    Err("the other computer sent the switch but it was not confirmed".into())
                }
            }
            Ok(Answer::Refused(reason)) => Err(format!("the other computer refused: {reason}")),
            Ok(Answer::Failed(reason)) => Err(format!("the other computer failed: {reason}")),
            Err(reason) => Err(reason.into()),
        })
    };
    let mut peer_error = None;
    if *peer_first && live.asking.can_ask() {
        match ask()? {
            Ok((text, _)) => return Some(text.into()),
            Err(error) => peer_error = Some(error),
        }
    }

    let here = match catch_unwind(AssertUnwindSafe(|| switch(config, open, press, None))) {
        Ok(result) => result?,
        Err(_) if peer_error.is_some() || live.asking.can_ask() => {
            Err(anyhow::anyhow!("the monitor worker crashed"))
        }
        Err(panic) => resume_unwind(panic),
    };
    match here {
        Ok(Switched::Done) => {
            *peer_first = false;
            Some("switched".into())
        }
        Ok(Switched::AlreadyThere) => Some("already on this input".into()),
        Ok(Switched::TvOff) => Some("screen is off".into()),
        Err(here) => {
            let error = match peer_error {
                Some(error) => error,
                None => match ask()? {
                    Ok((text, learned)) => {
                        if learned {
                            *peer_first = true;
                        }
                        return Some(text.into());
                    }
                    Err(error) => error,
                },
            };
            Some(format!("could not switch: {here:#}; {error}"))
        }
    }
}

fn switch(
    config: &MonitorConfig,
    open: &Open<'_>,
    press: Press<'_>,
    sent: Option<&Cell<bool>>,
) -> Option<Result<Switched>> {
    let press = sent.map_or(press, |sent| press.track_send(sent));
    for attempt in 1..=3 {
        if !press.counts() {
            return None;
        }
        let result = open(config, press).and_then(|screen| match screen {
            Some(mut screen) if press.counts() => screen.show_following(press),
            _ => Ok(None),
        });
        if !press.counts() {
            return None;
        }
        match result {
            Ok(outcome) => return outcome.map(Ok),
            Err(error)
                if attempt == 3
                    || error.is::<Ignored>()
                    || error.is::<Unconfirmed>()
                    || sent.is_some_and(Cell::get) =>
            {
                return Some(Err(error));
            }
            Err(_) => {}
        }
    }
    unreachable!()
}
