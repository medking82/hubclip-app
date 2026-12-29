//! The settings and workers shared by the Mac app.
use crate::{HubClipError, Listener, Update, failed};
use hubclip_core::live::Live;
use hubclip_core::service::Status;
use hubclip_core::{Event, config, follow, screen};
use std::path::PathBuf;
use std::sync::{Arc, Once};
use std::thread;

#[derive(uniffi::Object)]
pub struct Core {
    pub(crate) live: Arc<Live>,
    pub(crate) dir: PathBuf,
    pub(crate) status: Status,
    started: Once,
}

#[uniffi::export]
impl Core {
    /// Reads the settings once before starting any workers.
    #[uniffi::constructor]
    pub fn open() -> Result<Self, HubClipError> {
        let dir = config::dir().map_err(failed)?;
        let live = Arc::new(Live::open(&dir).map_err(failed)?);
        Ok(Self {
            live,
            dir,
            status: Status::default(),
            started: Once::new(),
        })
    }

    /// Watches for settings and follows the button until the app quits.
    pub fn start(self: Arc<Self>, listener: Arc<dyn Listener>) {
        self.started.call_once(|| {
            let watching = self.clone();
            thread::spawn(move || watching.live.watch(&watching.dir));

            let following = self.clone();
            thread::spawn(move || {
                follow::run(&following.live, &following.dir, &|event: Event| {
                    following.status.note(&event);
                    hubclip_core::log!("{event}");
                    if let Some(update) = update(event, &following.live) {
                        listener.updated(update);
                    }
                })
            });
        });
    }
}

fn update(event: Event, live: &Live) -> Option<Update> {
    Some(match event {
        Event::Side(side) => Update::Side { side: side.into() },
        Event::TvStarting { follows } => Update::Starting {
            follows,
            name: live.current().1.config.tv.name.clone(),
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
