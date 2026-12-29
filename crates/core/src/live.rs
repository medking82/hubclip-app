//! Settings shared by the window and the running modules.
use crate::asking::Asking;
use crate::config::{self, Config};
use crate::links::{self, Link, Links};
use crate::settings_stamp::Stamp;
use crate::stop::Stop;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, RwLock, Weak};
use std::thread;
use std::time::Duration;

const POLL: Duration = Duration::from_secs(1);

#[derive(Clone, Default, PartialEq)]
pub struct Snapshot {
    pub config: Config,
    pub clipboard_key: Option<[u8; 32]>,
    /// Other computers linked before, besides the one of `clipboard_key`.
    pub others: Vec<Link>,
}

#[derive(Default)]
pub struct Live {
    pub(crate) asking: Asking,
    state: Mutex<(u64, Arc<Snapshot>)>,
    changed: Condvar,
    workers: Mutex<Vec<Weak<thread::Thread>>>,
    pause: Arc<Pauses>,
    switching: RwLock<()>,
    saving: Mutex<()>,
}

impl Live {
    pub fn new(config: Config, clipboard_key: Option<[u8; 32]>) -> Self {
        Self {
            state: Mutex::new((
                0,
                Arc::new(Snapshot {
                    config,
                    clipboard_key,
                    others: Vec::new(),
                }),
            )),
            ..Self::default()
        }
    }

    #[cfg(test)]
    pub(crate) fn with_asking_time(time: Duration) -> Self {
        Self {
            asking: Asking::with_time(time),
            ..Self::default()
        }
    }

    /// Reads the same settings as the command line. A damaged key leaves local
    /// history available.
    pub fn open(dir: &Path) -> anyhow::Result<Self> {
        let config = config::load_in(dir)?;
        let key = config::load_clipboard_key_in(dir).unwrap_or_else(|e| {
            crate::log!("clipboard: {e:#}");
            None
        });
        let others = Links::load(dir).unwrap_or_else(|e| {
            crate::log!("clipboard: {e:#}");
            Links::default()
        });
        let live = Self::new(config, key);
        Arc::make_mut(&mut live.state.lock().unwrap().1).others = others.others;
        Ok(live)
    }

    /// The revision can be passed to `wait` even if another save races this read.
    pub fn current(&self) -> (u64, Arc<Snapshot>) {
        self.state.lock().unwrap().clone()
    }

    /// Publishes a complete set of settings. Identical saves wake nobody.
    pub fn replace(&self, config: Config, clipboard_key: Option<[u8; 32]>) {
        self.publish(
            None,
            Snapshot {
                config,
                clipboard_key,
                others: self.current().1.others.clone(),
            },
        );
    }

    #[cfg(test)]
    #[cfg_attr(target_os = "macos", allow(dead_code))]
    pub(crate) fn set(&self, next: Arc<Snapshot>) {
        self.publish(None, (*next).clone());
    }

    fn publish(&self, read_at: Option<u64>, next: Snapshot) -> bool {
        let mut state = self.state.lock().unwrap();
        if read_at.is_some_and(|revision| revision != state.0) {
            return false;
        }
        if *state.1 != next {
            *state = (state.0 + 1, Arc::new(next));
            self.changed.notify_all();
            let mut workers = self.workers.lock().unwrap();
            workers.retain(|worker| {
                if let Some(worker) = worker.upgrade() {
                    worker.unpark();
                    true
                } else {
                    false
                }
            });
        }
        true
    }

    /// Waits for a different revision, or returns the current one on timeout.
    pub fn wait(&self, revision: u64, timeout: Duration) -> (u64, Arc<Snapshot>) {
        self.changed
            .wait_timeout_while(self.state.lock().unwrap(), timeout, |s| s.0 == revision)
            .unwrap()
            .0
            .clone()
    }

    /// Picks up settings saved by this process or by another one. A bad edit
    /// leaves the last usable settings in place until the file is fixed.
    pub fn watch(&self, dir: &Path) {
        self.watch_until(dir, &Stop::default());
    }

    fn watch_until(&self, dir: &Path, stop: &Stop) {
        let config_path = dir.join("config.toml");
        let key_paths = [dir.join("clipboard-key"), dir.join(links::FILE)];
        let mut seen = None;
        while !stop.is_stopped() {
            let stamps = (
                Stamp::at(&config_path),
                key_paths.each_ref().map(|path| Stamp::at(path)),
            );
            let config_changed = seen.as_ref().is_none_or(|(config, _)| stamps.0 != *config);
            let key_changed = seen.as_ref().is_none_or(|(_, key)| stamps.1 != *key);
            if config_changed || key_changed {
                let (published, _) = self.read(dir, config_changed, key_changed);
                if published {
                    seen = Some(stamps);
                }
            }
            stop.wait(POLL);
        }
    }

    /// Reads settings immediately after a save. A damaged file leaves its
    /// last usable value in place while the other file can still take effect.
    pub fn reload(&self, dir: &Path) -> anyhow::Result<()> {
        loop {
            let (published, result) = self.read(dir, true, true);
            if published {
                return result;
            }
        }
    }

    /// Keeps the watcher from publishing a settings batch while it can still be undone.
    pub(crate) fn settings_write(&self) -> std::sync::MutexGuard<'_, ()> {
        self.saving.lock().unwrap()
    }

    fn read(&self, dir: &Path, config: bool, key: bool) -> (bool, anyhow::Result<()>) {
        let _saving = self.settings_write();
        self.read_written(dir, config, key)
    }

    /// Publishes a complete batch before releasing the settings write guard.
    pub(crate) fn reload_written(&self, dir: &Path) {
        while !self.read_written(dir, true, true).0 {}
    }

    fn read_written(&self, dir: &Path, config: bool, key: bool) -> (bool, anyhow::Result<()>) {
        let (revision, old) = self.current();
        let mut next = (*old).clone();
        let config = if config {
            config::load_in(dir).map(|config| next.config = config)
        } else {
            Ok(())
        };
        let key = if key {
            let others = Links::load(dir).map(|links| next.others = links.others);
            let key = config::load_clipboard_key_in(dir).map(|key| next.clipboard_key = key);
            key.and(others)
        } else {
            Ok(())
        };
        // A save or another reader may have published while the files were open.
        (self.publish(Some(revision), next), config.and(key))
    }

    /// Button presses only report the side until the last guard is dropped.
    pub fn pause(&self) -> Pause {
        let pause = self.pause_new_presses();
        // Invalidate presses first, then wait for an accepted switch to finish.
        drop(self.switching.write().unwrap());
        pause
    }

    /// Lets a link enforce its deadline even if a switch is still finishing.
    pub(crate) fn pause_new_presses(&self) -> Pause {
        self.pause.change(|held| *held += 1);
        self.asking.cancel_waiting();
        Pause(self.pause.clone())
    }

    pub(crate) fn pause_state(&self) -> PauseState {
        let state = self.pause.state.load(Ordering::Acquire);
        PauseState {
            held: state & 1 != 0,
            generation: state >> 1,
        }
    }

    pub(crate) fn can_follow(&self, generation: u64) -> bool {
        self.pause_state().can_follow(generation)
    }

    pub(crate) fn while_following<T>(
        &self,
        generation: u64,
        show: impl FnOnce() -> T,
    ) -> Option<T> {
        if !self.can_follow(generation) {
            return None;
        }
        // Admit the reader before a pause can publish its state and wait.
        let admission = self.pause.held.lock().unwrap();
        if !self.can_follow(generation) {
            return None;
        }
        let _switch = self.switching.read().unwrap();
        drop(admission);
        Some(show())
    }

    /// Only a change to this module's settings replaces its worker. Joining
    /// first lets the replacement use the same resources as its predecessor.
    pub(crate) fn run<T: Clone + PartialEq + Send>(
        &self,
        stop: &Stop,
        select: impl Fn(&Snapshot) -> T,
        work: impl Fn(T, &Stop) + Sync,
    ) {
        let wake = stop.wake_thread();
        {
            let mut workers = self.workers.lock().unwrap();
            workers.retain(|worker| worker.strong_count() != 0);
            workers.push(Arc::downgrade(&wake));
        }
        while !stop.is_stopped() {
            let (mut revision, snapshot) = self.current();
            let settings = select(&snapshot);
            thread::scope(|scope| {
                let cancel = Stop::default();
                let worker = scope.spawn({
                    let cancel = cancel.clone();
                    let settings = settings.clone();
                    let work = &work;
                    move || work(settings, &cancel)
                });
                while !stop.is_stopped() {
                    let (next, snapshot) = self.current();
                    if next != revision && select(&snapshot) != settings {
                        break;
                    }
                    if next == revision {
                        thread::park();
                    }
                    revision = next;
                }
                cancel.stop();
                worker.join().unwrap();
            });
        }
    }
}

#[derive(Clone, Copy, Default)]
pub(crate) struct PauseState {
    pub(crate) held: bool,
    pub(crate) generation: u64,
}

impl PauseState {
    fn can_follow(self, generation: u64) -> bool {
        !self.held && self.generation == generation
    }
}

#[derive(Default)]
struct Pauses {
    held: Mutex<usize>,
    // Publish the paused bit and generation together for the USB watcher.
    state: AtomicU64,
}

impl Pauses {
    fn change(&self, change: impl FnOnce(&mut usize)) {
        let mut held = self.held.lock().unwrap();
        change(&mut held);
        let generation = (self.state.load(Ordering::Relaxed) >> 1) + 1;
        self.state
            .store((generation << 1) | u64::from(*held != 0), Ordering::Release);
    }
}

#[must_use = "following resumes when the guard is dropped"]
pub struct Pause(Arc<Pauses>);

impl Drop for Pause {
    fn drop(&mut self) {
        self.0.change(|held| *held -= 1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{follow, settings, sharing};
    use std::sync::mpsc;

    #[derive(Debug, PartialEq)]
    enum Work {
        Tv(Option<u8>),
        Clipboard(Option<u8>, Option<String>),
        Stopped,
    }

    #[test]
    fn a_save_between_reading_and_waiting_is_seen_immediately() {
        let live = Live::default();
        let (before, old) = live.current();
        live.replace(Config::default(), Some([7; 32]));
        live.publish(Some(before), (*old).clone());
        let now = std::time::Instant::now();
        let (after, settings) = live.wait(before, Duration::from_secs(5));
        assert_eq!(after, before + 1);
        assert_eq!(settings.clipboard_key, Some([7; 32]));
        assert!(now.elapsed() < Duration::from_secs(1));
    }

    #[test]
    fn reload_applies_a_save_immediately_and_keeps_the_last_usable_value() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path();
        let live = Live::open(path).unwrap();
        settings::apply_in(
            path,
            settings::Changes {
                tv_host: Some("192.0.2.8"),
                tv_hdmi: Some(3),
                ..settings::Changes::default()
            },
        )
        .unwrap();
        live.reload(path).unwrap();
        let (revision, before) = live.current();
        assert_eq!(before.config.tv.hdmi, 3);
        live.reload(path).unwrap();
        assert_eq!(live.current().0, revision);

        config::write_private(&path.join("config.toml"), b"invalid = [").unwrap();
        config::write_private(&path.join("clipboard-key"), "17".repeat(32).as_bytes()).unwrap();
        assert!(live.reload(path).is_err());
        let (after, snapshot) = live.current();
        assert_eq!(after, revision + 1);
        assert_eq!(snapshot.config.tv.hdmi, 3);
        assert_eq!(snapshot.clipboard_key, Some([0x17; 32]));
    }

    #[test]
    fn saves_only_replace_the_worker_whose_settings_changed() {
        struct StopOnDrop(Stop);
        impl Drop for StopOnDrop {
            fn drop(&mut self) {
                self.0.stop();
            }
        }

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path();
        let live = Live::open(path).unwrap();
        let stop = Stop::default();
        let (tv, television) = mpsc::channel();
        let (sync, clipboard) = mpsc::channel();
        let next = |rx: &mpsc::Receiver<_>| rx.recv_timeout(Duration::from_secs(3)).unwrap();
        let set_tv = |hdmi, enabled| {
            settings::apply_in(
                path,
                settings::Changes {
                    tv_host: Some("192.0.2.8"),
                    tv_hdmi: Some(hdmi),
                    tv_enabled: Some(enabled),
                    ..settings::Changes::default()
                },
            )
            .unwrap()
        };
        let set_key = |digit: char| {
            let key: String = std::iter::repeat_n(digit, 64).collect();
            config::write_private(&path.join("clipboard-key"), key.as_bytes()).unwrap();
        };

        thread::scope(|scope| {
            let _stop = StopOnDrop(stop.clone());
            scope.spawn(|| live.watch_until(path, &stop));
            scope.spawn(|| {
                live.run(&stop, follow::settings, |settings, cancel| {
                    tv.send(Work::Tv(
                        settings
                            .as_ref()
                            .and_then(|(_, tv, _)| tv.as_ref().map(|tv| tv.hdmi)),
                    ))
                    .unwrap();
                    if settings.is_some() {
                        cancel.wait(Duration::from_secs(60));
                        tv.send(Work::Stopped).unwrap();
                    }
                })
            });
            scope.spawn(|| {
                live.run(&stop, sharing::links, |links, cancel| {
                    let link = links.into_iter().next();
                    let key = link.as_ref().map(|link| link.key);
                    let peer = link.and_then(|link| link.peer);
                    sync.send(Work::Clipboard(key.map(|k| k[0]), peer)).unwrap();
                    if key.is_some() {
                        cancel.wait(Duration::from_secs(60));
                        sync.send(Work::Stopped).unwrap();
                    }
                })
            });

            assert_eq!(next(&television), Work::Tv(None));
            assert_eq!(next(&clipboard), Work::Clipboard(None, None));
            set_tv(2, true);
            assert_eq!(next(&television), Work::Tv(Some(2)));
            set_key('1');
            assert_eq!(next(&clipboard), Work::Clipboard(Some(0x11), None));

            set_tv(3, true);
            assert_eq!(next(&television), Work::Stopped);
            assert_eq!(next(&television), Work::Tv(Some(3)));
            assert!(clipboard.try_recv().is_err());

            set_key('2');
            assert_eq!(next(&clipboard), Work::Stopped);
            assert_eq!(next(&clipboard), Work::Clipboard(Some(0x22), None));
            settings::apply_in(
                path,
                settings::Changes {
                    clipboard_peer: Some(Some("peer.example")),
                    ..settings::Changes::default()
                },
            )
            .unwrap();
            assert_eq!(next(&clipboard), Work::Stopped);
            assert_eq!(
                next(&clipboard),
                Work::Clipboard(Some(0x22), Some("peer.example".into()))
            );
            assert!(television.try_recv().is_err());

            let (before, snapshot) = live.current();
            config::write_private(
                &path.join("config.toml"),
                &std::fs::read(path.join("config.toml")).unwrap(),
            )
            .unwrap();
            set_key('2');
            live.replace(snapshot.config.clone(), snapshot.clipboard_key);
            let (after, _) = live.wait(before, POLL * 2);
            assert_eq!(after, before);
            assert!(television.try_recv().is_err());
            assert!(clipboard.try_recv().is_err());

            set_tv(3, false);
            assert_eq!(next(&television), Work::Stopped);
            assert_eq!(next(&television), Work::Tv(None));
            std::fs::remove_file(path.join("clipboard-key")).unwrap();
            assert_eq!(next(&clipboard), Work::Stopped);
            assert_eq!(next(&clipboard), Work::Clipboard(None, None));
        });
    }
}
