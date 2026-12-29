//! The service's adapter for the wizard's network, hardware and settings.
use super::{Connected, Digits, Host, InputTrial, Joined, Present, Target, Trouble};
use super::{MonitorError, MonitorTarget, ReadOnly, Store};
use crate::hub::Model;
use crate::learn::{self, Learned, Progress};
use crate::monitor::Identity;
use crate::nearby::{self, Peer, Role};
use crate::pairing::{Code, Failed, Join, Offer};
use crate::resolver::Resolver;
use crate::stop::Stop;
use crate::sync::Shared;
use crate::trial::{self, Trial};
use crate::tv::{NotAllowed, Pairing, Tv};
use crate::{config, discover};
use anyhow::{Context, Result, ensure};
use std::cell::RefCell;
use std::net::IpAddr;
#[cfg(target_os = "linux")]
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Someone may have to look for the remote first.
const PERMISSION: Duration = Duration::from_secs(120);

pub(super) struct System {
    store: Store,
    shared: Arc<Shared>,
    resolver: Arc<Resolver>,
    name: String,
    local_name: Option<String>,
}

impl System {
    pub(super) fn new(
        store: Store,
        name: String,
        local_name: Option<String>,
        shared: Arc<Shared>,
    ) -> Self {
        Self {
            store,
            shared,
            resolver: Arc::default(),
            name,
            local_name,
        }
    }

    fn host(&self) -> Result<String> {
        local_host(&self.name, self.local_name.as_deref())
    }
}

/// The display name is only a fallback when the system cannot supply its local name.
pub(crate) fn local_host(name: &str, given: Option<&str>) -> Result<String> {
    let name = given.unwrap_or(name);
    let name = name.strip_suffix('.').unwrap_or(name);
    let name = match name.rsplit_once('.') {
        Some((label, suffix)) if suffix.eq_ignore_ascii_case("local") => label,
        _ => name,
    };
    // Linux and Windows call the computer by its host name, perhaps with a domain.
    let is_host = |ch: char| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.');
    let name = match name.split_once('.') {
        Some((label, _)) if given.is_none() && name.chars().all(is_host) => label,
        _ => name,
    };
    let host = format!("{name}.local");
    if nearby::local_host(&host).is_some() {
        return Ok(host);
    }
    ensure!(
        given.is_none(),
        "the computer has no usable local host name"
    );
    let words = name.split(|ch: char| !ch.is_ascii_alphanumeric());
    let words: Vec<_> = words.filter(|word| !word.is_empty()).collect();
    let mut label = words.join("-");
    label.truncate(63);
    let label = label.trim_end_matches('-');
    ensure!(
        !label.is_empty(),
        "the computer has no usable local host name"
    );
    Ok(format!("{label}.local"))
}

impl Host for System {
    fn now(&self) -> Instant {
        Instant::now()
    }

    fn present(&self) -> Present {
        self.store.present()
    }

    fn needed(&self) -> bool {
        self.store.needed()
    }

    fn mark(&self, finished: bool) -> Result<()> {
        self.store.mark(finished)
    }

    fn find(&self) -> Result<Vec<Target>> {
        let found = discover::tvs(Duration::from_secs(3))
            .inspect_err(|error| crate::log!("setup: looking for TVs: {error:#}"))?;
        crate::log!("setup: looking for TVs: {} answered", found.len());
        Ok(found
            .into_iter()
            .map(|tv| Target {
                host: tv.address.to_string(),
                name: tv.name,
            })
            .collect())
    }

    fn list_monitors(&self) -> Vec<MonitorTarget> {
        #[cfg(target_os = "linux")]
        {
            let found = linux_monitors().unwrap_or_default();
            found
                .into_iter()
                .map(|monitor| MonitorTarget {
                    identity: monitor.identity,
                    connector: monitor.connector,
                })
                .collect()
        }
        #[cfg(not(target_os = "linux"))]
        Vec::new()
    }

    fn open_monitor(&self, target: &MonitorTarget) -> Result<ReadOnly, MonitorError> {
        #[cfg(target_os = "linux")]
        {
            use crate::monitor::linux::{self, Bus, Error};
            let found = linux_monitors().map_err(|_| MonitorError::Silent)?;
            let mut matches = found
                .iter()
                .filter(|monitor| monitor.identity == target.identity);
            let monitor = matches.next().ok_or(MonitorError::Silent)?;
            if matches.next().is_some()
                || matches!(&monitor.bus, Bus::Known(_)
                if found.iter().any(|other| other.connector != monitor.connector && other.bus == monitor.bus))
            {
                return Err(MonitorError::Alike);
            }
            if monitor.connector != target.connector {
                return Err(MonitorError::Silent);
            }
            linux::open_monitor(monitor, Path::new(linux::DEVICE_DIR))
                .map(ReadOnly::new)
                .map_err(|error| match error.downcast_ref::<Error>() {
                    Some(Error::NoPermission) => MonitorError::Permission,
                    Some(Error::AmbiguousBus) => MonitorError::Alike,
                    // The step that asks for permission also loads the missing module.
                    Some(Error::NoBus) if monitor.bus != Bus::None && !has_i2c_devices() => {
                        MonitorError::Permission
                    }
                    _ => MonitorError::Silent,
                })
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = target;
            Err(MonitorError::Silent)
        }
    }

    fn save_monitor(&self, id: &Identity, input: u8) -> Result<()> {
        #[cfg(target_os = "linux")]
        let connected: Vec<_> = linux_monitors()?.into_iter().map(|m| m.identity).collect();
        #[cfg(not(target_os = "linux"))]
        let connected = [];

        self.store.monitor(id, input, &connected)
    }

    fn connect(
        &self,
        target: &Target,
        reuse: bool,
        stop: &Stop,
        prompt: &dyn Fn(),
    ) -> Result<Connected, Trouble> {
        let (_, snapshot) = self.store.live.current();
        let configured = &snapshot.config.tv.host;
        let same_tv = reuse
            && (configured.eq_ignore_ascii_case(&target.host)
                || target.host.parse().is_ok_and(|ip| {
                    !configured.is_empty()
                        && self
                            .resolver
                            .resolve(configured, 0, stop)
                            .is_ok_and(|addresses| addresses.contains(&ip))
                }));
        let old = same_tv
            .then(|| config::load_pairing_in(&self.store.dir).ok().flatten())
            .flatten();
        let connect = |pairing| {
            Tv::connect_for_setup(
                &target.host,
                pairing,
                PERMISSION,
                &self.resolver,
                stop,
                prompt,
            )
        };
        let registered = if let Some(old) = old.as_ref() {
            match connect(Some(old)) {
                Err(error) if error.is::<NotAllowed>() && !stop.is_stopped() => connect(None),
                result => result,
            }
        } else {
            connect(None)
        };
        let (mut tv, pairing) = registered.map_err(|error| {
            if !stop.is_stopped() {
                crate::log!("setup: connecting to the TV: {error:#}");
            }
            if error.is::<NotAllowed>() {
                Trouble::NotAllowed
            } else {
                Trouble::TvUnreachable
            }
        })?;
        let input = tv
            .on_screen()
            .map_err(|error| {
                crate::log!("setup: asking what the TV shows: {error:#}");
                Trouble::TvUnreachable
            })
            .map(|app| trial::hdmi_input(&app))?;
        Ok(Connected {
            pairing,
            address: tv.address(),
            input,
        })
    }

    fn trial(&self, target: &Target, pairing: Arc<Pairing>) -> Box<dyn InputTrial> {
        let host = target.host.clone();
        let resolver = self.resolver.clone();
        Box::new(Trial::new(move || {
            let (tv, _) = Tv::connect_for_setup(
                &host,
                Some(&pairing),
                Duration::ZERO,
                &resolver,
                &Stop::default(),
                &|| {},
            )?;
            Ok(Box::new(tv))
        }))
    }

    fn save_input(
        &self,
        target: &Target,
        address: Option<IpAddr>,
        hdmi: u8,
        pairing: &Pairing,
    ) -> Result<()> {
        self.store.input(target, address, hdmi, pairing)
    }

    fn pause_for_learning(&self) -> Box<dyn Send> {
        Box::new(self.shared.pause_for_learning())
    }

    fn learn(&self, stop: &Stop, report: &mut dyn FnMut(Progress)) -> Result<Option<Learned>> {
        learn::watch(|| stop.is_stopped(), report)
    }

    fn save_hub(&self, hub: &Model) -> Result<()> {
        self.store.hub(hub)
    }

    fn show(&self, offer: &Offer, present: &Present, stop: &Stop) -> Result<Option<Peer>> {
        offer.show(
            &self.name,
            &self.host()?,
            present
                .target
                .as_ref()
                .map(|target| (target.host.as_str(), target.known_name())),
            present.hub.as_ref(),
            || stop.is_stopped(),
            |key, peer| {
                ensure!(!stop.is_stopped(), "the wizard was closed");
                self.store
                    .peer(
                        &peer.name,
                        key,
                        sync_host(Role::Shows, peer)?,
                        peer.sync_address,
                        None,
                    )?
                    .commit();
                Ok(())
            },
        )
    }

    fn join(&self, digits: &Digits, stop: &Stop) -> Result<Joined, Trouble> {
        let code = Code::parse(&digits.0).map_err(|_| Trouble::WrongDigits { tries_left: 3 })?;
        let host = self.host().map_err(|_| Trouble::Other)?;
        let saved = RefCell::new(None);
        let mut target = None;
        let mut hub = false;
        let peer = Join::new(code)
            .find(
                &self.name,
                &host,
                || stop.is_stopped(),
                |settings, peer| {
                    ensure!(!stop.is_stopped(), "the wizard was closed");
                    let name = settings.tv_name.as_deref().and_then(discover::clean_name);
                    target = settings
                        .tv_host
                        .as_ref()
                        .map(|host| Target::new(host.clone(), name));
                    hub = settings.hub.is_some();
                    let settings = self.store.peer(
                        &peer.name,
                        &settings.clipboard_key,
                        sync_host(Role::Joins, peer)?,
                        peer.sync_address,
                        settings.hub.as_ref(),
                    )?;
                    saved.replace(Some(settings));
                    let saved = &saved;
                    Ok(move || {
                        if let Some(settings) = saved.take()
                            && settings.undo().is_err()
                        {
                            crate::log!("setup: could not restore the previous link settings");
                        }
                    })
                },
            )
            .map_err(trouble)?;
        if let Some(settings) = saved.into_inner() {
            settings.commit();
        }
        Ok(Joined { target, hub, peer })
    }
}

#[cfg(target_os = "linux")]
fn has_i2c_devices() -> bool {
    Path::new("/sys/class/i2c-dev").exists()
}

#[cfg(target_os = "linux")]
fn linux_monitors() -> Result<Vec<crate::monitor::linux::ListedMonitor>> {
    use crate::monitor::linux;
    linux::list_monitors(Path::new(linux::DRM_DIR))
}

fn sync_host(role: Role, peer: &Peer) -> Result<Option<&str>> {
    if peer.connector == role {
        Ok(Some(
            peer.sync_host
                .as_deref()
                .context("the peer has no sync address")?,
        ))
    } else {
        Ok(None)
    }
}

fn trouble(error: anyhow::Error) -> Trouble {
    match error.downcast_ref::<Failed>() {
        Some(Failed::Wrong { tries_left }) => Trouble::WrongDigits {
            tries_left: *tries_left,
        },
        Some(Failed::NoLongerValid) => Trouble::DigitsOver,
        Some(Failed::NotFound) => Trouble::NoPeer,
        Some(Failed::CouldNotStore) => Trouble::CouldNotSave,
        _ => Trouble::Other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spaces_in_the_display_name_become_one_dash() {
        assert_eq!(
            local_host("  Juniper  Studio  ", None).unwrap(),
            "Juniper-Studio.local"
        );
    }

    #[test]
    fn an_apostrophe_in_the_display_name_becomes_a_dash() {
        assert_eq!(
            local_host("Juniper's Studio", None).unwrap(),
            "Juniper-s-Studio.local"
        );
    }

    #[test]
    fn non_ascii_runs_are_separators_and_an_empty_label_is_an_error() {
        assert_eq!(
            local_host("東 Juniperé雪Desk 東", None).unwrap(),
            "Juniper-Desk.local"
        );
        assert!(local_host("雪 é", None).is_err());
    }

    #[test]
    fn a_given_name_keeps_its_spelling_with_or_without_the_local_suffix() {
        for host in [
            "Juniper--Desk",
            "Juniper--Desk.local",
            "Juniper--Desk.LOCAL.",
        ] {
            assert_eq!(
                local_host("A different display name", Some(host)).unwrap(),
                "Juniper--Desk.local"
            );
        }
        assert!(local_host("Juniper", Some("Invalid host")).is_err());
    }

    #[test]
    fn ordinary_names_keep_their_case_and_digits() {
        assert_eq!(local_host("PC-42", None).unwrap(), "PC-42.local");
        assert_eq!(local_host("PC-42.local", None).unwrap(), "PC-42.local");
        assert_eq!(
            local_host("PC-42.example.org", None).unwrap(),
            "PC-42.local"
        );
    }

    #[test]
    fn a_long_display_name_stops_at_a_valid_label_boundary() {
        let prefix = "a".repeat(62);
        assert_eq!(
            local_host(&format!("{prefix} next"), None).unwrap(),
            format!("{prefix}.local")
        );
        let label = "a".repeat(63);
        assert_eq!(
            local_host(&format!("{label}a"), None).unwrap(),
            format!("{label}.local")
        );
    }

    #[test]
    fn only_the_role_that_connected_saves_the_peer_address() {
        for connector in [Role::Shows, Role::Joins] {
            let peer = Peer {
                name: "Spruce".into(),
                connector,
                sync_host: Some("spruce.local".into()),
                sync_address: None,
            };
            for role in [Role::Shows, Role::Joins] {
                assert_eq!(
                    sync_host(role, &peer).unwrap(),
                    (role == connector).then_some("spruce.local")
                );
            }
        }
    }
}
