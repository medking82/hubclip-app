//! HubClip's core as Swift sees it.
mod command;
mod runtime;
mod screens;
mod setup;
pub use runtime::Core;
pub use screens::{Screen, ScreenId, monitor_input_name};
pub use setup::{
    Setup, SetupAsk, SetupDone, SetupItem, SetupStep, SetupTrouble, SetupView,
    setup_example_with_monitors,
};

use command::{Command, Remembering};
use hubclip_core::clipboard::{Content, Entry, History};
use hubclip_core::service::note_login;
use hubclip_core::sync::{Notice, Notify, Shared};
use hubclip_core::update::{self, Updater};
use hubclip_core::{config, detector, follow, once, screen, sharing, socket};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::thread;

uniffi::setup_scaffolding!();

#[derive(uniffi::Enum)]
pub enum Side {
    Here,
    Away,
    Absent,
}

impl From<detector::Side> for Side {
    fn from(side: detector::Side) -> Self {
        match side {
            detector::Side::Here => Self::Here,
            detector::Side::Away => Self::Away,
            detector::Side::Absent => Self::Absent,
        }
    }
}

#[derive(uniffi::Enum)]
pub enum Update {
    Side {
        side: Side,
    },
    Starting {
        follows: bool,
        /// What the TV calls itself, if known.
        name: Option<String>,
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

/// The app's updater and what it did last, for the command line.
pub(crate) static UPDATER: OnceLock<(Arc<Updater>, Mutex<update::Status>)> = OnceLock::new();

impl update::Host for Host {
    fn automatic(&self) -> bool {
        self.0.automatic()
    }

    fn quiet(&self) -> bool {
        self.0.quiet()
    }

    fn changed(&self, status: &update::Status) {
        if let Some((_, last)) = UPDATER.get() {
            *last.lock().unwrap() = status.clone();
        }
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
    let _ = UPDATER.set((updater.clone(), Mutex::new(update::Status::Unknown)));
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
pub struct Clips {
    core: Option<Arc<Core>>,
    shared: Arc<Shared>,
    folder: PathBuf,
    linked: Arc<Mutex<Option<bool>>>,
}

#[uniffi::export(with_foreign)]
pub trait ClipListener: Send + Sync {
    /// Called from a background thread. None until the computers are set up to share.
    fn linked(&self, linked: Option<bool>);
    /// The history changed. `newest` belongs on the clipboard now.
    fn received(&self, newest: Option<Clip>);
    /// The other computer cleared both histories. `all` if the clipboard should
    /// be emptied too.
    fn cleared(&self, all: bool);
}

#[uniffi::export]
impl Clips {
    #[uniffi::constructor]
    pub fn open(
        core: Option<Arc<Core>>,
        folder: String,
        limit: u32,
        clears_at_login: bool,
    ) -> Result<Self, HubClipError> {
        let mut history = History::open(Path::new(&folder), clamp(limit)).map_err(failed)?;
        note_login(&mut history, clears_at_login).map_err(failed)?;
        let shared = Shared::with_live(history, core.as_ref().map(|core| core.store.live.clone()));
        Ok(Self {
            core,
            shared,
            folder: folder.into(),
            linked: Arc::default(),
        })
    }

    pub fn all(&self) -> Vec<Clip> {
        let h = self.history();
        h.entries().iter().map(|e| clip(&h, e)).collect()
    }

    /// Shares with the other computer whenever the settings link them.
    /// Also answers the command line.
    pub fn share(&self, listener: Arc<dyn ClipListener>) {
        let Some(core) = self.core.clone() else {
            return;
        };
        let command = Command {
            core: core.clone(),
            shared: self.shared.clone(),
            folder: self.folder.clone(),
            linked: self.linked.clone(),
            listener: listener.clone(),
        };
        thread::spawn(move || socket::keep_serving(&|request| command.answer(request)));
        let told = self.linked.clone();
        let listener: Arc<dyn ClipListener> = Arc::new(Remembering { listener, told });
        let shared = self.shared.clone();
        thread::spawn(move || {
            let clips = shared.clone();
            let notices = listener.clone();
            let notify: Arc<dyn Notify> = Arc::new(move |notice| match notice {
                Notice::Linked => {
                    hubclip_core::log!("clipboard: linked");
                    notices.linked(Some(true));
                }
                Notice::Unlinked(why) => {
                    hubclip_core::log!("clipboard: not linked: {why}");
                    notices.linked(Some(false));
                }
                Notice::Received { newest } => {
                    let newest = newest.map(|e| clip(&clips.history(), &e));
                    notices.received(newest);
                }
                Notice::Cleared { all } => notices.cleared(all),
            });
            let store = &core.store;
            sharing::run(&store.live, &store.dir, &shared, &notify, None, |linked| {
                listener.linked(linked)
            });
        });
    }

    /// False if it was empty or too large to keep.
    pub fn add_text(&self, text: String, source: String) -> Result<bool, HubClipError> {
        let added = self.history().add_text(&text, &source).map_err(failed)?;
        self.shared.send();
        Ok(added)
    }

    pub fn add_image(&self, png: Vec<u8>, source: String) -> Result<bool, HubClipError> {
        let added = self.history().add_image(&png, &source).map_err(failed)?;
        self.shared.send();
        Ok(added)
    }

    pub fn set_pinned(&self, id: String, pinned: bool) -> Result<(), HubClipError> {
        self.history().set_pinned(&id, pinned).map_err(failed)
    }

    pub fn remove(&self, id: String) -> Result<(), HubClipError> {
        self.history().remove(&id).map_err(failed)
    }

    /// Forgets everything that is not pinned, on the other computer too.
    pub fn clear(&self) -> Result<(), HubClipError> {
        self.shared.clear().map_err(failed)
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
        self.shared.history()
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
