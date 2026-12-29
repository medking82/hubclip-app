use super::{Open, Queue, Work, switch};
use crate::asking::{Answer, Incoming};
use crate::config::MonitorConfig;
use crate::detector::Side;
use crate::live::Live;
use crate::monitor::{Ignored, Unconfirmed};
use crate::screen::{Press, Switched};
use crate::stop::Stop;
use std::cell::Cell;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

pub(super) struct Asked {
    incoming: Incoming,
    generation: u64,
    hub_return_or_stop_revision: u64,
    finished: AtomicBool,
}

impl Asked {
    pub(super) fn answer(&self, live: &Live, answer: Answer) {
        if !self.finished.swap(true, Ordering::AcqRel) {
            live.asking
                .reply(self.incoming.link, self.incoming.request.number, answer);
        }
    }

    fn invalid(&self, live: &Live, stop: &Stop) -> Option<&'static str> {
        if self.finished.load(Ordering::Acquire) {
            return Some("a newer request replaced this one");
        }
        if stop.is_stopped() {
            return Some("monitor following stopped");
        }
        if !live.asking.current_link(self.incoming.link) {
            return Some("the link ended");
        }
        if Instant::now() >= self.incoming.deadline {
            return Some("the request expired");
        }
        let (side, revision) = live.asking.side();
        if revision != self.hub_return_or_stop_revision {
            return Some(match side {
                Some(Side::Here) => "the hub is here",
                None => "monitor following stopped",
                _ => "the hub returned",
            });
        }
        (!live.can_follow(self.generation)).then_some("following was paused")
    }

    pub(super) fn run(&self, config: &MonitorConfig, open: &Open<'_>, live: &Live, stop: &Stop) {
        let still_current = || self.invalid(live, stop).is_none();
        let press = Press::new(live, self.generation).while_current(&still_current);
        let answer = catch_unwind(AssertUnwindSafe(|| {
            let wanted = MonitorConfig {
                input: self.incoming.request.input,
                ..config.clone()
            };
            let sent = Cell::new(false);
            match switch(&wanted, open, press, Some(&sent)) {
                None => Answer::refused(
                    self.invalid(live, stop)
                        .unwrap_or("the switch was canceled"),
                ),
                Some(Ok(Switched::Done)) => Answer::Switched,
                Some(Ok(Switched::AlreadyThere)) => Answer::AlreadyThere,
                Some(Ok(Switched::TvOff)) => Answer::Failed("the monitor is off".into()),
                Some(Err(error)) if error.is::<Unconfirmed>() => Answer::Unconfirmed,
                Some(Err(error)) if error.is::<Ignored>() => {
                    Answer::Failed("the monitor ignored the switch".into())
                }
                Some(Err(_)) if sent.get() => Answer::Failed("the monitor write failed".into()),
                Some(Err(_)) => Answer::Failed("could not open or read the monitor".into()),
            }
        }))
        .unwrap_or_else(|_| Answer::Failed("the monitor worker crashed".into()));
        self.answer(live, answer);
    }
}

fn side_refusal(side: Option<Side>) -> Option<&'static str> {
    match side {
        Some(Side::Here) => Some("the hub is here"),
        Some(Side::Away | Side::Absent) => None,
        None => Some("the hub side is unknown"),
    }
}

pub(super) fn enqueue(live: &Live, stop: &Stop, queues: &[Queue], incoming: Incoming) {
    let refuse = |reason| {
        live.asking.reply(
            incoming.link,
            incoming.request.number,
            Answer::refused(reason),
        )
    };
    let mut matches = queues
        .iter()
        .filter(|queue| incoming.request.matches(&queue.config, queues.len()));
    let Some(queue) = matches.next() else {
        return refuse("no enabled monitor matches");
    };
    if matches.next().is_some() {
        return refuse("more than one enabled monitor matches");
    }
    let (side, hub_return_or_stop_revision) = live.asking.side();
    if let Some(reason) = side_refusal(side) {
        return refuse(reason);
    }
    let pause = live.pause_state();
    if pause.held {
        return refuse("following is paused");
    }
    if incoming.request.input == queue.config.input {
        return refuse("that input is used by this computer");
    }

    let asked = Arc::new(Asked {
        incoming,
        generation: pause.generation,
        hub_return_or_stop_revision,
        finished: AtomicBool::new(false),
    });
    let mut slot = queue.asked.lock().unwrap();
    if let Some(reason) = asked.invalid(live, stop) {
        return asked.answer(live, Answer::refused(reason));
    }
    if let Some(old) = slot.replace(asked.clone()) {
        old.answer(live, Answer::refused("a newer request replaced this one"));
    }
    if queue.send.send(Work::Asked(asked.clone())).is_err() {
        asked.answer(live, Answer::refused("monitor following stopped"));
    }
}
