//! Runs slow work outside the lock that answers the window.
use super::*;
use std::sync::mpsc::RecvTimeoutError;

impl Inner {
    pub(super) fn worker(
        self: &Arc<Self>,
        s: &Session,
        run: impl FnOnce(Arc<Self>, Stop) + Send + 'static,
    ) {
        let me = self.clone();
        let stop = s.stop.clone();
        thread::spawn(move || {
            if !stop.is_stopped() {
                run(me, stop);
            }
        });
    }

    /// A worker superseded by a window action cannot publish a stale result.
    pub(super) fn update(&self, stop: &Stop, apply: impl FnOnce(&mut Session)) {
        let mut s = self.state.lock().unwrap();
        if !stop.is_stopped() {
            apply(&mut s);
        }
    }

    pub(super) fn find(self: &Arc<Self>, s: &mut Session) {
        s.go(Step::TvSearch);
        s.abandon_tv();
        s.set_found(Vec::new());
        s.monitors = MonitorSetup::default();
        s.view.monitors.clear();
        self.worker(s, |me, stop| {
            let found = me.host.find();
            if stop.is_stopped() {
                return;
            }
            let monitors = me.host.list_monitors();
            me.update(&stop, |s| {
                let failed = found.is_err();
                s.set_found(found.unwrap_or_default());
                s.set_monitors(monitors);
                s.screen_list();
                if failed && s.view.step == Step::TvNone {
                    s.view.trouble = Some(Trouble::Other);
                }
            });
        });
    }

    pub(super) fn connect(self: &Arc<Self>, s: &mut Session, target: Target, reuse: bool) {
        // An input redo starts here too, before there is a discovery result.
        s.go(if s.view.joined && !reuse {
            Step::TvAllow
        } else if s.view.step == Step::TvNone || !s.has_choices() {
            Step::TvNone
        } else {
            Step::TvFound
        });
        s.busy = true;
        s.draft = None;
        s.saved_this_tv = false;
        s.view.input = None;
        s.view.tv = Some(target.name.clone());
        s.selected = Some(target.clone());
        self.worker(s, move |me, stop| {
            let _tv = me.tv_work.lock().unwrap();
            if stop.is_stopped() {
                return;
            }
            let connected = me.host.connect(&target, reuse, &stop, &|| {
                me.update(&stop, |s| s.view.step = Step::TvAllow);
            });
            me.update(&stop, |s| match connected {
                Ok(connected) => {
                    s.draft = Some(Draft {
                        target,
                        address: connected.address,
                        pairing: Arc::new(connected.pairing),
                        on_screen: connected.input,
                    });
                    s.hdmi();
                }
                Err(trouble) => {
                    if trouble == Trouble::NotAllowed {
                        s.add_choice(target);
                        s.go(Step::TvFound);
                    } else {
                        s.go(Step::TvNone);
                    }
                    s.view.trouble = Some(trouble);
                }
            });
        });
    }

    pub(super) fn save_input(self: &Arc<Self>, s: &mut Session, hdmi: u8) {
        let Some(draft) = s.draft.clone() else { return };
        s.busy = true;
        s.view.trouble = None;
        self.worker(s, move |me, stop| me.accept_input(&stop, draft, hdmi));
    }

    fn accept_input(self: &Arc<Self>, stop: &Stop, mut draft: Draft, hdmi: u8) {
        let result = self
            .host
            .save_input(&draft.target, draft.address, hdmi, &draft.pairing);
        let screens: Vec<_> = if result.is_ok() {
            self.host
                .present()
                .screens
                .into_iter()
                .filter(|screen| screen.enabled)
                .collect()
        } else {
            Vec::new()
        };
        self.update(stop, |s| {
            s.busy = false;
            if result.is_ok() {
                // The settings may know the name of a TV found by its address.
                if let Some(tv) = screens.iter().find(|screen| screen.screen == ScreenId::Tv) {
                    draft.target.name.clone_from(&tv.name);
                }
                s.view.screens = screens;
                s.input = Some(hdmi);
                s.saved_tv = Some(draft.target.name.clone());
                s.saved_this_tv = true;
                draft.on_screen = Some(hdmi);
                s.draft = Some(draft);
                s.view.done.tv = true;
                s.view.done.input = true;
                self.after_input(s);
            } else {
                if s.view.step == Step::HdmiTry {
                    s.go(Step::HdmiPick);
                }
                s.view.trouble = Some(Trouble::CouldNotSave);
            }
        });
    }

    pub(super) fn try_input(self: &Arc<Self>, s: &mut Session, hdmi: u8) {
        let Some(draft) = s.draft.clone() else { return };
        let (send, receive) = mpsc::channel();
        s.go(Step::HdmiTry);
        s.view.input = Some(hdmi);
        s.confirm = Some(send);
        self.worker(s, move |me, stop| {
            let _tv = me.tv_work.lock().unwrap();
            if stop.is_stopped() {
                return;
            }
            let mut trial = me.host.trial(&draft.target, draft.pairing.clone());
            let result = trial.start(hdmi).and_then(|()| {
                loop {
                    if stop.is_stopped() {
                        break Ok(false);
                    }
                    let seconds = trial.seconds_left();
                    me.update(&stop, |s| s.view.seconds_left = seconds);
                    let wait = if seconds == 0 { Duration::ZERO } else { POLL };
                    match receive.recv_timeout(wait) {
                        Ok(()) if !stop.is_stopped() => break trial.confirm(),
                        Ok(()) | Err(RecvTimeoutError::Disconnected) => break Ok(false),
                        Err(RecvTimeoutError::Timeout) if seconds == 0 => break Ok(false),
                        Err(RecvTimeoutError::Timeout) => {}
                    }
                }
            });
            match result {
                Ok(true) => me.accept_input(&stop, draft, hdmi),
                result => {
                    me.update(&stop, |s| {
                        // The picker can reopen now. Its next trial waits for the TV here.
                        s.view.step = Step::HdmiPick;
                        s.view.seconds_left = 0;
                        s.confirm = None;
                        s.busy = false;
                    });
                    let restored = trial.restore();
                    if result.is_err() || restored.is_err() {
                        me.update(&stop, |s| s.view.trouble = Some(Trouble::TvUnreachable));
                    }
                }
            }
        });
    }

    pub(super) fn learn(self: &Arc<Self>, s: &mut Session) {
        s.go(Step::Learn);
        s.busy = true;
        s.learned = None;
        s.progress(Progress::default());
        self.worker(s, |me, stop| {
            let _learning = me.learning.lock().unwrap();
            if stop.is_stopped() {
                return;
            }
            let pause = me.host.pause_for_learning();
            let result = me
                .host
                .learn(&stop, &mut |p| me.update(&stop, |s| s.progress(p)));
            drop(pause);
            me.update(&stop, |s| {
                s.view.settling = false;
                match result {
                    Ok(Some(Learned::Known(hub))) => {
                        s.learned = Some(hub);
                        s.go(Step::Learned);
                    }
                    Ok(Some(Learned::NoTrace(hub))) => {
                        s.learned = Some(hub);
                        s.go(Step::LearnTrace);
                    }
                    Ok(_) => s.go(Step::LearnNone),
                    Err(_) => {
                        s.go(Step::LearnNone);
                        s.view.trouble = Some(Trouble::Other);
                    }
                }
            });
        });
    }

    pub(super) fn show(self: &Arc<Self>, s: &mut Session, learned: Option<Model>) {
        if learned.is_some() {
            s.busy = true;
        } else {
            s.go(Step::Code);
        }
        let host = self.host.clone();
        let previous_step = s.view.step;
        self.worker(s, move |me, stop| {
            if let Some(hub) = learned {
                let saved = me.host.save_hub(&hub);
                me.update(&stop, |s| {
                    s.busy = false;
                    if saved.is_ok() {
                        // Keep this work token when moving on to advertise the digits.
                        s.view.step = Step::Code;
                        s.view.done.hub = true;
                        s.view.replug = hub.replug_counts;
                        s.view.trouble = None;
                    } else {
                        s.learned = Some(hub);
                        s.view.step = previous_step;
                        s.view.trouble = Some(Trouble::CouldNotSave);
                    }
                });
                if saved.is_err() || stop.is_stopped() {
                    return;
                }
            }
            let Ok(offer) = Offer::with_clock(move || host.now()).map(Arc::new) else {
                me.update(&stop, |s| s.view.trouble = Some(Trouble::Other));
                return;
            };
            me.update(&stop, |s| s.offer = Some(offer.clone()));
            let present = me.host.present();
            let shown = me.host.show(&offer, &present, &stop);
            me.update(&stop, |s| match shown {
                Ok(Some(peer)) => {
                    s.go(Step::Check);
                    s.view.peer = Some(peer.name);
                    s.view.done.peer = true;
                }
                Ok(None) => {}
                Err(error) => {
                    s.offer = None;
                    s.view.trouble = Some(if error.is::<crate::pairing::Failed>() {
                        Trouble::CouldNotSave
                    } else {
                        Trouble::Other
                    });
                }
            });
        });
    }

    pub(super) fn join(self: &Arc<Self>, s: &mut Session, digits: Digits) {
        s.go(Step::Join);
        s.busy = true;
        s.view.joining = true;
        self.worker(s, move |me, stop| {
            let result = me.host.join(&digits, &stop);
            let hub = me.host.present().hub;
            let monitors = if result.is_ok() && !stop.is_stopped() {
                me.host.list_monitors()
            } else {
                Vec::new()
            };
            me.update(&stop, |s| match result {
                Ok(joined) => {
                    s.view.joined = true;
                    s.monitors = MonitorSetup::default();
                    s.set_monitors(monitors);
                    s.monitors.offer_after_tv = !s.monitors.found.is_empty();
                    s.view.peer = Some(joined.peer.name);
                    s.view.done.peer = true;
                    s.view.done.hub |= joined.hub;
                    s.view.replug = hub.is_some_and(|hub| hub.replug_counts);
                    if s.only_links {
                        s.go(Step::Check);
                    } else if let Some(target) = joined.target {
                        s.set_found(vec![target.clone()]);
                        me.connect(s, target, false);
                    } else {
                        me.after_input(s);
                    }
                }
                Err(trouble) => {
                    s.go(Step::Join);
                    s.view.trouble = Some(trouble);
                }
            });
        });
    }
}
