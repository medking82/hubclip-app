//! Watches the UGREEN hub's USB devices and reports button presses.
use crate::Event;
use crate::detector::{Detector, Side};
use crate::{live::Live, stop::Stop};
#[cfg(not(windows))]
use anyhow::Context;
use anyhow::{Result, bail, ensure};
use futures_lite::Stream;
use nusb::hotplug::HotplugEvent;
#[cfg(not(windows))]
use nusb::{DeviceId, DeviceInfo, MaybeFuture};
use serde::{Deserialize, Serialize};
#[cfg(not(windows))]
use std::collections::HashMap;
use std::pin::Pin;
use std::sync::{Arc, mpsc};
use std::task::{Context as TaskContext, Poll, Wake, Waker};
use std::thread;
use std::time::{Duration, Instant};

/// The USB identity of a hub model. The default is the UGREEN hub this was
/// written for; the config file can describe another one.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Model {
    pub vendor: u16,
    /// The upstream hub, present only on the computer being served. Its USB 2
    /// half comes up about 0.13 s before its USB 3 half, so either one counts.
    pub hub_products: Vec<u16>,
    /// Tells it from other hubs with the same chip, such as one on a mainboard.
    pub hub_version: u16,
    /// The data link device, if the hub leaves one on the other computer.
    pub link_product: Option<u16>,
    /// Omitted when the link device and hub use the same vendor.
    pub link_vendor: Option<u16>,
    /// Allows a replug to switch inputs when there is no link device.
    #[serde(default)]
    pub replug_counts: bool,
}

impl Default for Model {
    fn default() -> Self {
        Self {
            vendor: 0x05e3,
            hub_products: vec![0x0610, 0x0625],
            hub_version: 0x6604,
            link_product: Some(0x0627),
            link_vendor: None,
            replug_counts: false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Part {
    Hub,
    Link,
}

impl Model {
    pub(crate) fn validate(&self) -> Result<()> {
        ensure!(
            self.link_product.is_some() || self.replug_counts,
            "a hub without link_product needs replug_counts = true"
        );
        Ok(())
    }

    #[cfg(not(windows))]
    fn part(&self, d: &DeviceInfo) -> Option<Part> {
        self.classify(d.vendor_id(), d.product_id(), d.device_version())
    }

    fn classify(&self, vendor: u16, product: u16, version: u16) -> Option<Part> {
        if vendor == self.link_vendor.unwrap_or(self.vendor) && Some(product) == self.link_product {
            Some(Part::Link)
        } else if vendor == self.vendor
            && version == self.hub_version
            && self.hub_products.contains(&product)
        {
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

#[cfg(windows)]
impl Model {
    fn vendors(&self) -> [u16; 2] {
        [self.vendor, self.link_vendor.unwrap_or(self.vendor)]
    }

    fn side(&self, devices: Vec<crate::usb_windows::Device>) -> Side {
        side_of(
            devices
                .into_iter()
                .filter_map(|(vendor, product, version)| self.classify(vendor, product, version)),
        )
    }
}

/// How each system tells what is plugged in.
struct Devices {
    #[cfg(not(windows))]
    parts: HashMap<DeviceId, Part>,
    #[cfg(windows)]
    watch: crate::usb_windows::Watch,
    #[cfg(windows)]
    side: Side,
}

#[cfg(not(windows))]
impl Devices {
    fn new(model: &Model) -> Result<Self> {
        let parts = list(model)?;
        Ok(Self { parts })
    }

    fn changed(&self) -> bool {
        false
    }

    fn read(&mut self, model: &Model) -> Result<()> {
        self.parts = list(model)?;
        Ok(())
    }

    fn take(&mut self, model: &Model, event: HotplugEvent) {
        match event {
            HotplugEvent::Connected(d) => {
                if let Some(p) = model.part(&d) {
                    self.parts.insert(d.id(), p);
                }
            }
            HotplugEvent::Disconnected(id) => {
                self.parts.remove(&id);
            }
        }
    }

    fn side(&self) -> Side {
        side_of(self.parts.values().copied())
    }
}

#[cfg(windows)]
impl Devices {
    fn new(model: &Model) -> Result<Self> {
        let mut watch = crate::usb_windows::Watch::new()?;
        let side = model.side(watch.devices(&model.vendors())?);
        Ok(Self { watch, side })
    }

    /// Whether anything came or went since the last call.
    fn changed(&self) -> bool {
        self.watch.changed()
    }

    fn read(&mut self, model: &Model) -> Result<()> {
        self.side = model.side(self.watch.devices(&model.vendors())?);
        Ok(())
    }

    /// Windows is always read as a whole.
    fn take(&mut self, _: &Model, _: HotplugEvent) {}

    fn side(&self) -> Side {
        self.side
    }
}

#[cfg(windows)]
pub fn current_side(model: &Model) -> Result<Side> {
    model.validate()?;
    let devices = crate::usb_windows::present(&model.vendors())?;
    Ok(model.side(devices))
}

#[cfg(not(windows))]
fn list(model: &Model) -> Result<HashMap<DeviceId, Part>> {
    let devices = nusb::list_devices().wait().context("listing USB devices")?;
    Ok(devices
        .filter_map(|d| model.part(&d).map(|p| (d.id(), p)))
        .collect())
}

#[cfg(not(windows))]
pub fn current_side(model: &Model) -> Result<Side> {
    model.validate()?;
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

#[cfg(not(windows))]
fn watch_events() -> Result<impl Stream<Item = HotplugEvent> + Unpin> {
    nusb::watch_devices().context("watching USB devices")
}

/// `Devices` has its own watch there. The library's would hold up the reading,
/// as it asks each device that arrives for its details.
#[cfg(windows)]
fn watch_events() -> Result<impl Stream<Item = HotplugEvent> + Unpin> {
    Ok(futures_lite::stream::pending())
}

/// Wakes the USB worker as soon as the platform has another event.
struct UsbWake(thread::Thread);

impl Wake for UsbWake {
    fn wake(self: Arc<Self>) {
        self.0.unpark();
    }
}

enum Observation {
    Report(Event),
    Press(Instant, Duration, u64),
}

/// Keep the event clock independent of the time spent in either callback.
pub(crate) fn watch(
    model: &Model,
    live: &Live,
    stop: &Stop,
    report: &dyn Fn(Event),
    mut pressed: impl FnMut(Instant, Duration, u64),
) -> Result<()> {
    struct StopOnDrop<'a>(&'a Stop);
    impl Drop for StopOnDrop<'_> {
        fn drop(&mut self) {
            self.0.stop();
        }
    }

    thread::scope(|scope| {
        let _stop_on_unwind = StopOnDrop(stop);
        let (send, receive) = mpsc::channel();
        let capture = scope.spawn(move || capture(model, live, stop, send));
        for observation in receive {
            if stop.is_stopped() {
                break;
            }
            match observation {
                Observation::Report(event) => report(event),
                Observation::Press(at, recognised, generation) => {
                    pressed(at, recognised, generation)
                }
            }
        }
        capture.join().unwrap()
    })
}

fn capture(
    model: &Model,
    live: &Live,
    stop: &Stop,
    output: mpsc::Sender<Observation>,
) -> Result<()> {
    model.validate()?;
    // Watch before listing, so no change falls between the two.
    let mut events = watch_events()?;
    let _wake_on_stop = stop.wake_thread();
    let _wake_on_news = live.asking.watching();
    let emit = |observation| {
        let _ = output.send(observation);
    };
    let report = |event| emit(Observation::Report(event));
    let waker = Waker::from(Arc::new(UsbWake(thread::current())));
    let mut context = TaskContext::from_waker(&waker);

    let mut generation = live.pause_state().generation;
    let mut devices = Devices::new(model)?;
    let (now, total) = clocks();
    let mut slept = total.saturating_sub(now);
    let replug_counts = model.link_product.is_none() && model.replug_counts;
    let mut detector = Detector::with_replug_counts(devices.side(), now, replug_counts);
    report(Event::Side(detector.side()));

    let mut first_sign = now;
    let mut look_until = Duration::ZERO;
    let mut next_list = now + Duration::from_secs(2);
    while !stop.is_stopped() {
        let event = match Pin::new(&mut events).poll_next(&mut context) {
            Poll::Ready(Some(event)) => Some(event),
            Poll::Ready(None) => bail!("the USB watch ended"),
            Poll::Pending => None,
        };
        let (now, total) = clocks();
        let at = Instant::now();
        let pause = live.pause_state();
        let asleep = total.saturating_sub(now);
        if asleep > slept + Duration::from_secs(1) {
            report(Event::Note("woke from sleep".into()));
            detector.woke(now);
        }
        slept = slept.max(asleep);
        let changed = devices.changed() || event.is_some();
        if changed {
            look_until = now + Duration::from_secs(3);
        }
        let event_was_pending = event.is_none();
        match event {
            _ if generation != pause.generation => {
                // Queued events can predate the pause ending. Drain them and
                // take the actual side as the new baseline.
                while let Poll::Ready(event) = Pin::new(&mut events).poll_next(&mut context) {
                    if event.is_none() {
                        bail!("the USB watch ended");
                    }
                    if stop.is_stopped() {
                        return Ok(());
                    }
                }
                devices.read(model)?;
            }
            _ if cfg!(windows) && (changed || now >= next_list) => {
                devices.read(model)?;
                next_list = now + Duration::from_millis(if now < look_until { 30 } else { 2000 });
            }
            Some(event) => devices.take(model, event),
            None => {}
        }
        let before = detector.side();
        if before == Side::Away || replug_counts {
            first_sign = now;
        }
        let next = devices.side();
        let mut press = observe(&mut detector, &mut generation, next, now, pause);
        if next != before {
            report(Event::Side(next));
        }
        if !press && !pause.held {
            let left = live.asking.other_left();
            if let Some(left) = left.map(|at| now.saturating_sub(at.elapsed()))
                && detector.left_other(left, now)
            {
                first_sign = left;
                report(Event::Note("the hub left the other computer".into()));
                press = true;
            }
        }
        if press {
            emit(Observation::Press(
                at,
                now.saturating_sub(first_sign),
                generation,
            ));
        }
        if event_was_pending {
            let wait = Duration::from_millis(if cfg!(windows) && now < look_until {
                30
            } else {
                1000
            });
            thread::park_timeout(wait);
        }
    }
    Ok(())
}

fn observe(
    detector: &mut Detector,
    generation: &mut u64,
    next: Side,
    now: Duration,
    pause: crate::live::PauseState,
) -> bool {
    if pause.held || *generation != pause.generation {
        *generation = pause.generation;
        detector.baseline(next, now);
        false
    } else {
        detector.observe(next, now)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_side_keeps_changing_during_pause_and_a_partial_press_is_forgotten() {
        let live = Live::default();
        let mut detector = Detector::new(Side::Away, Duration::ZERO);
        let mut generation = live.pause_state().generation;
        let mut step = |side, millis| {
            let press = observe(
                &mut detector,
                &mut generation,
                side,
                Duration::from_millis(millis),
                live.pause_state(),
            );
            (detector.side(), press)
        };

        assert_eq!(step(Side::Absent, 2000), (Side::Absent, false));
        let pause = live.pause();
        let nested = live.pause();
        drop(pause);
        assert_eq!(step(Side::Here, 2500), (Side::Here, false));
        assert_eq!(step(Side::Away, 4000), (Side::Away, false));
        assert_eq!(step(Side::Absent, 6000), (Side::Absent, false));
        drop(nested);
        assert_eq!(step(Side::Here, 6500), (Side::Here, false));
        assert_eq!(step(Side::Away, 7000), (Side::Away, false));
        assert_eq!(step(Side::Absent, 8500), (Side::Absent, false));
        assert_eq!(step(Side::Here, 9000), (Side::Here, true));
    }

    #[test]
    fn recognises_a_link_device_with_its_own_vendor() {
        let m = Model {
            link_vendor: Some(0x1234),
            ..Model::default()
        };
        assert_eq!(m.classify(0x1234, 0x0627, 0), Some(Part::Link));
        assert_eq!(m.classify(m.vendor, 0x0627, 0), None);
        assert_eq!(m.classify(m.vendor, 0x0610, 0x6604), Some(Part::Hub));
    }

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
