//! Hands monitor requests, and news of the hub leaving, between the clipboard
//! link and the screen workers.
use crate::config::MonitorConfig;
use crate::detector::Side;
use crate::live::Live;
use crate::screen::Press;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, Weak, mpsc::Sender};
use std::thread::{self, Thread};
use std::time::{Duration, Instant};

pub(crate) const CAPABILITY: &[u8] = b"hubclip:switch-monitor:1";
const TIME: Duration = Duration::from_secs(5);

#[derive(Serialize, Deserialize)]
pub(crate) struct Request {
    pub(crate) number: u64,
    pub(crate) maker: String,
    pub(crate) serial: u32,
    pub(crate) serial_text: Option<String>,
    pub(crate) enabled: usize,
    pub(crate) input: u8,
}

impl Request {
    pub(crate) fn new(config: &MonitorConfig, enabled: usize) -> Self {
        Self {
            number: 0,
            maker: config.maker.clone(),
            serial: config.serial,
            serial_text: config.serial_text.clone(),
            enabled,
            input: config.input,
        }
    }

    pub(crate) fn matches(&self, config: &MonitorConfig, enabled: usize) -> bool {
        if self.maker != config.maker {
            return false;
        }
        same_serial(
            self.serial,
            self.serial_text.as_deref(),
            config.serial,
            config.serial_text.as_deref(),
        )
        .unwrap_or(enabled == 1 && self.enabled == 1)
    }
}

/// None means neither kind of serial can be compared.
pub(crate) fn same_serial(
    number: u32,
    text: Option<&str>,
    other_number: u32,
    other_text: Option<&str>,
) -> Option<bool> {
    let number = usable_number(number)
        .zip(usable_number(other_number))
        .map(|(a, b)| a == b);
    let text = usable_text(text)
        .zip(usable_text(other_text))
        .map(|(a, b)| a == b);
    match (number, text) {
        (None, None) => None,
        _ => Some(number.unwrap_or(true) && text.unwrap_or(true)),
    }
}

fn usable_number(number: u32) -> Option<u32> {
    (!matches!(number, 0 | 1 | 0x01010101 | 0xFFFFFFFF)).then_some(number)
}

fn usable_text(text: Option<&str>) -> Option<&str> {
    let text = text?.trim();
    let mut chars = text.chars();
    let first = chars.next()?;
    chars.any(|ch| ch != first).then_some(text)
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum Answer {
    Switched,
    AlreadyThere,
    Unconfirmed,
    Refused(String),
    Failed(String),
}

impl Answer {
    pub(crate) fn refused(reason: &str) -> Self {
        Self::Refused(reason.into())
    }

    fn clean(&mut self) {
        if let Self::Refused(reason) | Self::Failed(reason) = self {
            reason.retain(|ch| ch.is_ascii_graphic() || ch == ' ');
            reason.truncate(120);
            if reason.trim().is_empty() {
                *reason = "no reason given".into();
            }
        }
    }
}

pub(crate) enum Outgoing {
    /// The hub left this computer at that time.
    HubLeft(Instant),
    Ask(Request, Instant),
    Answer(u64, Answer),
}

pub(crate) struct Incoming {
    pub(crate) link: u64,
    pub(crate) request: Request,
    pub(crate) deadline: Instant,
}

pub(crate) type Handler = dyn Fn(&Live, Incoming) + Send + Sync;

struct Pending {
    thread: Thread,
    answer: Option<Answer>,
}

struct Connected {
    number: u64,
    send: Option<Sender<Outgoing>>,
    waiting: HashMap<u64, Pending>,
}

impl Drop for Connected {
    fn drop(&mut self) {
        for waiter in self.waiting.values() {
            waiter.thread.unpark();
        }
    }
}

impl State {
    fn link(&mut self, number: u64) -> Option<&mut Connected> {
        self.links.iter_mut().find(|link| link.number == number)
    }
}

#[derive(Default)]
struct State {
    number: u64,
    /// The latest last. More than one remembered computer can run at once.
    links: Vec<Connected>,
    handler: Option<Arc<Handler>>,
    side: Option<Side>,
    /// When a linked computer last told that the hub had left it.
    other_left: Option<Instant>,
    /// The USB watcher, to be woken by that.
    watcher: Option<Weak<Thread>>,
    hub_return_or_stop_revision: u64,
    press_revision: u64,
}

pub(crate) struct Asking {
    state: Mutex<State>,
    time: Duration,
}

impl Default for Asking {
    fn default() -> Self {
        Self::with_time(TIME)
    }
}

impl Asking {
    pub(crate) fn with_time(time: Duration) -> Self {
        Self {
            state: Mutex::default(),
            time,
        }
    }

    pub(crate) fn linked(&self, send: Option<Sender<Outgoing>>) -> Link<'_> {
        let mut state = self.state.lock().unwrap();
        state.number += 1;
        let number = state.number;
        state.links.push(Connected {
            number,
            send,
            waiting: HashMap::new(),
        });
        Link(self, number)
    }

    pub(crate) fn following(&self, handler: Option<Arc<Handler>>) -> Following<'_> {
        self.state.lock().unwrap().handler = handler;
        Following(self)
    }

    pub(crate) fn report_side(&self, side: Side) {
        let mut state = self.state.lock().unwrap();
        if side == Side::Here && state.side != Some(Side::Here) {
            state.hub_return_or_stop_revision += 1;
        }
        if side != Side::Here && state.side == Some(Side::Here) {
            let now = Instant::now();
            for send in state.links.iter().filter_map(|link| link.send.as_ref()) {
                let _ = send.send(Outgoing::HubLeft(now));
            }
        }
        state.side = Some(side);
    }

    /// The returned guard keeps the calling thread the one that is woken.
    pub(crate) fn watching(&self) -> Arc<Thread> {
        let watcher = Arc::new(thread::current());
        self.state.lock().unwrap().watcher = Some(Arc::downgrade(&watcher));
        watcher
    }

    pub(crate) fn hub_left_other(&self) {
        let mut state = self.state.lock().unwrap();
        state.other_left = Some(Instant::now());
        if let Some(watcher) = state.watcher.as_ref().and_then(Weak::upgrade) {
            watcher.unpark();
        }
    }

    pub(crate) fn other_left(&self) -> Option<Instant> {
        self.state.lock().unwrap().other_left
    }

    pub(crate) fn side(&self) -> (Option<Side>, u64) {
        let state = self.state.lock().unwrap();
        (state.side, state.hub_return_or_stop_revision)
    }

    pub(crate) fn cancel_waiting(&self) {
        let mut state = self.state.lock().unwrap();
        state.press_revision += 1;
        for link in &mut state.links {
            for (_, waiter) in link.waiting.drain() {
                waiter.thread.unpark();
            }
        }
    }

    pub(crate) fn can_ask(&self) -> bool {
        let state = self.state.lock().unwrap();
        state.links.iter().any(|link| link.send.is_some())
    }

    pub(crate) fn current_link(&self, number: u64) -> bool {
        self.state.lock().unwrap().link(number).is_some()
    }

    pub(crate) fn incoming(&self, live: &Live, link: u64, request: Request) {
        let deadline = Instant::now() + self.time;
        let handler = {
            let mut state = self.state.lock().unwrap();
            if state.link(link).is_none() {
                return;
            }
            state.handler.clone()
        };
        if let Some(handler) = handler {
            handler(
                live,
                Incoming {
                    link,
                    request,
                    deadline,
                },
            );
        } else {
            self.reply(
                link,
                request.number,
                Answer::refused("no enabled monitor is following"),
            );
        }
    }

    pub(crate) fn reply(&self, link: u64, number: u64, answer: Answer) {
        let mut state = self.state.lock().unwrap();
        if let Some(current) = state.link(link)
            && let Some(send) = &current.send
        {
            let _ = send.send(Outgoing::Answer(number, answer));
        }
    }

    pub(crate) fn received(&self, link: u64, number: u64, answer: Answer) {
        let mut state = self.state.lock().unwrap();
        if let Some(current) = state.link(link)
            && let Some(waiter) = current.waiting.get_mut(&number)
            && waiter.answer.is_none()
        {
            waiter.answer = Some(answer);
            waiter.thread.unpark();
        }
    }

    pub(crate) fn waiting(&self, link: u64, number: u64) -> bool {
        self.state
            .lock()
            .unwrap()
            .link(link)
            .is_some_and(|current| current.waiting.contains_key(&number))
    }

    /// The press owner wakes us when the hub moves or the worker stops.
    pub(crate) fn ask(
        &self,
        mut request: Request,
        press: Press<'_>,
    ) -> Option<Result<Answer, &'static str>> {
        let revision = self.state.lock().unwrap().press_revision;
        if !press.counts() {
            return None;
        }
        let deadline = Instant::now() + self.time;
        let (link, number) = {
            let mut state = self.state.lock().unwrap();
            if state.press_revision != revision {
                return None;
            }
            state.number += 1;
            request.number = state.number;
            let number = request.number;
            if state.links.is_empty() {
                return Some(Err("the other computer is not linked"));
            }
            // The one linked last, if several could do it.
            let able = |link: &&mut Connected| link.send.is_some();
            let link = state.links.iter_mut().rev().find(able);
            let Some((link, send)) = link.and_then(|link| {
                let send = link.send.clone()?;
                Some((link, send))
            }) else {
                return Some(Err("the other computer does not support monitor requests"));
            };
            link.waiting.insert(
                number,
                Pending {
                    thread: thread::current(),
                    answer: None,
                },
            );
            if send.send(Outgoing::Ask(request, deadline)).is_err() {
                link.waiting.remove(&number);
                return Some(Err("the link ended"));
            }
            (link.number, number)
        };
        let _pending = Waiting {
            asking: self,
            link,
            number,
        };
        while press.counts() {
            let mut state = self.state.lock().unwrap();
            let Some(current) = state.link(link) else {
                return Some(Err("the link ended"));
            };
            let delay = deadline.saturating_duration_since(Instant::now());
            if delay.is_zero() {
                return Some(Err("the other computer did not answer in time"));
            }
            let waiter = current.waiting.get_mut(&number)?;
            if let Some(mut answer) = waiter.answer.take() {
                // Remove it before another answer can take its place.
                current.waiting.remove(&number);
                drop(state);
                answer.clean();
                return Some(Ok(answer));
            }
            drop(state);
            thread::park_timeout(delay);
        }
        None
    }
}

struct Waiting<'a> {
    asking: &'a Asking,
    link: u64,
    number: u64,
}

impl Drop for Waiting<'_> {
    fn drop(&mut self) {
        if let Some(link) = self.asking.state.lock().unwrap().link(self.link) {
            link.waiting.remove(&self.number);
        }
    }
}

pub(crate) struct Link<'a>(&'a Asking, pub(crate) u64);

impl Drop for Link<'_> {
    fn drop(&mut self) {
        let mut state = self.0.state.lock().unwrap();
        state.links.retain(|link| link.number != self.1);
    }
}

pub(crate) struct Following<'a>(&'a Asking);

impl Drop for Following<'_> {
    fn drop(&mut self) {
        let mut state = self.0.state.lock().unwrap();
        state.handler = None;
        state.side = None;
        state.hub_return_or_stop_revision += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::channel;

    #[test]
    fn a_second_link_leaves_the_first_one_working() {
        let asking = Asking::default();
        let (send, first) = channel();
        let one = asking.linked(Some(send));
        let two = asking.linked(None);
        assert!(asking.can_ask() && asking.current_link(one.1) && asking.current_link(two.1));
        asking.reply(one.1, 7, Answer::Switched);
        assert!(matches!(
            first.try_recv(),
            Ok(Outgoing::Answer(7, Answer::Switched))
        ));
        let number = one.1;
        drop(two);
        assert!(asking.can_ask() && asking.current_link(number));
        drop(one);
        assert!(!asking.can_ask() && !asking.current_link(number));
    }
}
