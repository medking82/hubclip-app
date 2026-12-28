//! Watches the UGREEN hub's USB devices and reports button presses.
use crate::Event;
use crate::detector::{Detector, Side};
use anyhow::{Context, Result, bail};
use futures_lite::StreamExt;
use nusb::{DeviceId, DeviceInfo, MaybeFuture, hotplug::HotplugEvent};
use serde::Deserialize;
use std::collections::HashMap;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::Duration;

/// The USB identity of a hub model. The default is the UGREEN hub this was
/// written for; the config file can describe another one.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Model {
    pub vendor: u16,
    /// The upstream hub, present only on the computer being served. Its USB 2
    /// half comes up about 0.13 s before its USB 3 half, so either one counts.
    pub hub_products: Vec<u16>,
    /// Tells it from other hubs with the same chip, such as one on a mainboard.
    pub hub_version: u16,
    /// The data link device, present on both computers.
    pub link_product: u16,
}

impl Default for Model {
    fn default() -> Self {
        Self {
            vendor: 0x05e3,
            hub_products: vec![0x0610, 0x0625],
            hub_version: 0x6604,
            link_product: 0x0627,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Part {
    Hub,
    Link,
}

impl Model {
    fn part(&self, d: &DeviceInfo) -> Option<Part> {
        self.classify(d.vendor_id(), d.product_id(), d.device_version())
    }

    fn classify(&self, vendor: u16, product: u16, version: u16) -> Option<Part> {
        if vendor != self.vendor {
            None
        } else if product == self.link_product {
            Some(Part::Link)
        } else if version == self.hub_version && self.hub_products.contains(&product) {
            Some(Part::Hub)
        } else {
            None
        }
    }
}

fn side_of(parts: impl Iterator<Item = Part>) -> Side {
    parts.fold(Side::Absent, |side, p| match p {
        Part::Hub => Side::Here,
        Part::Link if side == Side::Absent => Side::Away,
        Part::Link => side,
    })
}

fn list(model: &Model) -> Result<HashMap<DeviceId, Part>> {
    let devices = nusb::list_devices().wait().context("listing USB devices")?;
    Ok(devices
        .filter_map(|d| model.part(&d).map(|p| (d.id(), p)))
        .collect())
}

pub fn current_side(model: &Model) -> Result<Side> {
    Ok(side_of(list(model)?.into_values()))
}

#[cfg(unix)]
fn clock(id: libc::clockid_t) -> Duration {
    let mut t = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // SAFETY: `t` is a valid timespec for the call to fill in.
    unsafe { libc::clock_gettime(id, &mut t) };
    Duration::new(t.tv_sec as u64, t.tv_nsec as u32)
}

/// Time awake, and time including sleep. Their difference grows only in sleep.
#[cfg(unix)]
fn clocks() -> (Duration, Duration) {
    #[cfg(target_os = "linux")]
    let ids = (libc::CLOCK_MONOTONIC, libc::CLOCK_BOOTTIME);
    #[cfg(target_os = "macos")]
    let ids = (libc::CLOCK_UPTIME_RAW, libc::CLOCK_MONOTONIC_RAW);
    (clock(ids.0), clock(ids.1))
}

#[cfg(windows)]
fn clocks() -> (Duration, Duration) {
    use windows_sys::Win32::System::WindowsProgramming::{
        QueryInterruptTimePrecise, QueryUnbiasedInterruptTimePrecise,
    };
    let (mut awake, mut all) = (0, 0);
    // SAFETY: both only fill in the number they are given.
    unsafe {
        QueryUnbiasedInterruptTimePrecise(&mut awake);
        QueryInterruptTimePrecise(&mut all);
    }
    // They count in steps of 100 ns.
    let time = |n: u64| Duration::from_micros(n / 10);
    (time(awake), time(all))
}

/// Runs until the USB watch fails, calling `pressed` for each button press
/// with the time since the first sign of it.
pub fn watch(
    model: &Model,
    report: &dyn Fn(Event),
    mut pressed: impl FnMut(Duration),
) -> Result<()> {
    // Watch before listing, so no change falls between the two.
    let mut events = nusb::watch_devices().context("watching USB devices")?;
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        while let Some(e) = futures_lite::future::block_on(events.next()) {
            if tx.send((clocks(), e)).is_err() {
                break;
            }
        }
    });

    let mut parts = list(model)?;
    let (now, total) = clocks();
    let mut slept = total.saturating_sub(now);
    let mut detector = Detector::new(side_of(parts.values().copied()), now);
    report(Event::Side(detector.side()));

    let mut first_sign = now;
    let mut look_until = Duration::ZERO;
    loop {
        // Windows announces no hubs, so after any change look for one often.
        let looking = cfg!(windows) && clocks().0 < look_until;
        let wait = Duration::from_millis(if looking { 30 } else { 2000 });
        let ((now, total), event) = match rx.recv_timeout(wait) {
            Ok((at, e)) => (at, Some(e)),
            Err(RecvTimeoutError::Timeout) => (clocks(), None),
            Err(RecvTimeoutError::Disconnected) => bail!("the USB watch ended"),
        };
        let asleep = total.saturating_sub(now);
        if asleep > slept + Duration::from_secs(1) {
            report(Event::Note("woke from sleep".into()));
            detector.woke(now);
        }
        slept = slept.max(asleep);
        if event.is_some() {
            look_until = now + Duration::from_secs(3);
        }
        match event {
            _ if cfg!(windows) => parts = list(model)?,
            Some(HotplugEvent::Connected(d)) => {
                if let Some(p) = model.part(&d) {
                    parts.insert(d.id(), p);
                }
            }
            Some(HotplugEvent::Disconnected(id)) => {
                parts.remove(&id);
            }
            None => continue,
        }
        let before = detector.side();
        if before == Side::Away {
            first_sign = now;
        }
        let press = detector.observe(side_of(parts.values().copied()), now);
        if detector.side() != before {
            report(Event::Side(detector.side()));
        }
        if press {
            pressed(clocks().0.saturating_sub(first_sign));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tells_the_hub_from_others_with_the_same_chip() {
        let m = Model::default();
        let parts =
            |ids: &[(u16, u16)]| side_of(ids.iter().filter_map(|&(p, v)| m.classify(0x05e3, p, v)));
        let mainboard = (0x0610, 0x9391);
        assert_eq!(parts(&[mainboard]), Side::Absent);
        assert_eq!(parts(&[mainboard, (0x0627, 0x7802)]), Side::Away);
        assert_eq!(
            parts(&[mainboard, (0x0627, 0x7802), (0x0610, 0x6604)]),
            Side::Here
        );
        assert_eq!(m.classify(0x1532, 0x0610, 0x6604), None);
    }
}
