//! Runs the clipboard service on Linux: the X11 clipboard, the link to the
//! other computer, the icon in the top bar and the window's socket.
use crate::linux::Clipboard;
use crate::tray;
use anyhow::{Context, Result, anyhow};
use hubclip_core::live::Live;
use hubclip_core::service::{Service, Status};
use hubclip_core::socket;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;
use std::{env, fs, thread};

const RESTART: Duration = Duration::from_secs(5);

/// Runs for good, starting again after a failure.
pub fn run(live: &Arc<Live>, settings_dir: &Path, status: &Status) {
    let service = loop {
        match open(live.clone()) {
            Ok(service) => break Arc::new(service),
            Err(e) => retry(&e),
        }
    };
    thread::scope(|s| {
        s.spawn(|| service.share(settings_dir));
        s.spawn(|| service.update(status));
        s.spawn(|| tray::run(&service, status));
        s.spawn(|| {
            socket::keep_serving(&|request| {
                service.asked();
                service.answer(request, status)
            });
        });
        // The desktop may come and go; the history and the link stay.
        // A server never has one, so a lasting absence is logged once.
        let mut said = String::new();
        loop {
            let result = Clipboard::open(service.skips_private()).and_then(|(clipboard, s)| {
                said.clear();
                service.set_board(Some(Box::new(s)));
                clipboard.run(&|| service.reading())
            });
            service.set_board(None);
            let why = format!(
                "{:#}",
                result.err().unwrap_or_else(|| anyhow!("the desktop ended"))
            );
            if why != said {
                hubclip_core::log!("clipboard: {why}; looking for a desktop every 5 s");
                said = why;
            }
            thread::sleep(RESTART);
        }
    });
}

fn open(live: Arc<Live>) -> Result<Service> {
    let home = PathBuf::from(env::var_os("HOME").context("HOME is not set")?);
    let name = fs::read_to_string("/etc/hostname");
    Service::open(
        home.join(".local/share/hubclip/clipboard"),
        name.map_or("PC".into(), |name| name.trim().to_owned()),
        live,
        || {},
    )
}

fn retry(e: &anyhow::Error) {
    hubclip_core::log!("clipboard: {e:#}; trying again in 5 s");
    thread::sleep(RESTART);
}
