//! The wizard's steps, the same for every system's window.
mod monitors;
mod store;
mod system;
mod view;
mod work;

#[cfg(test)]
mod tests;

use monitors::{MonitorError, MonitorSetup, MonitorTarget};
pub use store::Store;
pub use view::{Ask, Digits, Done, Item, Step, Trouble, View};

use crate::detector::Side;
use crate::discover::FALLBACK_NAME;
use crate::hub::Model;
use crate::learn::{Learned, Progress};
use crate::local::{ScreenId, ScreenInfo};
use crate::monitor::{Identity, ReadOnly};
use crate::nearby::Peer;
use crate::pairing::{Offer, Status as OfferStatus};
use crate::stop::Stop;
use crate::trial::Trial;
use crate::tv::Pairing;
use anyhow::Result;
use std::net::IpAddr;
use std::sync::{Arc, Mutex, Once, mpsc};
use std::thread;
use std::time::{Duration, Instant};

const WINDOW_GONE: Duration = Duration::from_secs(15);
const POLL: Duration = Duration::from_millis(50);

#[derive(Clone)]
struct Target {
    host: String,
    name: String,
}

impl Target {
    fn new(host: String, name: Option<String>) -> Self {
        Self {
            name: name.unwrap_or_else(|| FALLBACK_NAME.into()),
            host,
        }
    }

    /// None if only the address is known.
    fn known_name(&self) -> Option<&str> {
        Some(self.name.as_str()).filter(|name| *name != FALLBACK_NAME)
    }
}

#[derive(Default)]
struct Present {
    target: Option<Target>,
    input: Option<u8>,
    hub: Option<Model>,
    peer: Option<String>,
    paired: bool,
    screens: Vec<ScreenInfo>,
    done: Done,
}

struct Connected {
    pairing: Pairing,
    address: Option<IpAddr>,
    input: Option<u8>,
}

#[derive(Clone)]
struct Draft {
    target: Target,
    address: Option<IpAddr>,
    pairing: Arc<Pairing>,
    on_screen: Option<u8>,
}

struct Joined {
    target: Option<Target>,
    hub: bool,
    peer: Peer,
}

trait InputTrial: Send {
    fn start(&mut self, hdmi: u8) -> Result<()>;
    fn seconds_left(&self) -> u64;
    fn confirm(&mut self) -> Result<bool>;
    fn restore(&mut self) -> Result<()>;
}

impl InputTrial for Trial {
    fn start(&mut self, hdmi: u8) -> Result<()> {
        self.start(hdmi)
    }

    fn seconds_left(&self) -> u64 {
        self.seconds_left()
    }

    fn confirm(&mut self) -> Result<bool> {
        self.confirm()
    }

    fn restore(&mut self) -> Result<()> {
        self.restore()
    }
}

trait Host: Send + Sync {
    fn now(&self) -> Instant;
    fn present(&self) -> Present;
    fn needed(&self) -> bool;
    fn mark(&self, finished: bool) -> Result<()>;

    fn find(&self) -> Result<Vec<Target>>;
    fn list_monitors(&self) -> Vec<MonitorTarget>;
    fn open_monitor(&self, target: &MonitorTarget) -> Result<ReadOnly, MonitorError>;
    fn save_monitor(&self, id: &Identity, input: u8) -> Result<()>;
    fn wait_for_monitor(&self, stop: &Stop, time: Duration) -> bool {
        stop.wait(time)
    }
    fn connect(
        &self,
        target: &Target,
        reuse: bool,
        stop: &Stop,
        prompt: &dyn Fn(),
    ) -> Result<Connected, Trouble>;
    fn trial(&self, target: &Target, pairing: Arc<Pairing>) -> Box<dyn InputTrial>;
    /// `address` is where the TV was found just now.
    fn save_input(
        &self,
        target: &Target,
        address: Option<IpAddr>,
        hdmi: u8,
        pairing: &Pairing,
    ) -> Result<()>;

    fn pause_for_learning(&self) -> Box<dyn Send>;
    fn learn(&self, stop: &Stop, report: &mut dyn FnMut(Progress)) -> Result<Option<Learned>>;
    fn save_hub(&self, hub: &Model) -> Result<()>;

    fn show(&self, offer: &Offer, present: &Present, stop: &Stop) -> Result<Option<Peer>>;
    fn join(&self, digits: &Digits, stop: &Stop) -> Result<Joined, Trouble>;
}

pub struct Wizard {
    inner: Arc<Inner>,
    watchdog: Once,
}

struct Inner {
    host: Arc<dyn Host>,
    state: Mutex<Session>,
    /// The next trial cannot start until the old one has restored the picture.
    tv_work: Mutex<()>,
    monitor_work: Mutex<()>,
    learning: Mutex<()>,
}

#[derive(Default)]
struct Session {
    view: View,
    seen: Option<Instant>,
    stop: Stop,
    busy: bool,
    found: Vec<Target>,
    selected: Option<Target>,
    draft: Option<Draft>,
    learned: Option<Model>,
    offer: Option<Arc<Offer>>,
    confirm: Option<mpsc::Sender<()>>,
    input: Option<u8>,
    saved_tv: Option<String>,
    saved_this_tv: bool,
    monitors: MonitorSetup,
    check_after_screens: bool,
    /// Joining asks no TV or monitor for anything.
    only_links: bool,
}

impl Session {
    fn open(present: Present) -> Self {
        Self {
            view: View {
                done: present.done,
                replug: present.hub.is_some_and(|hub| hub.replug_counts),
                tv: present.target.as_ref().map(|tv| tv.name.clone()),
                input: present.input,
                peer: present.peer,
                screens: present
                    .screens
                    .into_iter()
                    .filter(|screen| screen.enabled)
                    .collect(),
                ..View::default()
            },
            saved_tv: present.target.as_ref().map(|tv| tv.name.clone()),
            selected: present.target,
            input: present.input,
            ..Self::default()
        }
    }

    fn go(&mut self, step: Step) {
        self.stop.stop();
        self.stop = Stop::default();
        self.busy = false;
        self.offer = None;
        self.confirm = None;
        self.only_links = false;
        self.view.joining = false;
        self.view.seconds_left = 0;
        self.view.settling = false;
        self.view.trouble = None;
        self.view.step = step;
        self.view.monitor_busy = false;
        if !matches!(
            step,
            Step::MonitorAllow | Step::MonitorInput | Step::MonitorPick | Step::MonitorSilent
        ) {
            self.clear_monitor();
        }
        if step == Step::Check {
            self.view.input = self.input;
            self.view.tv.clone_from(&self.saved_tv);
        }
    }

    fn set_found(&mut self, targets: Vec<Target>) {
        self.view.tvs = targets.iter().map(|target| target.name.clone()).collect();
        self.found = targets;
    }

    fn hdmi(&mut self) {
        self.view.input = self.draft.as_ref().and_then(|draft| draft.on_screen);
        self.go(if self.view.input.is_some() {
            Step::Hdmi
        } else {
            Step::HdmiPick
        });
    }

    fn abandon_tv(&mut self) {
        self.draft = None;
        self.saved_this_tv = false;
        self.selected = None;
        self.view.tv = None;
    }

    fn expire(&mut self, now: Instant) {
        if self
            .seen
            .is_some_and(|at| now.saturating_duration_since(at) >= WINDOW_GONE)
        {
            self.seen = None;
            if self.view.monitor_busy {
                self.screen_list();
                return;
            }
            match self.view.step {
                Step::HdmiTry if !self.busy => self.go(Step::HdmiPick),
                Step::Learn => self.go(Step::LearnNone),
                Step::TvAllow | Step::TvFound | Step::TvNone if self.busy => {
                    self.screen_list();
                }
                Step::TvSearch => self.go(Step::Welcome),
                Step::Join if self.view.joining => self.go(Step::Join),
                _ => {}
            }
        }
    }

    fn view(&self, reveal: bool) -> View {
        let mut view = self.view.clone();
        if let Some(offer) = self.offer.as_ref() {
            let status = offer.status();
            match status {
                OfferStatus::Wrong { tries_left } => {
                    view.trouble = Some(Trouble::WrongDigits { tries_left });
                }
                OfferStatus::Expired | OfferStatus::UsedUp if view.trouble.is_none() => {
                    view.trouble = Some(Trouble::DigitsOver);
                }
                _ => {}
            }
            if reveal
                && view.step == Step::Code
                && matches!(status, OfferStatus::Waiting | OfferStatus::Wrong { .. })
            {
                view.digits = Some(Digits(
                    offer
                        .code()
                        .digits()
                        .iter()
                        .copied()
                        .map(char::from)
                        .collect(),
                ));
            }
        }
        view
    }
}

/// This computer's `.local` name, as the wizard gives it to the other one.
pub(crate) fn local_name(name: &str) -> anyhow::Result<String> {
    system::local_host(name, None)
}

impl Wizard {
    /// Uses the same live settings and history as the running service.
    pub fn system(
        dir: std::path::PathBuf,
        name: String,
        host: Option<String>,
        live: Arc<crate::live::Live>,
        shared: Arc<crate::sync::Shared>,
    ) -> Self {
        let store = Store { dir, live };
        Self::new(Arc::new(system::System::new(store, name, host, shared)))
    }

    fn new(host: Arc<dyn Host>) -> Self {
        let state = Mutex::new(Session::open(host.present()));
        let inner = Arc::new(Inner {
            host,
            state,
            tv_work: Mutex::new(()),
            monitor_work: Mutex::new(()),
            learning: Mutex::new(()),
        });
        Self {
            inner,
            watchdog: Once::new(),
        }
    }

    pub fn needed(&self) -> bool {
        self.inner.host.needed()
    }

    pub fn ask(&self, ask: Ask) -> View {
        self.watchdog.call_once(|| {
            let weak = Arc::downgrade(&self.inner);
            thread::spawn(move || {
                loop {
                    thread::sleep(Duration::from_millis(100));
                    let Some(inner) = weak.upgrade() else { break };
                    inner.state.lock().unwrap().expire(inner.host.now());
                }
            });
        });
        let present = matches!(ask, Ask::Open(_)).then(|| self.inner.host.present());
        let now = self.inner.host.now();
        let mut s = self.inner.state.lock().unwrap();
        s.expire(now);
        s.seen = Some(now);
        let reveal = matches!(ask, Ask::Look | Ask::ShowDigits | Ask::NewDigits);
        let step = s.view.step;
        match ask {
            Ask::Look => {}
            Ask::Open(item) => {
                s.go(Step::Welcome);
                let present = present.unwrap();
                let paired = present.paired;
                *s = Session::open(present);
                s.seen = Some(now);
                match item {
                    None => {}
                    Some(Item::Tv | Item::Screens) => {
                        s.check_after_screens = item == Some(Item::Screens) && s.view.done.hub;
                        self.inner.find(&mut s);
                    }
                    Some(Item::Input) => {
                        if let Some(target) = s.selected.clone() {
                            self.inner.connect(&mut s, target, paired);
                        } else {
                            self.inner.find(&mut s);
                        }
                    }
                    Some(Item::Hub) => self.inner.learn(&mut s),
                    Some(Item::Peer) => self.inner.show(&mut s, None),
                }
            }
            Ask::Close => {
                let finished = step == Step::Check;
                s.go(if finished { Step::Check } else { Step::Welcome });
                s.draft = None;
                s.learned = None;
                s.monitors = MonitorSetup::default();
                s.saved_this_tv = false;
                s.check_after_screens = false;
                s.view.monitors.clear();
                s.seen = None;
                let mut view = s.view(false);
                drop(s);
                if self.inner.host.mark(finished).is_err() {
                    view.trouble = Some(Trouble::CouldNotSave);
                }
                return view;
            }
            Ask::FindTv if !s.view.monitor_busy && matches!(step, Step::Welcome | Step::TvNone) => {
                self.inner.find(&mut s)
            }
            Ask::GoJoin if step == Step::Welcome => s.go(Step::Join),
            Ask::NotThisTv if step == Step::TvFound && !s.view.monitor_busy => {
                s.monitors.clear_choice();
                s.monitors.offer_after_tv = !s.monitors.found.is_empty();
                s.go(Step::TvNone);
            }
            Ask::UseTv(index) if step == Step::TvFound && !s.busy => {
                self.inner.use_screens(&mut s, Some(index), Vec::new());
            }
            Ask::UseScreens { tv, monitors } if step == Step::TvFound && !s.busy => {
                self.inner.use_screens(&mut s, tv, monitors);
            }
            Ask::MonitorAllowed if step == Step::MonitorAllow && !s.busy => {
                self.inner.read_monitor(&mut s, true);
            }
            Ask::RetryMonitor if step == Step::MonitorSilent && !s.busy => {
                self.inner.read_monitor(&mut s, false);
            }
            Ask::ConfirmInput if step == Step::MonitorInput && !s.busy => {
                if let Some(input) = s.view.monitor_input {
                    self.inner.save_monitor(&mut s, input);
                }
            }
            Ask::PickInput if step == Step::MonitorInput && !s.busy => {
                self.inner.pick_monitor_input(&mut s);
            }
            Ask::UseMonitorInput(input) if step == Step::MonitorPick && !s.busy => {
                if s.view.monitor_inputs.contains(&input) {
                    self.inner.save_monitor(&mut s, input);
                }
            }
            Ask::UseAddress(text) if step == Step::TvNone && !s.busy => {
                let host = text.trim();
                if host.parse::<std::net::Ipv4Addr>().is_ok() {
                    let reuse = !s.view.joined;
                    self.inner
                        .connect(&mut s, Target::new(host.into(), None), reuse);
                } else {
                    s.view.trouble = Some(Trouble::TvUnreachable);
                }
            }
            Ask::ConfirmInput if step == Step::Hdmi && !s.busy => {
                if let Some(hdmi) = s.view.input {
                    self.inner.save_input(&mut s, hdmi);
                }
            }
            Ask::PickInput if step == Step::Hdmi && !s.busy => s.go(Step::HdmiPick),
            Ask::TryInput(hdmi)
                if step == Step::HdmiPick && !s.view.monitor_busy && (1..=4).contains(&hdmi) =>
            {
                self.inner.try_input(&mut s, hdmi);
            }
            Ask::SawIt if step == Step::HdmiTry => {
                if s.view.seconds_left > 0
                    && let Some(confirm) = s.confirm.take()
                {
                    s.busy = true;
                    let _ = confirm.send(());
                }
            }
            Ask::Learn
                if !s.view.monitor_busy
                    && matches!(step, Step::Learn | Step::Learned | Step::LearnNone) =>
            {
                if step != Step::Learn || !s.busy {
                    self.inner.learn(&mut s);
                }
            }
            Ask::AcceptReplug if step == Step::LearnTrace && !s.busy => {
                let learned = s.learned.take().map(|mut hub| {
                    hub.replug_counts = true;
                    hub
                });
                self.inner.show(&mut s, learned);
            }
            Ask::ShowDigits if step == Step::Learned && !s.busy => {
                let learned = s.learned.take();
                self.inner.show(&mut s, learned);
            }
            Ask::ShowDigits if step == Step::Check && !s.view.monitor_busy => {
                self.inner.show(&mut s, None)
            }
            Ask::NewDigits if step == Step::Code => self.inner.show(&mut s, None),
            Ask::Join(digits) if step == Step::Join && !s.busy => self.inner.join(&mut s, digits),
            Ask::JoinOnly(digits) => {
                self.inner.join(&mut s, digits);
                s.only_links = true;
            }
            Ask::Skip => self.inner.skip(&mut s),
            Ask::Back => self.inner.back(&mut s),
            _ => {}
        }
        s.view(reveal)
    }
}

impl Drop for Wizard {
    fn drop(&mut self) {
        self.inner.state.lock().unwrap().stop.stop();
    }
}

impl Inner {
    fn skip(self: &Arc<Self>, s: &mut Session) {
        if s.monitors.current.is_some() && s.view.step != Step::TvFound {
            self.finish_monitor(s);
            return;
        }
        match s.view.step {
            Step::Welcome | Step::Join | Step::Code => s.go(Step::Check),
            Step::TvSearch | Step::TvFound => {
                if !s.monitors.after_tv_list {
                    s.abandon_tv();
                }
                s.monitors.clear_choice();
                s.monitors.offer_after_tv = false;
                self.after_input(s);
            }
            Step::TvNone | Step::TvAllow => {
                s.abandon_tv();
                if !s.view.joined {
                    s.monitors.offer_after_tv = false;
                }
                self.after_input(s);
            }
            Step::Hdmi | Step::HdmiPick | Step::HdmiTry => self.after_input(s),
            Step::Learn | Step::LearnNone | Step::LearnTrace => {
                s.learned = None;
                self.show(s, None);
            }
            _ => {}
        }
    }

    fn back(self: &Arc<Self>, s: &mut Session) {
        if s.monitors.current.is_some() {
            if s.view.step == Step::MonitorPick && s.view.monitor_input.is_some() {
                s.go(Step::MonitorInput);
                s.view.monitor_inputs.clear();
            } else {
                s.screen_list();
            }
            return;
        }
        match s.view.step {
            Step::TvFound if s.monitors.after_tv_list && s.saved_this_tv && s.draft.is_some() => {
                s.monitors.offer_after_tv = true;
                s.hdmi();
            }
            Step::TvSearch | Step::TvFound | Step::TvNone | Step::Join => {
                s.abandon_tv();
                s.monitors.clear_choice();
                s.go(Step::Welcome);
            }
            Step::TvAllow => {
                s.draft = None;
                if let Some(target) = s.selected.clone() {
                    s.add_choice(target);
                }
                s.screen_list();
            }
            Step::HdmiPick
                if s.draft
                    .as_ref()
                    .is_some_and(|draft| draft.on_screen.is_some()) =>
            {
                s.hdmi();
            }
            Step::Hdmi | Step::HdmiPick => {
                s.draft = None;
                s.screen_list();
            }
            Step::HdmiTry => s.go(Step::HdmiPick),
            Step::Check if s.check_after_screens => s.screen_list(),
            Step::Learn | Step::LearnNone | Step::Check
                if s.monitors.last.is_some() && (s.view.step != Step::Check || s.view.joined) =>
            {
                s.monitors.current = s.monitors.last;
                self.read_monitor(s, false);
            }
            Step::Learn | Step::LearnNone => {
                if s.draft.is_some() {
                    s.hdmi();
                } else if let Some(target) = s.selected.clone() {
                    self.connect(s, target, true);
                } else {
                    self.find(s);
                }
            }
            Step::Code => self.learn(s),
            Step::Check if s.view.joined => {
                if s.draft.is_some() {
                    s.hdmi();
                } else if let Some(target) = s.selected.clone() {
                    self.connect(s, target, s.view.done.tv);
                }
            }
            Step::Check => self.show(s, None),
            _ => {}
        }
    }

    fn after_input(self: &Arc<Self>, s: &mut Session) {
        if s.monitors.offer_after_tv {
            s.monitors.offer_after_tv = false;
            s.monitors.after_tv_list = true;
            s.set_found(Vec::new());
            s.screen_list();
        } else if let Some(index) = s.monitors.next.pop_front() {
            s.monitors.current = Some(index);
            self.read_monitor(s, false);
        } else if s.view.joined || s.check_after_screens {
            s.go(Step::Check);
        } else {
            self.learn(s);
        }
    }
}

impl Session {
    fn add_choice(&mut self, target: Target) {
        if !self.found.iter().any(|tv| tv.host == target.host) {
            self.view.tvs.push(target.name.clone());
            self.found.push(target);
        }
    }

    fn progress(&mut self, p: Progress) {
        self.view.presses = p.steps;
        self.view.settling = p.settling;
        self.view.side = Some(if p.steps.is_multiple_of(2) {
            Side::Here
        } else {
            Side::Away
        });
    }
}
