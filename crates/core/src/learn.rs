//! Learns the button from USB enumeration alone. The caller must hold the
//! TV-switching pause for the entire lesson, including while watching USB.

use crate::hub::Model;
use crate::usb_events;
use anyhow::{Context, Result, bail};
use futures_lite::Stream;
use nusb::{DeviceId, DeviceInfo, MaybeFuture, hotplug::HotplugEvent};
use std::collections::HashMap;
use std::pin::Pin;
use std::time::{Duration, Instant};

const HUB: u8 = 0x09;
const QUIET: Duration = Duration::from_secs(1);
/// Windows has shown the trace 2 to 5 s after the hub was gone. Only a switch
/// away that has left none so far waits this long.
const TRACE_WAIT: Duration = Duration::from_secs(8);
const TIMEOUT: Duration = Duration::from_secs(30);

/// Everything the lesson needs from enumeration. The instance ID is generic
/// so a recording or test can use its own IDs without constructing nusb IDs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Device<I = DeviceId> {
    pub instance: I,
    pub vendor: u16,
    pub product: u16,
    pub version: u16,
    pub class: u8,
    pub bus: String,
    pub ports: Vec<u8>,
    /// Enumeration may describe a class-zero device at the interface level.
    pub interface_classes: Vec<u8>,
}

impl<I> Device<I> {
    fn same_port(&self, other: &Self) -> bool {
        self.bus == other.bus && self.ports == other.ports
    }

    fn same_device(&self, other: &Self) -> bool {
        self.same_port(other)
            && (self.vendor, self.product, self.version, self.class)
                == (other.vendor, other.product, other.version, other.class)
    }

    fn under(&self, parent: &Self) -> bool {
        self.bus == parent.bus
            && self.ports.len() > parent.ports.len()
            && self.ports.starts_with(&parent.ports)
    }

    /// The CM691 leaves a storage and HID device behind, so only the hub's own
    /// vendor is trusted with any class. Of other vendors, an ordinary
    /// keyboard, sound card or stick that resets must not pass for a trace.
    fn could_be_link(&self, hub_vendors: impl IntoIterator<Item = u16>) -> bool {
        const VENDOR_SPECIFIC: u8 = 0xff;
        if self.class == HUB {
            return false;
        }
        hub_vendors.into_iter().any(|vendor| vendor == self.vendor)
            || ((self.class == VENDOR_SPECIFIC
                || (self.class == 0 && !self.interface_classes.is_empty()))
                && self
                    .interface_classes
                    .iter()
                    .all(|&class| class == VENDOR_SPECIFIC))
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Learned {
    Known(Model),
    /// The caller must get consent before enabling replug detection.
    NoTrace(Model),
    Nothing,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Progress {
    pub steps: u8,
    pub settling: bool,
}

/// Compares settled USB lists over two away/back cycles without touching USB.
pub struct Learner<I = DeviceId> {
    devices: Vec<Device<I>>,
    hubs: Vec<Device<I>>,
    // Candidate indices in the order they reached the expected side.
    changed: Vec<usize>,
    // Each counted step gets one snapshot for comparing link instance IDs.
    steps: Vec<Vec<Device<I>>>,
    initial: Vec<Device<I>>,
    quiet_since: Option<Duration>,
    // Since when a trace has been there that missed its step.
    late_since: Option<Duration>,
    deadline: Duration,
    result: Option<Learned>,
    cancelled: bool,
}

impl<I: Clone + Eq> Learner<I> {
    pub fn new(now: Duration, devices: &[Device<I>]) -> Self {
        Self {
            devices: devices.to_vec(),
            hubs: devices.iter().filter(|d| d.class == HUB).cloned().collect(),
            changed: Vec::new(),
            steps: Vec::new(),
            initial: devices.to_vec(),
            quiet_since: None,
            late_since: None,
            deadline: now + TIMEOUT,
            result: None,
            cancelled: false,
        }
    }

    pub fn progress(&self) -> Progress {
        Progress {
            steps: self.steps.len() as u8,
            settling: self.quiet_since.is_some(),
        }
    }

    /// Whether something was left behind by the last switch away.
    fn traced(&self) -> bool {
        match self.steps.as_slice() {
            [away] | [away, _] => self.trace(away, &self.initial),
            [_, before, away, ..] => self.trace(away, before),
            [] => false,
        }
    }

    pub fn result(&self) -> Option<&Learned> {
        self.result.as_ref()
    }

    pub fn cancel(&mut self) {
        self.cancelled = true;
        self.quiet_since = None;
    }

    /// Supplies a full list after a USB change. Times must be monotonic.
    pub fn observe(&mut self, now: Duration, devices: &[Device<I>]) {
        self.tick(now);
        if self.cancelled || self.result.is_some() {
            return;
        }

        let away = self.steps.len().is_multiple_of(2);
        if self.steps.is_empty() {
            // If we started on the away side, the first arrivals establish
            // the here baseline. Arrival alone cannot count as a press.
            for hub in devices.iter().filter(|d| d.class == HUB) {
                if !self.hubs.iter().any(|d| d.same_device(hub)) {
                    self.hubs.push(hub.clone());
                    self.initial = devices.to_vec();
                }
            }
        }

        let reached =
            |index: usize| devices.iter().any(|d| d.same_device(&self.hubs[index])) != away;
        let old_count = self.changed.len();
        self.changed.retain(|&index| reached(index));
        let mut hub_changed = self.changed.len() != old_count;
        for index in (0..self.hubs.len()).filter(|&index| reached(index)) {
            if !self.changed.contains(&index) {
                self.changed.push(index);
                hub_changed = true;
            }
        }

        if self.changed.is_empty() {
            self.quiet_since = None;
            if self.steps.is_empty() && hub_changed {
                self.initial = devices.to_vec();
            }
        } else if hub_changed || self.links_changed(devices) {
            self.quiet_since = Some(now);
        }
        self.devices = devices.to_vec();
        self.late_since = self.late_trace().then(|| self.late_since.unwrap_or(now));
    }

    /// Advances settling and the idle timeout even when there are no events.
    pub fn tick(&mut self, now: Duration) {
        if self.cancelled || self.result.is_some() {
            return;
        }
        // A cable that is put back can show the device just before the hub.
        if self.late_since.is_some_and(|since| now >= since + QUIET) {
            self.late_since = None;
            if let Some(away) = self.steps.last_mut() {
                away.clone_from(&self.devices);
            }
        }
        if let Some(start) = self.quiet_since
            && let settled = start + self.settle_time()
            && settled <= now.min(self.deadline)
        {
            // Keep only hubs that take part every time. The first back step
            // also records which version group arrived ahead of the others.
            if self.steps.len() != 1 {
                self.changed.sort_unstable();
            }
            self.hubs = self
                .changed
                .drain(..)
                .map(|i| self.hubs[i].clone())
                .collect();
            self.steps.push(self.devices.clone());
            self.quiet_since = None;
            self.deadline = settled + TIMEOUT;
            if self.steps.len() == 4 {
                self.result = Some(self.learned());
            }
        }
        if self.result.is_none() && now >= self.deadline {
            self.quiet_since = None;
            self.result = Some(Learned::Nothing);
        }
    }

    fn settle_time(&self) -> Duration {
        let before = match self.steps.as_slice() {
            [] => &self.initial,
            [.., before] if self.steps.len().is_multiple_of(2) => before,
            _ => return QUIET,
        };
        if self.trace(&self.devices, before) {
            QUIET
        } else {
            TRACE_WAIT
        }
    }

    fn trace(&self, devices: &[Device<I>], before: &[Device<I>]) -> bool {
        devices.iter().any(|d| {
            d.could_be_link(self.hubs.iter().map(|hub| hub.vendor)) && self.fresh(d, before)
        })
    }

    /// Whether a trace shows up after its step has been counted, while
    /// nothing of the hub is back.
    fn late_trace(&self) -> bool {
        let (before, away) = match self.steps.as_slice() {
            [away] => (&self.initial, away),
            [_, before, away] => (before, away),
            _ => return false,
        };
        self.changed.is_empty() && !self.trace(away, before) && self.trace(&self.devices, before)
    }

    /// Whether a device outside the hub was not there `before`. One with a
    /// serial number keeps its instance on Windows when it moves from inside
    /// the hub to the hub's own port, which can go unseen between two lists.
    fn fresh(&self, d: &Device<I>, before: &[Device<I>]) -> bool {
        !self.hubs.iter().any(|hub| d.under(hub))
            && !before
                .iter()
                .any(|old| old.instance == d.instance && old.same_port(d))
    }

    fn links_changed(&self, devices: &[Device<I>]) -> bool {
        let links = |d: &&Device<I>| {
            d.could_be_link(self.hubs.iter().map(|hub| hub.vendor))
                && !self.hubs.iter().any(|hub| d.under(hub))
        };
        self.devices
            .iter()
            .filter(links)
            .any(|d| !devices.contains(d))
            || devices
                .iter()
                .filter(links)
                .any(|d| !self.devices.contains(d))
    }

    fn learned(&self) -> Learned {
        let top = self
            .hubs
            .iter()
            .filter(|d| !self.hubs.iter().any(|parent| d.under(parent)));
        let Some(first) = top.clone().next() else {
            return Learned::Nothing;
        };
        let mut model = Model {
            vendor: first.vendor,
            hub_products: top
                .filter(|d| (d.vendor, d.version) == (first.vendor, first.version))
                .map(|d| d.product)
                .collect(),
            hub_version: first.version,
            link_product: None,
            link_vendor: None,
            replug_counts: false,
        };
        model.hub_products.sort_unstable();
        model.hub_products.dedup();

        let away1 = &self.steps[0];
        let away2 = &self.steps[2];
        if away1.iter().chain(away2).any(|d| {
            d.vendor == model.vendor
                && d.version == model.hub_version
                && model.hub_products.contains(&d.product)
        }) {
            // A model that also matches a device on the away side cannot
            // tell which computer the hub is serving.
            return Learned::Nothing;
        }

        let fresh = |d: &Device<I>, before: &[Device<I>]| {
            d.could_be_link([model.vendor]) && self.fresh(d, before)
        };
        let first_links = away1
            .iter()
            .filter(|d| fresh(d, &self.initial))
            .collect::<Vec<_>>();
        let second_links = away2
            .iter()
            .filter(|d| fresh(d, &self.steps[1]))
            .collect::<Vec<_>>();
        let mut links = second_links
            .iter()
            .copied()
            .filter(|d| first_links.iter().any(|old| old.same_device(d)))
            .collect::<Vec<_>>();
        if links.iter().any(|d| d.vendor == model.vendor) {
            links.retain(|d| d.vendor == model.vendor);
        }
        match links.as_slice() {
            [link] => {
                if [away1, away2].into_iter().any(|away| {
                    away.iter().any(|other| {
                        (other.vendor, other.product) == (link.vendor, link.product)
                            && !other.same_port(link)
                    })
                }) {
                    return Learned::Nothing;
                }
                model.link_product = Some(link.product);
                model.link_vendor = (link.vendor != model.vendor).then_some(link.vendor);
                Learned::Known(model)
            }
            [] => {
                // A one-off arrival is noise. A same-vendor device that
                // re-enumerates from the here side, or fresh arrivals of the
                // same device in both cycles, must agree before we learn it.
                let disagreed = first_links.iter().any(|d| {
                    (d.vendor == model.vendor && self.initial.iter().any(|old| d.same_device(old)))
                        || second_links.iter().any(|other| d.same_device(other))
                }) || second_links.iter().any(|d| {
                    d.vendor == model.vendor && self.steps[1].iter().any(|old| d.same_device(old))
                });
                if disagreed {
                    Learned::Nothing
                } else {
                    Learned::NoTrace(model)
                }
            }
            _ => Learned::Nothing,
        }
    }
}

/// Runs a lesson on the calling thread. Hold the TV-switching pause until
/// this returns. Returning true from `cancelled` ends the lesson with `None`.
pub fn watch(
    cancelled: impl Fn() -> bool,
    mut report: impl FnMut(Progress),
) -> Result<Option<Learned>> {
    if cancelled() {
        return Ok(None);
    }
    // Subscribe before listing so a change cannot slip between the two.
    let mut events = nusb::watch_devices().context("could not watch USB devices")?;
    let started = Instant::now();
    let list = || {
        nusb::list_devices()
            .wait()
            .context("could not list USB devices")
    };
    let mut devices: HashMap<_, _> = list()?.map(|d| (d.id(), (d, 0))).collect();
    let snapshot = |devices: &HashMap<DeviceId, (DeviceInfo, u64)>| {
        let mut snapshot = devices
            .values()
            .map(|(d, generation)| Device {
                instance: (d.id(), d.device_address(), *generation),
                vendor: d.vendor_id(),
                product: d.product_id(),
                version: d.device_version(),
                class: d.class(),
                bus: d.bus_id().into(),
                ports: d.port_chain().into(),
                interface_classes: d.interfaces().map(|interface| interface.class()).collect(),
            })
            .collect::<Vec<_>>();
        // A single listing cannot order simultaneous arrivals. Use port
        // order to break that tie consistently.
        snapshot.sort_unstable_by(|a, b| (&a.bus, &a.ports).cmp(&(&b.bus, &b.ports)));
        snapshot
    };
    let mut learner = Learner::new(started.elapsed(), &snapshot(&devices));
    let mut progress = learner.progress();
    report(progress);
    let mut generation = 0;
    let mut next_list = Instant::now();
    while !cancelled() {
        let mut changed = false;
        let event = usb_events::next(
            |context| Pin::new(&mut events).poll_next(context),
            Duration::from_millis(30),
            &cancelled,
        );
        match event {
            Some(Some(HotplugEvent::Connected(d))) => {
                let seen = devices.get(&d.id()).map_or(generation, |(_, seen)| *seen);
                devices.insert(d.id(), (d, seen));
                changed = true;
            }
            Some(Some(HotplugEvent::Disconnected(id))) => {
                devices.remove(&id);
                generation += 1;
                changed = true;
            }
            Some(None) => bail!("the USB watch ended"),
            None => {}
        }
        if cfg!(windows) && !changed && Instant::now() >= next_list {
            // Windows may not send hotplug events for hubs. Keep the IDs of
            // devices that are still listed, even if other devices changed.
            generation += 1;
            devices = list()?
                .map(|d| {
                    let id = d.id();
                    let seen = devices.get(&id).map_or(generation, |(_, seen)| *seen);
                    (id, (d, seen))
                })
                .collect();
            next_list = Instant::now() + Duration::from_millis(100);
            changed = true;
        }
        if cancelled() {
            break;
        }
        if changed {
            learner.observe(started.elapsed(), &snapshot(&devices));
        } else {
            // Only here has everything been read, so only here can it be quiet.
            learner.tick(started.elapsed());
        }
        let next = learner.progress();
        if next != progress {
            if next.steps != progress.steps {
                crate::log!(
                    "setup: button step {} after {} ms, {} trace",
                    next.steps,
                    started.elapsed().as_millis(),
                    if learner.traced() { "a" } else { "no" },
                );
            }
            report(next);
            progress = next;
        }
        if let Some(result) = learner.result() {
            return Ok(Some(result.clone()));
        }
    }
    Ok(None)
}

#[cfg(test)]
mod tests;
