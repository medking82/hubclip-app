//! Shows what the setup wizard sees of the hub's button and what it learns,
//! and whether following would have noticed the same presses. It only lists
//! USB devices and sends them nothing. A file given as argument gets it all.
use hubclip_core::detector::{Detector, Side};
use hubclip_core::hub::{self, Model};
use hubclip_core::learn::{self, Learned};
use nusb::MaybeFuture;
use std::collections::HashMap;
use std::fs::File;
use std::io::Write;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::thread;
use std::time::{Duration, Instant};

struct Log {
    start: Instant,
    file: Option<Mutex<File>>,
}

impl Log {
    /// For the file alone, with the time since the start.
    fn note(&self, text: &str) {
        if let Some(file) = &self.file {
            let time = self.start.elapsed().as_millis();
            let _ = writeln!(file.lock().unwrap(), "{time:>8} {text}");
        }
    }

    fn say(&self, text: &str) {
        println!("{text}");
        self.note(text);
    }
}

fn main() -> anyhow::Result<()> {
    let file = std::env::args_os().nth(1).map(File::create).transpose()?;
    let log = Log {
        start: Instant::now(),
        file: file.map(Mutex::new),
    };
    let ended = AtomicBool::new(false);
    thread::scope(|scope| {
        scope.spawn(|| list(&log, &ended));
        scope.spawn(|| follow(&log, &ended));
        let result = lessons(&log);
        ended.store(true, SeqCst);
        result
    })
}

/// Repeats the lesson until the button was pressed 4 times.
fn lessons(log: &Log) -> anyhow::Result<()> {
    loop {
        log.say("等 Hub 切到这台电脑……");
        while hub::current_side(&Model::default())? != Side::Here {
            thread::sleep(Duration::from_millis(200));
        }
        // Let everything in the hub arrive.
        thread::sleep(Duration::from_secs(3));
        log.say("可以按了：按 4 次 Hub，每次隔 10 秒。");
        let mut counted = 0;
        let learned = learn::watch(
            || false,
            |p| {
                log.note(&format!("{p:?}"));
                if p.steps > counted {
                    counted = p.steps;
                    log.say(&format!("第 {counted} 次，共 4 次"));
                }
            },
        )?;
        log.note(&format!("{learned:?}"));
        match learned {
            Some(Learned::Known(_)) => log.say("通过：认出了这个 Hub。可以关掉窗口了。"),
            _ if counted < 4 => continue,
            _ => log.say("没通过。记录已经存好，可以关掉窗口了。"),
        }
        return Ok(());
    }
}

/// What the running program would do with the known model.
fn follow(log: &Log, ended: &AtomicBool) {
    let model = Model::default();
    let now = || log.start.elapsed();
    let mut detector = Detector::new(Side::Absent, now());
    while !ended.load(SeqCst) {
        if let Ok(side) = hub::current_side(&model) {
            let before = detector.side();
            let press = detector.observe(side, now());
            if side != before {
                let press = if press { ", a press" } else { "" };
                log.note(&format!("following: {side:?}{press}"));
            }
        }
        thread::sleep(Duration::from_millis(30));
    }
}

/// Notes the hub vendor's devices whenever they change. Serial numbers are
/// left out; equal numbers mean that the system takes them for the same device.
fn list(log: &Log, ended: &AtomicBool) {
    let vendor = Model::default().vendor;
    let (mut known, mut last) = (HashMap::new(), Vec::new());
    while !ended.load(SeqCst) {
        let asked = Instant::now();
        let Ok(devices) = nusb::list_devices().wait() else {
            continue;
        };
        let mut now: Vec<_> = devices
            .filter(|d| d.vendor_id() == vendor)
            .map(|d| {
                let next = known.len();
                let id = *known.entry(d.id()).or_insert(next);
                format!(
                    "  {:04x}/{:04x} ports {:?} #{id} address {}",
                    d.product_id(),
                    d.device_version(),
                    d.port_chain(),
                    d.device_address(),
                )
            })
            .collect();
        now.sort();
        if now != last {
            log.note(&format!("devices, listed in {:?}:", asked.elapsed()));
            now.iter().for_each(|d| log.note(d));
            last = now;
        }
        thread::sleep(Duration::from_millis(15));
    }
}
