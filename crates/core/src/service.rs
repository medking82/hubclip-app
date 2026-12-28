//! What a computer's clipboard service does, whatever system it runs on: keeps
//! the history, shares it with the other computer and answers the window.
use crate::clipboard::{Content, Entry, History};
use crate::config::{self, ClipboardConfig, TvConfig};
use crate::detector::Side;
use crate::local::{Language, Preferences, Request, State};
use crate::sync::{self, Notice, Notify, Shared};
use crate::update::{self, Updater};
use crate::{Event, follow, screen};
use anyhow::{Context, Result, ensure};
use std::fs;
use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

const RESTART: Duration = Duration::from_secs(5);
/// Left alone this long, nobody notices a restart.
const QUIET: Duration = Duration::from_secs(60);

pub enum Copied {
    Text(String),
    Png(Vec<u8>),
}

/// The system's clipboard, for putting things on it from any thread.
pub trait Board: Send {
    fn set(&self, content: Copied) -> Result<()>;
}

/// What the hub and the TV last reported.
#[derive(Default)]
pub struct Status(Mutex<(Option<Side>, Option<bool>)>, Mutex<Option<Instant>>);

impl Status {
    pub fn note(&self, event: &Event) {
        *self.1.lock().unwrap() = Some(Instant::now());
        let mut s = self.0.lock().unwrap();
        match event {
            Event::Side(side) => s.0 = Some(*side),
            Event::TvConnected | Event::Followed { .. } => s.1 = Some(true),
            Event::TvUnreachable(_) => s.1 = Some(false),
            _ => {}
        }
    }

    pub fn side(&self) -> Option<Side> {
        self.0.lock().unwrap().0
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
    tv: TvConfig,
    shared: Arc<Shared>,
    /// None while there is no desktop.
    board: Mutex<Option<Box<dyn Board>>>,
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
        tv: TvConfig,
        changed: impl Fn() + Send + Sync + 'static,
    ) -> Result<Self> {
        let preferences = config::load_preferences();
        Ok(Service {
            shared: Shared::new(History::open(&folder, preferences.limit)?),
            folder,
            name,
            tv,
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

    pub fn set_board(&self, board: Box<dyn Board>) {
        *self.board.lock().unwrap() = Some(board);
    }

    /// Whether to leave out what password managers mark as secret.
    pub fn skips_private(&self) -> Arc<AtomicBool> {
        self.skips_private.clone()
    }

    /// The language the user chose.
    pub fn language(&self) -> Language {
        self.preferences.lock().unwrap().language
    }

    /// Records what another program copied.
    pub fn keep(&self, copied: Copied) {
        let added = match copied {
            Copied::Text(t) => self.shared.history().add_text(&t, &self.name),
            Copied::Png(b) => self.shared.history().add_image(&b, &self.name),
        };
        match added {
            Ok(_) => {
                self.shared.send();
                (self.changed)();
            }
            Err(e) => eprintln!("clipboard: not kept: {e:#}"),
        }
    }

    fn put(&self, entry: Entry) -> Result<()> {
        let content = match entry.content {
            Content::Text(t) => Copied::Text(t),
            Content::Image { .. } => {
                let file = self.shared.history().image(&entry.id);
                Copied::Png(fs::read(file)?)
            }
        };
        let board = self.board.lock().unwrap();
        board.as_ref().context("there is no desktop")?.set(content)
    }

    pub fn answer(&self, request: Request, status: &Status) -> Result<State> {
        match request {
            Request::State => {}
            Request::Copy(id) => {
                let entry = {
                    let h = self.shared.history();
                    h.entries().iter().find(|e| e.id == id).cloned()
                };
                self.put(entry.context("it is no longer there")?)?;
            }
            Request::Pin(id, pinned) => self.shared.history().set_pinned(&id, pinned)?,
            Request::Remove(id) => self.shared.history().remove(&id)?,
            Request::Clear => self.shared.history().clear()?,
            Request::Prefer(p) => {
                let p = p.within_bounds();
                config::save_preferences(&p)?;
                self.shared.history().set_limit(p.limit)?;
                self.skips_private.store(p.skips_private, Ordering::Relaxed);
                *self.preferences.lock().unwrap() = p;
            }
            Request::Update => self.updater.ask(),
            Request::ShowOnTv => {
                ensure!(self.tv.enabled, "no TV is set up");
                let done = screen::connect(&self.tv.host)?.show(self.tv.hdmi)?;
                ensure!(done != screen::Switched::TvOff, "the TV is off");
            }
            Request::Pair => {
                ensure!(self.tv.enabled, "no TV is set up");
                follow::pair(&self.tv.host)?;
            }
        }
        let (side, tv_reachable) = *status.0.lock().unwrap();
        Ok(State {
            entries: self.shared.history().entries().to_vec(),
            folder: self.folder.clone(),
            name: self.name.clone(),
            side,
            tv_reachable,
            follows: self.tv.enabled,
            linked: *self.linked.lock().unwrap(),
            preferences: self.preferences.lock().unwrap().clone(),
            version: update::VERSION.into(),
            update: update::supported().then(|| self.update.lock().unwrap().clone()),
        })
    }

    /// Someone uses a window now. An update waits until that is over.
    pub fn used(&self, still: bool) {
        *self.used.lock().unwrap() = (Some(Instant::now()), still);
    }

    /// Installs new versions until one replaces the program. Returns at once
    /// in a copy built from source.
    pub fn update(&self, status: &Status) {
        if update::supported() {
            self.updater.run(&Updating(self, status));
        }
    }

    /// Shares with the other computer from now on, if the two are linked.
    pub fn share(self: &Arc<Self>, config: &ClipboardConfig) {
        if !config.sync {
            return;
        }
        let key = match config::load_clipboard_key() {
            Ok(Some(key)) => key,
            Ok(None) => return,
            Err(e) => return eprintln!("clipboard: {e:#}"),
        };
        *self.linked.lock().unwrap() = Some(false);
        let me = self.clone();
        let notify: Arc<dyn Notify> = Arc::new(move |notice| {
            match notice {
                Notice::Linked => {
                    eprintln!("clipboard: linked");
                    *me.linked.lock().unwrap() = Some(true);
                }
                Notice::Unlinked(why) => {
                    eprintln!("clipboard: not linked: {why}");
                    *me.linked.lock().unwrap() = Some(false);
                }
                Notice::Received { newest: Some(e) } => {
                    if let Err(e) = me.put(e) {
                        eprintln!("clipboard: {e:#}");
                    }
                }
                Notice::Received { newest: None } => {}
            }
            (me.changed)();
        });
        let (shared, peer) = (self.shared.clone(), config.peer.clone());
        thread::spawn(move || match peer {
            Some(peer) => sync::connect(&shared, &key, &peer, &*notify),
            None => loop {
                let result = TcpListener::bind(("0.0.0.0", sync::PORT))
                    .context("opening the port")
                    .and_then(|l| sync::listen(&shared, &key, &l, &notify));
                if let Err(e) = result {
                    eprintln!("clipboard: {e:#}");
                }
                thread::sleep(RESTART);
            },
        });
    }
}
