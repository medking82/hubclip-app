//! Reaches the service, starts it again after someone quit HubClip, and says
//! whether it starts at login.
use crate::ask;
use anyhow::Result;
use gtk::{gio, glib};
use hubclip_core::local::{Request, State};
use std::ffi::OsStr;
use std::time::Duration;

pub async fn state() -> Result<State> {
    let mut state = ask(Request::State).await;
    if state.is_err() && start().await.is_ok() {
        for _ in 0..30 {
            glib::timeout_future(Duration::from_millis(100)).await;
            state = ask(Request::State).await;
            if state.is_ok() {
                break;
            }
        }
    }
    state
}

/// Does nothing if it runs. Fails in a copy that was never installed.
async fn start() -> Result<(), glib::Error> {
    systemctl("start", gio::SubprocessFlags::STDERR_SILENCE)?
        .wait_check_future()
        .await
}

/// systemd keeps this itself, so there is no setting that could disagree.
/// None in a copy that was never installed.
pub async fn opens_at_login() -> Option<bool> {
    let flags = gio::SubprocessFlags::STDOUT_PIPE | gio::SubprocessFlags::STDERR_SILENCE;
    let asked = systemctl("is-enabled", flags).ok()?;
    let (answer, _) = asked.communicate_utf8_future(None).await.ok()?;
    match answer?.trim() {
        "enabled" => Some(true),
        "disabled" => Some(false),
        _ => None,
    }
}

/// Counts from the next login; a service that runs now goes on.
pub async fn open_at_login(on: bool) -> Result<(), glib::Error> {
    let verb = if on { "enable" } else { "disable" };
    systemctl(verb, gio::SubprocessFlags::STDERR_SILENCE)?
        .wait_check_future()
        .await
}

fn systemctl(verb: &str, flags: gio::SubprocessFlags) -> Result<gio::Subprocess, glib::Error> {
    let command = ["systemctl", "--user", verb, "hubclip.service"].map(OsStr::new);
    gio::Subprocess::newv(&command, flags)
}
