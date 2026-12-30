//! Saves accepted steps and keeps the previous bytes until a link is confirmed.
use super::{Done, Present, Target};
use crate::asking::same_serial;
use crate::links::{self, Link, Links};
use crate::local::{ScreenId, ScreenInfo, screens};
use crate::monitor::Identity;
use crate::settings::{Changes, MonitorChange};
use crate::{address, config, hub::Model, live::Live, settings, tv::Pairing};
use anyhow::{Context, Result, ensure};
use std::fs;
use std::io::ErrorKind;
use std::net::{IpAddr, Ipv4Addr};
use std::path::{Path, PathBuf};
use std::sync::{Arc, MutexGuard};
use zeroize::Zeroizing;

const MARKER: &str = "setup-seen";
const NEW: &str = "new ";

/// The settings on disk and the copy used by the running workers.
#[derive(Clone)]
pub struct Store {
    pub dir: PathBuf,
    pub live: Arc<Live>,
}

impl Store {
    pub(super) fn present(&self) -> Present {
        let (_, snapshot) = self.live.current();
        let text = fs::read_to_string(self.dir.join("config.toml")).unwrap_or_default();
        let doc = text.parse::<toml_edit::DocumentMut>().unwrap_or_default();
        let tv = &snapshot.config.tv;
        let paired = !tv.host.is_empty() && self.dir.join("tv-pairing").is_file();
        // Before there was a wizard, a TV was only set up with a hub that works.
        let has_hub = doc.contains_key("hub") || (paired && !self.began_here());
        Present {
            target: (!tv.host.is_empty()).then(|| Target::new(tv.host.clone(), tv.name.clone())),
            input: (!tv.host.is_empty()).then_some(tv.hdmi),
            hub: has_hub.then(|| snapshot.config.hub.clone()),
            peer: snapshot.config.clipboard.peer.clone(),
            paired,
            screens: screens(&snapshot.config),
            done: Done {
                tv: paired,
                input: paired,
                hub: has_hub,
                peer: snapshot.clipboard_key.is_some(),
            },
        }
    }

    pub(super) fn needed(&self) -> bool {
        let (_, snapshot) = self.live.current();
        if !snapshot.config.tv.host.is_empty()
            || !snapshot.config.monitors.is_empty()
            || snapshot.clipboard_key.is_some()
            || exists(&self.dir.join("clipboard-key"))
            || exists(&self.dir.join(MARKER))
        {
            return false;
        }
        match fs::read_to_string(self.dir.join("config.toml")) {
            Ok(text) => text
                .parse::<toml_edit::DocumentMut>()
                .is_ok_and(|doc| !doc.contains_key("tv")),
            Err(error) => error.kind() == ErrorKind::NotFound,
        }
    }

    pub(super) fn mark(&self, finished: bool) -> Result<()> {
        config::private_dir(&self.dir)?;
        let marker = self.dir.join(MARKER);
        if !finished && exists(&marker) {
            return Ok(());
        }
        let ended = if finished { "finished" } else { "dismissed" };
        let new = if self.began_here() || !self.dir.join("tv-pairing").is_file() {
            NEW
        } else {
            ""
        };
        config::write_private(&marker, format!("{new}{ended}\n").as_bytes())
    }

    /// Whether the TV was set up by the wizard, so that a hub it did not learn
    /// was skipped rather than there from before.
    fn began_here(&self) -> bool {
        fs::read_to_string(self.dir.join(MARKER)).is_ok_and(|text| text.starts_with(NEW))
    }

    pub(super) fn input(
        &self,
        target: &Target,
        address: Option<IpAddr>,
        hdmi: u8,
        pairing: &Pairing,
    ) -> Result<()> {
        if !self.began_here() && !self.dir.join("tv-pairing").is_file() {
            config::private_dir(&self.dir)?;
            config::write_private(&self.dir.join(MARKER), format!("{NEW}started\n").as_bytes())?;
        }
        let mut saved = self.save(
            settings::Changes {
                tv_host: Some(&target.host),
                tv_name: target.known_name(),
                tv_hdmi: Some(hdmi),
                tv_enabled: Some(true),
                ..Default::default()
            },
            Some(pairing),
            None,
        )?;
        // The name may not be found later, though it was just now.
        if let Some(address) = address
            && target.host.parse::<IpAddr>().is_err()
            && let Err(error) = saved.address(&target.host, address)
        {
            saved.undo().context("restoring the previous settings")?;
            return Err(error);
        }
        saved.commit();
        Ok(())
    }

    pub(super) fn hub(&self, hub: &Model) -> Result<()> {
        self.save(
            settings::Changes {
                hub: Some(hub),
                record_hub: true,
                ..Default::default()
            },
            None,
            None,
        )?
        .commit();
        Ok(())
    }

    pub(super) fn peer(
        &self,
        name: &str,
        key: &[u8; 32],
        host: Option<&str>,
        address: Option<Ipv4Addr>,
        hub: Option<&Model>,
    ) -> Result<Saved<'_>> {
        let snapshot = self.live.current().1;
        let old = snapshot.clipboard_key.map(|key| Link {
            name: None,
            peer: snapshot.config.clipboard.peer.clone(),
            key,
        });
        let new = Link {
            name: Some(name.into()),
            peer: host.map(Into::into),
            key: *key,
        };
        let mut saved = self.save(
            settings::Changes {
                hub,
                record_hub: hub.is_some(),
                clipboard_peer: Some(host),
                clipboard_sync: Some(true),
                ..Default::default()
            },
            None,
            Some(key),
        )?;
        // The name may not be found later, though it was while they paired.
        let kept = saved.keep(old, &new).and_then(|()| match (host, address) {
            (Some(host), Some(address)) => saved.address(host, address.into()),
            _ => Ok(()),
        });
        if let Err(error) = kept {
            saved.undo().context("restoring the previous settings")?;
            return Err(error);
        }
        Ok(saved)
    }

    fn save(
        &self,
        changes: settings::Changes<'_>,
        pairing: Option<&Pairing>,
        key: Option<&[u8; 32]>,
    ) -> Result<Saved<'_>> {
        self.transaction(|saved| {
            if let Some(pairing) = pairing {
                let path = saved.remember(self.dir.join("tv-pairing"))?;
                let text = Zeroizing::new(format!("{}\n{}\n", pairing.key, pairing.certificate));
                config::write_private(&path, text.as_bytes())?;
            }
            if let Some(key) = key {
                let path = saved.remember(self.dir.join("clipboard-key"))?;
                let text =
                    Zeroizing::new(key.iter().map(|b| format!("{b:02x}")).collect::<String>());
                config::write_private(&path, text.as_bytes())?;
            }
            settings::apply_in(&self.dir, changes)
        })
    }

    pub(super) fn monitor(&self, id: &Identity, input: u8, connected: &[Identity]) -> Result<()> {
        let monitor = config::MonitorConfig {
            enabled: true,
            maker: id.maker.clone(),
            model: id.model,
            serial: id.serial,
            serial_text: id.serial_text.clone(),
            name: id.name.clone(),
            input,
        };
        self.transaction(|_| {
            let current = config::load_in(&self.dir)?;
            let mut matches = current
                .monitors
                .iter()
                .filter(|m| {
                    m.maker == id.maker
                        && same_serial(
                            m.serial,
                            m.serial_text.as_deref(),
                            id.serial,
                            id.serial_text.as_deref(),
                        ) == Some(true)
                })
                .map(config::MonitorConfig::identity);
            let change = match (matches.next(), matches.next()) {
                (Some(old), None) if !connected.contains(&old) && &old != id => Some(old),
                _ => None,
            };
            let change = change
                .as_ref()
                .map_or(MonitorChange::Save(&monitor), |old| {
                    MonitorChange::Replace(old, &monitor)
                });
            settings::apply_in(
                &self.dir,
                Changes {
                    monitor: Some(change),
                    ..Changes::default()
                },
            )
        })?
        .commit();
        Ok(())
    }

    /// Includes screens that are set up but switched off.
    pub fn screens(&self) -> Vec<ScreenInfo> {
        screens(&self.live.current().1.config)
    }

    pub fn enable_screen(&self, screen: &ScreenId, enabled: bool) -> Result<()> {
        self.transaction(|_| {
            let changes = match screen {
                ScreenId::Tv => {
                    ensure!(
                        !config::load_in(&self.dir)?.tv.host.is_empty(),
                        "no TV is set up"
                    );
                    Changes {
                        tv_enabled: Some(enabled),
                        ..Changes::default()
                    }
                }
                ScreenId::Monitor(id) => Changes {
                    monitor: Some(MonitorChange::Enable(id, enabled)),
                    ..Changes::default()
                },
            };
            settings::apply_in(&self.dir, changes)
        })?
        .commit();
        Ok(())
    }

    pub fn remove_screen(&self, screen: &ScreenId) -> Result<()> {
        self.transaction(|saved| {
            let marker = self.dir.join(MARKER);
            if !exists(&marker) {
                saved.remember(marker.clone())?;
                self.mark(false)?;
            }
            match screen {
                ScreenId::Tv => {
                    let current = config::load_in(&self.dir)?;
                    ensure!(!current.tv.host.is_empty(), "no TV is set up");
                    let pairing = self.dir.join("tv-pairing");
                    // Keep the implicit hub from settings written before the wizard.
                    let legacy = pairing.is_file() && !self.began_here();
                    settings::apply_in(
                        &self.dir,
                        Changes {
                            remove_tv: true,
                            hub: legacy.then_some(&current.hub),
                            record_hub: legacy,
                            ..Changes::default()
                        },
                    )?;
                    // Delete last so an error can restore the settings while the pairing is still there.
                    match fs::remove_file(pairing) {
                        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
                        result => result.context("removing the TV pairing"),
                    }
                }
                ScreenId::Monitor(id) => settings::apply_in(
                    &self.dir,
                    Changes {
                        monitor: Some(MonitorChange::Remove(id)),
                        ..Changes::default()
                    },
                ),
            }
        })?
        .commit();
        Ok(())
    }

    fn transaction(&self, edit: impl FnOnce(&mut Saved<'_>) -> Result<()>) -> Result<Saved<'_>> {
        let mut saved = Saved {
            store: self,
            _guard: self.live.settings_write(),
            originals: Vec::new(),
        };
        config::private_dir(&self.dir)?;
        saved.remember(self.dir.join("config.toml"))?;
        if let Err(error) = edit(&mut saved) {
            saved.undo().context("restoring the previous settings")?;
            return Err(error);
        }
        Ok(saved)
    }
}

fn exists(path: &Path) -> bool {
    !matches!(fs::symlink_metadata(path), Err(e) if e.kind() == ErrorKind::NotFound)
}

type Original = (PathBuf, Option<Zeroizing<Vec<u8>>>);

pub(super) struct Saved<'a> {
    store: &'a Store,
    _guard: MutexGuard<'a, ()>,
    originals: Vec<Original>,
}

impl Saved<'_> {
    fn remember(&mut self, mut path: PathBuf) -> Result<PathBuf> {
        if fs::symlink_metadata(&path).is_ok_and(|m| m.is_symlink()) {
            path = fs::canonicalize(path)?;
        }
        let bytes = match fs::read(&path) {
            Ok(bytes) => Some(Zeroizing::new(bytes)),
            Err(error) if error.kind() == ErrorKind::NotFound => None,
            Err(error) => return Err(error.into()),
        };
        self.originals.push((path.clone(), bytes));
        Ok(path)
    }

    /// The computer linked until now stays linked beside the new one.
    fn keep(&mut self, old: Option<Link>, new: &Link) -> Result<()> {
        let path = self.remember(self.store.dir.join(links::FILE))?;
        // Damage must not keep anyone from linking again.
        let mut links = Links::load(&self.store.dir).unwrap_or_default();
        links.add(old, new);
        links.save(&path)
    }

    fn address(&mut self, host: &str, address: IpAddr) -> Result<()> {
        let path = address::last_address(&self.store.dir, host);
        config::private_dir(path.parent().context("the address has no folder")?)?;
        let path = self.remember(path)?;
        config::write_private(&path, address.to_string().as_bytes())
    }

    pub(super) fn commit(self) {
        // Publish while the watcher is still excluded, so key and peer change together.
        self.store.live.reload_written(&self.store.dir);
    }

    pub(super) fn undo(self) -> Result<()> {
        let mut result = Ok(());
        for (path, bytes) in self.originals.into_iter().rev() {
            let restored = match bytes {
                Some(bytes) if fs::read(&path).is_ok_and(|current| current == *bytes) => Ok(()),
                Some(bytes) => config::write_private(&path, &bytes),
                None => match fs::remove_file(path) {
                    Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
                    result => result.map_err(Into::into),
                },
            };
            result = result.and(restored);
        }
        result
    }
}
