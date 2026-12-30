//! Answers the command line for the Mac app. The app owns the pasteboard and
//! draws the history, so it hears of every change as if the other computer had
//! made it.
use crate::{Clip, ClipListener, Core, UPDATER, clip};
use anyhow::{Context, Result, bail, ensure};
use hubclip_core::local::{Answer, Preferences, Request, State};
use hubclip_core::service::{NOT_KEPT, read_png};
use hubclip_core::sync::Shared;
use hubclip_core::{screen, update};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

/// Notes whether the other computer is reached before passing it on.
pub(crate) struct Remembering {
    pub listener: Arc<dyn ClipListener>,
    pub told: Arc<Mutex<Option<bool>>>,
}

impl ClipListener for Remembering {
    fn linked(&self, linked: Option<bool>) {
        *self.told.lock().unwrap() = linked;
        self.listener.linked(linked);
    }

    fn received(&self, newest: Option<Clip>) {
        self.listener.received(newest);
    }

    fn cleared(&self, all: bool) {
        self.listener.cleared(all);
    }
}

pub(crate) struct Command {
    pub core: Arc<Core>,
    pub shared: Arc<Shared>,
    pub folder: PathBuf,
    pub linked: Arc<Mutex<Option<bool>>>,
    pub listener: Arc<dyn ClipListener>,
}

impl Command {
    pub(crate) fn answer(&self, request: Request) -> Result<Answer> {
        let (_, settings) = self.core.store.live.current();
        let tv = &settings.config.tv;
        match request {
            Request::State => {}
            Request::Copy(id) => {
                let found = {
                    let h = self.shared.history();
                    let entry = h.entries().iter().find(|e| e.id == id);
                    entry.map(|e| clip(&h, e))
                };
                let found = found.context("it is no longer there")?;
                self.listener.received(Some(found));
            }
            Request::Add(text) => {
                let kept = self.shared.history().add_text(&text, &self.name());
                self.added(kept?)?;
            }
            Request::AddImage(file) => {
                let png = read_png(&file)?;
                let kept = self.shared.history().add_image(&png, &self.name());
                self.added(kept?)?;
            }
            Request::Pin(id, pinned) => {
                self.shared.history().set_pinned(&id, pinned)?;
                self.listener.received(None);
            }
            Request::Remove(id) => {
                self.shared.history().remove(&id)?;
                self.listener.received(None);
            }
            Request::Clear => {
                self.shared.clear()?;
                self.listener.cleared(true);
            }
            Request::Setup(ask) => {
                let (_, wizard) = self.core.setup.get().context("HubClip is starting")?;
                let view = wizard.ask(ask);
                let view = self.core.status.setup_view(view, &self.core.store);
                return Ok(Answer::Setup(view));
            }
            Request::ShowOnTv => {
                ensure!(tv.enabled, "no TV is set up");
                let done = screen::connect(&tv.host)?.show(tv.hdmi)?;
                ensure!(done != screen::Switched::TvOff, "the TV is off");
            }
            Request::Update => {
                if let Some((updater, last)) = UPDATER.get() {
                    // So that whoever asked does not take the last answer for this one.
                    *last.lock().unwrap() = update::Status::Looking;
                    updater.ask();
                }
            }
            Request::Prefer(_)
            | Request::Pair
            | Request::EnableScreen(..)
            | Request::RemoveScreen(_) => bail!("change this in HubClip's settings"),
        }
        let entries = self.shared.history().entries().to_vec();
        Ok(Answer::State(State {
            entries,
            folder: self.folder.clone(),
            name: self.name(),
            side: self.core.status.side(),
            tv_reachable: None,
            tv_name: tv.name.clone().filter(|_| tv.enabled),
            follows: tv.enabled,
            linked: *self.linked.lock().unwrap(),
            // The app keeps its own.
            preferences: Preferences::default(),
            version: update::VERSION.into(),
            update: UPDATER.get().map(|(_, last)| last.lock().unwrap().clone()),
            needs_setup: false,
            screens: self.core.store.screens(),
        }))
    }

    fn name(&self) -> String {
        let setup = self.core.setup.get();
        setup.map_or("Mac".into(), |(name, _)| name.clone())
    }

    fn added(&self, kept: bool) -> Result<()> {
        ensure!(kept, NOT_KEPT);
        self.shared.send();
        let newest = {
            let h = self.shared.history();
            h.entries().first().map(|e| clip(&h, e))
        };
        self.listener.received(newest);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ClipContent, Clips, Setup};
    use std::fs;

    #[derive(Default)]
    struct App(Mutex<Vec<String>>);

    impl ClipListener for App {
        fn linked(&self, _: Option<bool>) {}

        fn received(&self, newest: Option<Clip>) {
            self.0
                .lock()
                .unwrap()
                .push(match newest.map(|c| c.content) {
                    Some(ClipContent::Text { text }) => text,
                    Some(ClipContent::Image { width, .. }) => format!("{width} wide"),
                    None => "redraw".into(),
                });
        }

        fn cleared(&self, all: bool) {
            self.0.lock().unwrap().push(format!("cleared {all}"));
        }
    }

    #[test]
    fn the_app_hears_what_the_command_line_changes() {
        let dir = tempfile::tempdir().unwrap();
        let core = Arc::new(Core::open_in(dir.path().join("settings")).unwrap());
        let folder = dir.path().join("history");
        let clips = Clips::open(
            Some(core.clone()),
            folder.to_string_lossy().into_owned(),
            20,
            false,
        );
        let clips = Arc::new(clips.unwrap());
        let _setup = Setup::new(core.clone(), clips.clone(), "Sample Mac".into(), None).unwrap();
        let app = Arc::new(App::default());
        let command = Command {
            core,
            shared: clips.shared.clone(),
            folder,
            linked: clips.linked.clone(),
            listener: app.clone(),
        };
        let ask = |request| match command.answer(request) {
            Ok(Answer::State(state)) => Ok(state),
            Ok(Answer::Setup(_)) => panic!("expected the state"),
            Err(e) => Err(e),
        };
        ask(Request::Add("one".into())).unwrap();
        let state = ask(Request::Add("two".into())).unwrap();
        assert_eq!(state.entries.len(), 2);
        assert_eq!(state.entries[0].source, "Sample Mac");
        let old = state.entries[1].id.clone();
        ask(Request::Copy(old.clone())).unwrap();
        ask(Request::Pin(old.clone(), true)).unwrap();
        let state = ask(Request::Clear).unwrap();
        assert_eq!(state.entries.len(), 1);
        assert!(ask(Request::Remove(old)).unwrap().entries.is_empty());
        assert!(ask(Request::Add("  ".into())).is_err());
        let text = dir.path().join("text.png");
        fs::write(&text, "no picture").unwrap();
        assert!(ask(Request::AddImage(text)).is_err());
        assert!(ask(Request::Prefer(Preferences::default())).is_err());
        assert_eq!(
            *app.0.lock().unwrap(),
            ["one", "two", "one", "redraw", "cleared true", "redraw"]
        );
    }
}
