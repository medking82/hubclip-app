//! The settings and workers shared by the Mac app.
use crate::{HubClipError, Listener, Screen, ScreenId, Update, failed};
use hubclip_core::live::Live;
use hubclip_core::service::Status;
use hubclip_core::setup::{Store, Wizard};
use hubclip_core::{Event, config, follow, screen};
use std::path::PathBuf;
use std::sync::{Arc, Once, OnceLock};
use std::thread;

#[derive(uniffi::Object)]
pub struct Core {
    pub(crate) store: Store,
    pub(crate) status: Status,
    started: Once,
    /// This computer's name and its wizard, once the app has set them up.
    pub(crate) setup: OnceLock<(String, Arc<Wizard>)>,
}

impl Core {
    pub(crate) fn open_in(dir: PathBuf) -> Result<Self, HubClipError> {
        let live = Arc::new(Live::open(&dir).map_err(failed)?);
        Ok(Self {
            store: Store { dir, live },
            status: Status::default(),
            started: Once::new(),
            setup: OnceLock::new(),
        })
    }
}

#[uniffi::export]
impl Core {
    /// Reads the settings once before starting any workers.
    #[uniffi::constructor]
    pub fn open() -> Result<Self, HubClipError> {
        Self::open_in(config::dir().map_err(failed)?)
    }

    pub fn screens(&self) -> Vec<Screen> {
        self.store.screens().into_iter().map(Into::into).collect()
    }

    pub fn enable_screen(&self, id: ScreenId, on: bool) -> Result<(), HubClipError> {
        self.store.enable_screen(&id.into(), on).map_err(failed)
    }

    pub fn remove_screen(&self, id: ScreenId) -> Result<(), HubClipError> {
        self.store.remove_screen(&id.into()).map_err(failed)
    }

    /// Watches for settings and follows the button until the app quits.
    pub fn start(self: Arc<Self>, listener: Arc<dyn Listener>) {
        self.started.call_once(|| {
            let watching = self.store.clone();
            thread::spawn(move || watching.live.watch(&watching.dir));

            let following = self.clone();
            thread::spawn(move || {
                let store = &following.store;
                follow::run(&store.live, &store.dir, &|event: Event| {
                    following.status.note(&event);
                    hubclip_core::log!("{event}");
                    if let Some(update) = update(event, &store.live) {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Clips, Setup, SetupAsk};
    use std::fs;

    #[test]
    fn swift_can_turn_each_screen_off_and_on_and_remove_it() {
        let dir = tempfile::tempdir().unwrap();
        let pairing = dir.path().join("tv-pairing");
        fs::write(&pairing, "sample pairing").unwrap();
        fs::write(
            dir.path().join("config.toml"),
            "[tv]\nhost = 'screen.example'\nname = 'Sample TV'\nhdmi = 3\n\
             [[monitor]]\nmaker = 'XYZ'\nmodel = 450\nserial = 987654\n\
             serial_text = 'Unit C'\nname = 'Sample display'\ninput = 0x0f\n",
        )
        .unwrap();
        let core = Core::open_in(dir.path().into()).unwrap();
        let mut tv = Screen {
            id: ScreenId::Tv,
            name: "Sample TV".into(),
            input: 3,
            enabled: true,
        };
        let mut monitor = Screen {
            id: ScreenId::Monitor {
                maker: "XYZ".into(),
                model: 450,
                serial: 987654,
                serial_text: Some("Unit C".into()),
                name: Some("Sample display".into()),
            },
            name: "Sample display".into(),
            input: 0x0f,
            enabled: true,
        };
        assert_eq!(core.screens(), [tv.clone(), monitor.clone()]);
        for on in [false, true] {
            core.enable_screen(tv.id.clone(), on).unwrap();
            tv.enabled = on;
            assert_eq!(core.screens(), [tv.clone(), monitor.clone()]);
            core.enable_screen(monitor.id.clone(), on).unwrap();
            monitor.enabled = on;
            assert_eq!(core.screens(), [tv.clone(), monitor.clone()]);
            assert_eq!(fs::read(&pairing).unwrap(), b"sample pairing");
        }

        core.remove_screen(tv.id).unwrap();
        assert!(!pairing.exists());
        assert_eq!(core.screens(), [monitor.clone()]);
        core.remove_screen(monitor.id).unwrap();
        assert!(core.screens().is_empty());
        assert!(
            Core::open_in(dir.path().into())
                .unwrap()
                .screens()
                .is_empty()
        );
    }

    #[test]
    fn swift_gets_an_error_for_an_unknown_screen() {
        let dir = tempfile::tempdir().unwrap();
        let core = Core::open_in(dir.path().into()).unwrap();
        let monitor = ScreenId::Monitor {
            maker: "XYZ".into(),
            model: 42,
            serial: 0,
            serial_text: None,
            name: None,
        };
        for id in [ScreenId::Tv, monitor] {
            assert!(core.enable_screen(id.clone(), true).is_err());
            assert!(core.remove_screen(id).is_err());
        }
        assert!(core.screens().is_empty());
        assert!(!dir.path().join("setup-seen").exists());
    }

    #[test]
    fn an_open_wizard_shows_only_the_screens_still_enabled() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(
            dir.path().join("config.toml"),
            "[[monitor]]\nmaker = 'XYZ'\nmodel = 27\nserial = 0\ninput = 0x11\n",
        )
        .unwrap();
        let core = Arc::new(Core::open_in(dir.path().into()).unwrap());
        let clips = Clips::open(
            Some(core.clone()),
            dir.path().join("history").to_string_lossy().into_owned(),
            20,
            false,
        )
        .unwrap();
        let setup = Setup::new(core.clone(), Arc::new(clips), "Sample host".into(), None).unwrap();
        let screens = core.screens();
        let id = screens[0].id.clone();
        assert_eq!(setup.ask(SetupAsk::Open(None)).screens, screens);
        core.enable_screen(id.clone(), false).unwrap();
        assert!(!core.screens()[0].enabled);
        assert!(setup.ask(SetupAsk::Look).screens.is_empty());
        core.enable_screen(id.clone(), true).unwrap();
        assert_eq!(setup.ask(SetupAsk::Look).screens, screens);
        core.remove_screen(id).unwrap();
        assert!(setup.ask(SetupAsk::Look).screens.is_empty());
    }
}
