//! Reaches the service, and starts it again after someone quit HubClip.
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
    let command = ["systemctl", "--user", "start", "hubclip.service"].map(OsStr::new);
    let flags = gio::SubprocessFlags::STDERR_SILENCE;
    gio::Subprocess::newv(&command, flags)?
        .wait_check_future()
        .await
}
