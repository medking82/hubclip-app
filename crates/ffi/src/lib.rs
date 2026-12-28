//! HubClip's core as Swift sees it.
use hubclip_core::clipboard::{Content, Entry, History};
use hubclip_core::sync::{self, Notice, Shared};
use hubclip_core::update::{self, Updater};
use hubclip_core::{Event, config, detector, follow, once, screen};
use std::path::Path;
use std::sync::{Arc, MutexGuard};
use std::thread;

uniffi::setup_scaffolding!();

#[derive(uniffi::Enum)]
pub enum Side {
    Here,
    Away,
    Absent,
}

#[derive(uniffi::Enum)]
pub enum Update {
    Side {
        side: Side,
    },
    TvConnected,
    TvUnreachable {
        reason: String,
    },
    /// The button was pressed. `milliseconds` is from its first sign to the
    /// TV's answer; `switched` is false if there was nothing to do.
    Followed {
        switched: bool,
        milliseconds: u64,
    },
    FollowFailed {
        reason: String,
    },
}

#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum HubClipError {
    #[error("{reason}")]
    Failed { reason: String },
}

fn failed(e: impl std::fmt::Display) -> HubClipError {
    HubClipError::Failed {
        reason: format!("{e:#}"),
    }
}

#[uniffi::export(with_foreign)]
pub trait Listener: Send + Sync {
    /// Called from a background thread.
    fn updated(&self, update: Update);
}

/// Makes this the one copy that runs, until the app quits. False if another is.
#[uniffi::export]
pub fn claim_computer() -> Result<bool, HubClipError> {
    once::claim().map_err(failed)
}

/// Starts following the button. It runs until the app quits. False if no TV is
/// set up.
#[uniffi::export]
pub fn start(listener: Arc<dyn Listener>) -> Result<bool, HubClipError> {
    let c = config::load().map_err(failed)?;
    let follows = c.tv.enabled;
    if follows {
        thread::spawn(move || {
            follow::run(&c, &|event: Event| {
                eprintln!("{event}");
                if let Some(u) = update(event) {
                    listener.updated(u);
                }
            })
        });
    }
    Ok(follows)
}

/// Shows this computer on the TV now. Blocks until the TV answers.
#[uniffi::export]
pub fn show_on_tv() -> Result<(), HubClipError> {
    let c = config::load().map_err(failed)?;
    if !c.tv.enabled {
        return Err(failed("no TV is set up"));
    }
    match screen::connect(&c.tv.host)
        .and_then(|mut tv| tv.show(c.tv.hdmi))
        .map_err(failed)?
    {
        screen::Switched::TvOff => Err(failed("the TV is off")),
        screen::Switched::Done | screen::Switched::AlreadyThere => Ok(()),
    }
}

/// Pairs with the TV. Blocks until its viewer chooses Allow.
#[uniffi::export]
pub fn pair() -> Result<(), HubClipError> {
    let c = config::load().map_err(failed)?;
    follow::pair(&c.tv.host).map_err(failed)
}

#[derive(uniffi::Enum)]
pub enum UpdateStatus {
    Unknown,
    Looking,
    Newest,
    Waiting { version: String },
    Installing { version: String },
    Failed { reason: String },
}

/// Called from a background thread.
#[uniffi::export(with_foreign)]
pub trait UpdateHost: Send + Sync {
    fn automatic(&self) -> bool;
    /// Whether a restart would go unnoticed now.
    fn quiet(&self) -> bool;
    fn changed(&self, status: UpdateStatus);
}

struct Host(Arc<dyn UpdateHost>);

impl update::Host for Host {
    fn automatic(&self) -> bool {
        self.0.automatic()
    }

    fn quiet(&self) -> bool {
        self.0.quiet()
    }

    fn changed(&self, status: &update::Status) {
        self.0.changed(match status.clone() {
            update::Status::Unknown => UpdateStatus::Unknown,
            update::Status::Looking => UpdateStatus::Looking,
            update::Status::Newest => UpdateStatus::Newest,
            update::Status::Waiting(version) => UpdateStatus::Waiting { version },
            update::Status::Installing(version) => UpdateStatus::Installing { version },
            update::Status::Failed(reason) => UpdateStatus::Failed { reason },
        });
    }
}

/// Looks for new versions until the app quits, and installs them.
#[derive(uniffi::Object)]
pub struct Updates(Arc<Updater>);

#[uniffi::export]
impl Updates {
    /// Looks now, and installs what it finds.
    pub fn look(&self) {
        self.0.ask();
    }
}

/// None for a copy built from source, which does not update itself.
#[uniffi::export]
pub fn start_updates(host: Arc<dyn UpdateHost>) -> Option<Arc<Updates>> {
    if !update::supported() {
        return None;
    }
    let updater = Arc::<Updater>::default();
    let running = updater.clone();
    thread::spawn(move || running.run(&Host(host)));
    Some(Arc::new(Updates(updater)))
}

#[derive(uniffi::Enum)]
pub enum ClipContent {
    Text {
        text: String,
    },
    /// A PNG file.
    Image {
        path: String,
        width: u32,
        height: u32,
    },
}

#[derive(uniffi::Record)]
pub struct Clip {
    pub id: String,
    pub content: ClipContent,
    /// The computer it was copied on.
    pub source: String,
    /// Milliseconds since 1970.
    pub copied: u64,
    pub pinned: bool,
}

/// What was copied, newest first. Every call may touch the disk.
#[derive(uniffi::Object)]
pub struct Clips(Arc<Shared>);

#[uniffi::export(with_foreign)]
pub trait ClipListener: Send + Sync {
    /// Called from a background thread.
    fn linked(&self, linked: bool);
    /// The history changed. `newest` belongs on the clipboard now.
    fn received(&self, newest: Option<Clip>);
}

#[uniffi::export]
impl Clips {
    #[uniffi::constructor]
    pub fn open(folder: String, limit: u32) -> Result<Self, HubClipError> {
        let history = History::open(Path::new(&folder), clamp(limit)).map_err(failed)?;
        Ok(Clips(Shared::new(history)))
    }

    pub fn all(&self) -> Vec<Clip> {
        let h = self.history();
        h.entries().iter().map(|e| clip(&h, e)).collect()
    }

    /// Shares with the other computer until the app quits. False if the two
    /// have not been linked.
    pub fn share(&self, listener: Arc<dyn ClipListener>) -> Result<bool, HubClipError> {
        let c = config::load().map_err(failed)?.clipboard;
        let key = config::load_clipboard_key().map_err(failed)?;
        let (true, Some(key), Some(peer)) = (c.sync, key, c.peer) else {
            return Ok(false);
        };
        let shared = self.0.clone();
        thread::spawn(move || {
            sync::connect(&shared, &key, &peer, &|notice: Notice| match notice {
                Notice::Linked => {
                    eprintln!("clipboard: linked");
                    listener.linked(true);
                }
                Notice::Unlinked(why) => {
                    eprintln!("clipboard: not linked: {why}");
                    listener.linked(false);
                }
                Notice::Received { newest } => {
                    let newest = newest.map(|e| clip(&shared.history(), &e));
                    listener.received(newest);
                }
            })
        });
        Ok(true)
    }

    /// False if it was empty or too large to keep.
    pub fn add_text(&self, text: String, source: String) -> Result<bool, HubClipError> {
        let added = self.history().add_text(&text, &source).map_err(failed)?;
        self.0.send();
        Ok(added)
    }

    pub fn add_image(&self, png: Vec<u8>, source: String) -> Result<bool, HubClipError> {
        let added = self.history().add_image(&png, &source).map_err(failed)?;
        self.0.send();
        Ok(added)
    }

    pub fn set_pinned(&self, id: String, pinned: bool) -> Result<(), HubClipError> {
        self.history().set_pinned(&id, pinned).map_err(failed)
    }

    pub fn remove(&self, id: String) -> Result<(), HubClipError> {
        self.history().remove(&id).map_err(failed)
    }

    /// Forgets everything that is not pinned.
    pub fn clear(&self) -> Result<(), HubClipError> {
        self.history().clear().map_err(failed)
    }

    pub fn set_limit(&self, limit: u32) -> Result<(), HubClipError> {
        self.history().set_limit(clamp(limit)).map_err(failed)
    }
}

/// More than this is clutter.
fn clamp(limit: u32) -> usize {
    limit.clamp(5, 200) as usize
}

impl Clips {
    fn history(&self) -> MutexGuard<'_, History> {
        self.0.history()
    }
}

fn clip(h: &History, e: &Entry) -> Clip {
    Clip {
        id: e.id.clone(),
        content: match &e.content {
            Content::Text(text) => ClipContent::Text { text: text.clone() },
            Content::Image { width, height } => ClipContent::Image {
                path: h.image(&e.id).to_string_lossy().into_owned(),
                width: *width,
                height: *height,
            },
        },
        source: e.source.clone(),
        copied: e.copied,
        pinned: e.pinned,
    }
}

fn update(event: Event) -> Option<Update> {
    Some(match event {
        Event::Side(side) => Update::Side {
            side: match side {
                detector::Side::Here => Side::Here,
                detector::Side::Away => Side::Away,
                detector::Side::Absent => Side::Absent,
            },
        },
        Event::TvConnected => Update::TvConnected,
        Event::TvUnreachable(reason) => Update::TvUnreachable { reason },
        Event::Followed {
            outcome,
            recognised,
            answered,
        } => Update::Followed {
            switched: outcome == screen::Switched::Done,
            milliseconds: (recognised + answered).as_millis() as u64,
        },
        Event::FollowFailed(reason) => Update::FollowFailed { reason },
        Event::Note(_) | Event::Restarting { .. } => return None,
    })
}
