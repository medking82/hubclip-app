//! Keeps the clipboard history on Linux, shares it with the other computer and
//! serves the window.
use crate::linux::{Clipboard, Copied, Setter};
use anyhow::{Context, Result, anyhow, ensure};
use hubclip_core::clipboard::{Content, Entry, History};
use hubclip_core::config::{self, Config};
use hubclip_core::detector::Side;
use hubclip_core::local::{self, Preferences, Request, State};
use hubclip_core::sync::{self, Notice, Notify, Shared};
use hubclip_core::update::{self, Updater};
use hubclip_core::{Event, screen};
use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use std::{env, fs, thread};

const RESTART: Duration = Duration::from_secs(5);
const QUIET: Duration = Duration::from_secs(60);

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
}

struct Share {
    folder: PathBuf,
    name: String,
    shared: Arc<Shared>,
    /// None while there is no desktop.
    setter: Mutex<Option<Setter>>,
    linked: Mutex<Option<bool>>,
    preferences: Mutex<Preferences>,
    skips_private: Arc<AtomicBool>,
    updater: Arc<Updater>,
    update: Mutex<update::Status>,
    /// When a window last asked for something.
    asked: Mutex<Option<Instant>>,
}

/// The service as its updater sees it.
struct Updating<'a>(&'a Share, &'a Status);

impl update::Host for Updating<'_> {
    fn automatic(&self) -> bool {
        self.0.preferences.lock().unwrap().updates
    }

    /// No window open, and the hub left alone for a while.
    fn quiet(&self) -> bool {
        let long_ago =
            |at: &Mutex<Option<Instant>>| at.lock().unwrap().is_none_or(|t| t.elapsed() > QUIET);
        long_ago(&self.0.asked) && long_ago(&self.1.1)
    }

    fn changed(&self, status: &update::Status) {
        *self.0.update.lock().unwrap() = status.clone();
    }
}

/// Runs for good, starting again after a failure.
pub fn run(config: &Config, status: &Status) {
    let share = loop {
        match Share::open() {
            Ok(share) => break Arc::new(share),
            Err(e) => retry(&e),
        }
    };
    if config.clipboard.sync {
        match config::load_clipboard_key() {
            Ok(Some(key)) => share.link(config.clipboard.peer.clone(), key),
            Ok(None) => {}
            Err(e) => eprintln!("clipboard: {e:#}"),
        }
    }
    thread::scope(|s| {
        if update::supported() {
            s.spawn(|| share.updater.run(&Updating(&share, status)));
        }
        s.spawn(|| {
            loop {
                let answer = |request| share.answer(request, config, status);
                let result = local::socket().and_then(|path| local::serve(&path, &answer));
                retry(
                    &result
                        .err()
                        .unwrap_or_else(|| anyhow!("the window's socket ended")),
                );
            }
        });
        // The desktop may come and go; the history and the link stay.
        loop {
            let result = Clipboard::open(share.skips_private.clone()).and_then(|(clipboard, s)| {
                *share.setter.lock().unwrap() = Some(s);
                clipboard.run(&|copied| share.keep(copied))
            });
            retry(&result.err().unwrap_or_else(|| anyhow!("the desktop ended")));
        }
    });
}

fn retry(e: &anyhow::Error) {
    eprintln!("clipboard: {e:#}; trying again in 5 s");
    thread::sleep(RESTART);
}

impl Share {
    fn open() -> Result<Self> {
        let home = PathBuf::from(env::var_os("HOME").context("HOME is not set")?);
        let folder = home.join(".local/share/hubclip/clipboard");
        let preferences = config::load_preferences();
        let name = fs::read_to_string("/etc/hostname");
        Ok(Share {
            shared: Shared::new(History::open(&folder, preferences.limit)?),
            folder,
            name: name.map_or("PC".into(), |name| name.trim().to_owned()),
            setter: Mutex::new(None),
            linked: Mutex::new(None),
            skips_private: Arc::new(AtomicBool::new(preferences.skips_private)),
            preferences: Mutex::new(preferences),
            updater: Arc::default(),
            update: Mutex::new(update::Status::Unknown),
            asked: Mutex::new(None),
        })
    }

    fn keep(&self, copied: Copied) {
        let added = match copied {
            Copied::Text(t) => self.shared.history().add_text(&t, &self.name),
            Copied::Png(b) => self.shared.history().add_image(&b, &self.name),
        };
        match added {
            Ok(_) => self.shared.send(),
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
        let setter = self.setter.lock().unwrap();
        setter.as_ref().context("there is no desktop")?.set(content);
        Ok(())
    }

    fn answer(&self, request: Request, config: &Config, status: &Status) -> Result<State> {
        *self.asked.lock().unwrap() = Some(Instant::now());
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
                ensure!(config.tv.enabled, "no TV is set up");
                let done = screen::connect(&config.tv.host)?.show(config.tv.hdmi)?;
                ensure!(done != screen::Switched::TvOff, "the TV is off");
            }
        }
        let (side, tv_reachable) = *status.0.lock().unwrap();
        Ok(State {
            entries: self.shared.history().entries().to_vec(),
            folder: self.folder.clone(),
            name: self.name.clone(),
            side,
            tv_reachable,
            follows: config.tv.enabled,
            linked: *self.linked.lock().unwrap(),
            preferences: self.preferences.lock().unwrap().clone(),
            version: update::VERSION.into(),
            update: update::supported().then(|| self.update.lock().unwrap().clone()),
        })
    }

    fn link(self: &Arc<Self>, peer: Option<String>, key: [u8; 32]) {
        *self.linked.lock().unwrap() = Some(false);
        let share = self.clone();
        let notify: Arc<dyn Notify> = Arc::new(move |notice| match notice {
            Notice::Linked => {
                eprintln!("clipboard: linked");
                *share.linked.lock().unwrap() = Some(true);
            }
            Notice::Unlinked(why) => {
                eprintln!("clipboard: not linked: {why}");
                *share.linked.lock().unwrap() = Some(false);
            }
            Notice::Received { newest: Some(e) } => {
                if let Err(e) = share.put(e) {
                    eprintln!("clipboard: {e:#}");
                }
            }
            Notice::Received { newest: None } => {}
        });
        let shared = self.shared.clone();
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
