//! What a computer's clipboard service does, whatever system it runs on: keeps
//! the history, shares it with the other computer and answers the window.
use crate::clipboard::{self, Content, Entry, History};
use crate::config;
use crate::detector::Side;
use crate::live::{Live, Pause};
use crate::local::{Answer, Language, Preferences, Request, State, screens};
use crate::login::Login;
use crate::setup::{self, Store, Wizard};
use crate::sync::{Notice, Notify, Shared};
use crate::update::{self, Updater};
use crate::{Event, follow, nearby, screen, sharing};
use anyhow::{Context, Result, ensure};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Left alone this long, nobody notices a restart.
const QUIET: Duration = Duration::from_secs(60);

pub enum Copied {
    Text(String),
    Png(Vec<u8>),
}

/// Keeps what was read, unless the history was cleared since.
pub type Keep<'a> = Box<dyn FnOnce(Copied) + 'a>;

/// The system's clipboard, for putting things on it from any thread.
pub trait Board: Send + Sync {
    fn set(&self, content: Copied) -> Result<()>;

    /// Queues a received copy so the link can close even if the desktop is busy.
    fn offer(&self, content: Copied) -> Result<()>;

    /// Queues emptying it, so that nothing copied before can be pasted.
    fn clear(&self) -> Result<()>;
}

/// What the hub and the TV last reported.
#[derive(Default)]
pub struct Status(Mutex<(Option<Side>, Option<bool>)>, Mutex<Option<Instant>>);

impl Status {
    pub fn note(&self, event: &Event) {
        if !matches!(event, Event::TvStarting { .. }) {
            *self.1.lock().unwrap() = Some(Instant::now());
        }
        let mut s = self.0.lock().unwrap();
        match event {
            Event::TvStarting { .. } => *s = (None, None),
            Event::Side(side) => s.0 = Some(*side),
            Event::TvConnected | Event::Followed { .. } => s.1 = Some(true),
            Event::TvUnreachable(_) => s.1 = Some(false),
            _ => {}
        }
    }

    pub fn side(&self) -> Option<Side> {
        self.0.lock().unwrap().0
    }

    /// Settings can change while the wizard is open.
    pub fn setup_view(&self, mut view: setup::View, store: &Store) -> setup::View {
        if view.step == setup::Step::Check {
            view.side = self.side().or(view.side);
        }
        view.screens = store
            .screens()
            .into_iter()
            .filter(|screen| screen.enabled)
            .collect();
        view
    }
}

/// The service as its updater sees it.
struct Updating<'a>(&'a Service, &'a Status);

impl update::Host for Updating<'_> {
    fn automatic(&self) -> bool {
        self.0.preferences.lock().unwrap().updates
    }

    /// No window open, and the hub left alone for a while.
    fn quiet(&self) -> bool {
        let long_ago = |at: Option<Instant>| at.is_none_or(|t| t.elapsed() > QUIET);
        let (used, still) = *self.0.used.lock().unwrap();
        !still && long_ago(used) && long_ago(*self.1.1.lock().unwrap())
    }

    fn changed(&self, status: &update::Status) {
        *self.0.update.lock().unwrap() = status.clone();
        (self.0.changed)();
    }
}

pub struct Service {
    folder: PathBuf,
    name: String,
    live: Arc<Live>,
    shared: Arc<Shared>,
    store: Store,
    wizard: Wizard,
    /// None while there is no desktop.
    board: Mutex<Option<Arc<dyn Board>>>,
    linked: Mutex<Option<bool>>,
    preferences: Mutex<Preferences>,
    skips_private: Arc<AtomicBool>,
    updater: Arc<Updater>,
    update: Mutex<update::Status>,
    /// When a window was last used, and whether it is still open.
    used: Mutex<(Option<Instant>, bool)>,
    /// Told when the history, the link or the update changed.
    changed: Box<dyn Fn() + Send + Sync>,
}

impl Service {
    /// `folder` holds the history; `name` is what entries copied here say.
    pub fn open(
        folder: PathBuf,
        name: String,
        live: Arc<Live>,
        changed: impl Fn() + Send + Sync + 'static,
    ) -> Result<Self> {
        Self::open_in(
            folder,
            name,
            live,
            changed,
            config::dir()?,
            config::load_preferences(),
        )
    }

    fn open_in(
        folder: PathBuf,
        name: String,
        live: Arc<Live>,
        changed: impl Fn() + Send + Sync + 'static,
        dir: PathBuf,
        preferences: Preferences,
    ) -> Result<Self> {
        let mut history = History::open(&folder, preferences.limit)?;
        note_login(&mut history, preferences.clears_at_login)?;
        let shared = Shared::with_live(history, Some(live.clone()));
        let wizard = Wizard::system(
            dir.clone(),
            name.clone(),
            None,
            live.clone(),
            shared.clone(),
        );
        let store = Store {
            dir,
            live: live.clone(),
        };
        Ok(Service {
            shared,
            store,
            wizard,
            folder,
            name,
            live,
            board: Mutex::new(None),
            linked: Mutex::new(None),
            skips_private: Arc::new(AtomicBool::new(preferences.skips_private)),
            preferences: Mutex::new(preferences),
            updater: Arc::default(),
            update: Mutex::new(update::Status::Unknown),
            used: Mutex::default(),
            changed: Box::new(changed),
        })
    }

    /// None once the desktop ended.
    pub fn set_board(&self, board: Option<Box<dyn Board>>) {
        *self.board.lock().unwrap() = board.map(Into::into);
    }

    /// Whether to leave out what password managers mark as secret.
    pub fn skips_private(&self) -> Arc<AtomicBool> {
        self.skips_private.clone()
    }

    /// The language the user chose.
    pub fn language(&self) -> Language {
        self.preferences.lock().unwrap().language
    }

    /// Call this before looking for a queued `Board::clear` and then reading
    /// what another program copied. The result records it.
    pub fn reading(&self) -> Keep<'_> {
        let clears = self.shared.history().clears();
        Box::new(move |copied| self.keep(copied, clears))
    }

    fn keep(&self, copied: Copied, clears: u64) {
        let added = {
            let mut history = self.shared.history();
            if history.clears() != clears {
                return;
            }
            match copied {
                Copied::Text(t) => history.add_text(&t, &self.name),
                Copied::Png(b) => history.add_image(&b, &self.name),
            }
        };
        match added {
            Ok(_) => {
                self.shared.send();
                (self.changed)();
            }
            Err(e) => crate::log!("clipboard: not kept: {e:#}"),
        }
    }

    /// Something given to HubClip rather than copied. Without a desktop it is
    /// still kept and shared.
    fn add(&self, copied: Copied) -> Result<()> {
        let kept = {
            let mut history = self.shared.history();
            match &copied {
                Copied::Text(t) => history.add_text(t, &self.name),
                Copied::Png(b) => history.add_image(b, &self.name),
            }
        }?;
        ensure!(kept, NOT_KEPT);
        self.shared.send();
        (self.changed)();
        let board = self.board.lock().unwrap().clone();
        board.map_or(Ok(()), |board| board.set(copied))
    }

    fn has_board(&self) -> bool {
        self.board.lock().unwrap().is_some()
    }

    fn put(&self, entry: Entry, received: bool) -> Result<()> {
        let content = match entry.content {
            Content::Text(t) => Copied::Text(t),
            Content::Image { .. } => {
                let file = self.shared.history().image(&entry.id);
                Copied::Png(fs::read(file)?)
            }
        };
        let board = self.board.lock().unwrap().clone();
        let board = board.context("there is no desktop")?;
        if received {
            board.offer(content)
        } else {
            board.set(content)
        }
    }

    /// Without a desktop there is nothing to empty.
    fn empty_board(&self) -> Result<()> {
        let board = self.board.lock().unwrap().clone();
        board.map_or(Ok(()), |board| board.clear())
    }

    /// Wizard replies stay separate from state, since only they can carry digits.
    pub fn answer(&self, request: Request, status: &Status) -> Result<Answer> {
        let (_, settings) = self.live.current();
        let tv = &settings.config.tv;
        match request {
            Request::State => {}
            Request::Copy(id) => {
                let entry = {
                    let h = self.shared.history();
                    h.entries().iter().find(|e| e.id == id).cloned()
                };
                self.put(entry.context("it is no longer there")?, false)?;
            }
            Request::Add(text) => self.add(Copied::Text(text))?,
            Request::AddImage(file) => self.add(Copied::Png(read_png(&file)?))?,
            Request::Pin(id, pinned) => self.shared.history().set_pinned(&id, pinned)?,
            Request::Remove(id) => self.shared.history().remove(&id)?,
            Request::Clear => {
                // In this order, a read either sees that the clipboard is to
                // be emptied or is too old to be kept.
                let emptied = self.empty_board();
                self.shared.clear()?;
                emptied?;
            }
            Request::Prefer(p) => {
                let p = p.within_bounds();
                config::save_preferences(&p)?;
                self.shared.history().set_limit(p.limit)?;
                self.skips_private.store(p.skips_private, Ordering::Relaxed);
                *self.preferences.lock().unwrap() = p;
            }
            Request::Update => {
                // So that whoever asked does not take the last answer for this one.
                *self.update.lock().unwrap() = update::Status::Looking;
                self.updater.ask();
            }
            Request::Setup(ask) => {
                let view = status.setup_view(self.wizard.ask(ask), &self.store);
                return Ok(Answer::Setup(view));
            }
            Request::ShowOnTv => {
                ensure!(tv.enabled, "no TV is set up");
                let done = screen::connect(&tv.host)?.show(tv.hdmi)?;
                ensure!(done != screen::Switched::TvOff, "the TV is off");
            }
            Request::EnableScreen(ref screen, enabled) => {
                self.store.enable_screen(screen, enabled)?
            }
            Request::RemoveScreen(ref screen) => self.store.remove_screen(screen)?,
            Request::Pair => {
                ensure!(tv.enabled, "no TV is set up");
                follow::pair(&tv.host)?;
            }
        }
        let (_, snapshot) = self.live.current();
        let tv = &snapshot.config.tv;
        let screens = screens(&snapshot.config);
        let (side, tv_reachable) = *status.0.lock().unwrap();
        Ok(Answer::State(State {
            entries: self.shared.history().entries().to_vec(),
            folder: self.folder.clone(),
            name: self.name.clone(),
            side: side.filter(|_| any_screen_enabled(&snapshot.config)),
            tv_reachable: tv_reachable.filter(|_| tv.enabled),
            tv_name: tv.name.clone().filter(|_| tv.enabled),
            follows: tv.enabled,
            linked: *self.linked.lock().unwrap(),
            preferences: self.preferences.lock().unwrap().clone(),
            version: update::VERSION.into(),
            update: update::supported().then(|| self.update.lock().unwrap().clone()),
            needs_setup: self.wizard.needed(),
            screens,
        }))
    }

    /// Whether any screen is set up to follow the hub, as of now.
    pub fn follows(&self) -> bool {
        any_screen_enabled(&self.live.current().1.config)
    }

    /// Keeps reporting the hub side while a window is learning the button.
    pub fn pause_following(&self) -> Pause {
        self.live.pause()
    }

    /// Someone uses a window now. An update waits until that is over.
    pub fn used(&self, still: bool) {
        *self.used.lock().unwrap() = (Some(Instant::now()), still);
    }

    /// The command line or another program asks something now. A window that
    /// is open stays noted.
    pub fn asked(&self) {
        self.used.lock().unwrap().0 = Some(Instant::now());
    }

    /// Installs new versions until one replaces the program. Returns at once
    /// in a copy built from source.
    pub fn update(&self, status: &Status) {
        if update::supported() {
            self.updater.run(&Updating(self, status));
        }
    }

    /// Shares with the other computer whenever the live settings link them.
    pub fn share(self: &Arc<Self>, settings_dir: &Path) {
        let me = self.clone();
        let notify: Arc<dyn Notify> = Arc::new(move |notice| {
            match notice {
                Notice::Linked => {
                    crate::log!("clipboard: linked");
                    *me.linked.lock().unwrap() = Some(true);
                }
                Notice::Unlinked(why) => {
                    crate::log!("clipboard: not linked: {why}");
                    *me.linked.lock().unwrap() = Some(false);
                }
                // Without a desktop the history is all there is.
                Notice::Received { newest: Some(e) } if me.has_board() => {
                    if let Err(e) = me.put(e, true) {
                        crate::log!("clipboard: {e:#}");
                    }
                }
                Notice::Received { .. } | Notice::Cleared { all: false } => {}
                Notice::Cleared { all: true } => {
                    if let Err(e) = me.empty_board() {
                        crate::log!("clipboard: {e:#}");
                    }
                }
            }
            (me.changed)();
        });
        // Windows does not answer for its own name either.
        let silent = cfg!(windows) || nearby::linux_without_names();
        let host = silent.then(|| setup::local_name(&self.name));
        let host = host.and_then(|host| host.inspect_err(|e| crate::log!("clipboard: {e:#}")).ok());
        let linked = |linked| {
            *self.linked.lock().unwrap() = linked;
            (self.changed)();
        };
        sharing::run(
            &self.live,
            settings_dir,
            &self.shared,
            &notify,
            host.as_deref(),
            linked,
        );
    }
}

pub const NOT_KEPT: &str = "there is nothing in it to copy, or it is too large";

/// The picture for `Request::AddImage`.
pub fn read_png(file: &Path) -> Result<Vec<u8>> {
    let size = fs::metadata(file)
        .with_context(|| format!("reading {}", file.display()))?
        .len();
    ensure!(size <= clipboard::MAX_IMAGE as u64, NOT_KEPT);
    Ok(fs::read(file)?)
}

/// Clears the history if this is a new login and `wanted`.
pub fn note_login(history: &mut History, wanted: bool) -> Result<()> {
    match Login::current() {
        Some(login) if history.logged_in(&login, wanted)? => {
            crate::log!("clipboard: a new login, history cleared")
        }
        Some(_) => {}
        None => crate::log!("clipboard: the system does not say which login this is"),
    }
    Ok(())
}

fn any_screen_enabled(config: &config::Config) -> bool {
    config.tv.enabled || config.monitors.iter().any(|monitor| monitor.enabled)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_was_being_read_while_clearing_is_not_kept() {
        let dir = tempfile::tempdir().unwrap();
        let service = Service::open_in(
            dir.path().join("history"),
            "PC".into(),
            Arc::new(Live::new(config::Config::default(), None)),
            || {},
            dir.path().into(),
            Preferences::default(),
        )
        .unwrap();
        let before = service.reading();
        service.answer(Request::Clear, &Status::default()).unwrap();
        before(Copied::Text("password".into()));
        assert!(service.shared.history().entries().is_empty());
        service.reading()(Copied::Text("later".into()));
        assert_eq!(service.shared.history().entries().len(), 1);
    }

    #[test]
    fn asking_from_the_command_line_keeps_an_open_window_noted() {
        let dir = tempfile::tempdir().unwrap();
        let service = Service::open_in(
            dir.path().join("history"),
            "PC".into(),
            Arc::new(Live::new(config::Config::default(), None)),
            || {},
            dir.path().into(),
            Preferences::default(),
        )
        .unwrap();
        let open = || service.used.lock().unwrap().1;
        service.used(true);
        service.asked();
        assert!(open());
        service.used(false);
        service.asked();
        assert!(!open());
    }

    #[test]
    fn a_monitor_failure_preserves_the_tv_status() {
        let status = Status::default();
        status.note(&Event::Side(Side::Here));
        status.note(&Event::TvConnected);
        status.note(&Event::Note(
            "monitor XYZ 0x0001: could not switch: the monitor was not found, 1 ms after the press"
                .into(),
        ));
        assert_eq!(*status.0.lock().unwrap(), (Some(Side::Here), Some(true)));
    }
}

#[cfg(test)]
#[path = "service_screen_tests.rs"]
mod screen_tests;
