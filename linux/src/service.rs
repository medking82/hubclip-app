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

const ALLOW_MONITORS: &str = include_str!("allow-monitors.sh");

/// True when allowed, false when the password dialog was dismissed.
pub async fn allow_monitors() -> Result<bool> {
    let command = ["pkexec", "/bin/sh", "-c", ALLOW_MONITORS].map(OsStr::new);
    let process = gio::Subprocess::newv(&command, gio::SubprocessFlags::NONE)?;
    process.wait_future().await?;
    if process.is_successful() {
        Ok(true)
    } else if process.has_exited() && process.exit_status() == 126 {
        Ok(false)
    } else {
        anyhow::bail!("Could not allow monitor access")
    }
}

#[cfg(test)]
mod tests {
    use super::ALLOW_MONITORS;
    use std::process::Command;

    #[test]
    fn monitor_permission_uses_a_fixed_display_controller_rule() {
        let rule = ALLOW_MONITORS
            .lines()
            .find(|line| line.starts_with("SUBSYSTEM"))
            .unwrap();
        assert_eq!(
            rule,
            r#"SUBSYSTEM=="i2c-dev", KERNEL=="i2c-[0-9]*", ATTRS{class}=="0x03*", TAG+="uaccess""#
        );
        let fixed = ALLOW_MONITORS.replace(r#"$(mktemp "$rule.XXXXXX")"#, "");
        let names: Vec<_> = fixed
            .split('$')
            .skip(1)
            .map(|value| {
                let end = value
                    .find(|c: char| !c.is_ascii_alphanumeric() && c != '_')
                    .unwrap_or(value.len());
                &value[..end]
            })
            .collect();
        assert_eq!(names, ["temp", "temp", "temp", "temp", "rule"]);
    }

    #[test]
    fn monitor_permission_scripts_have_valid_shell_syntax() {
        for script in [
            ALLOW_MONITORS,
            include_str!("../../packaging/linux/uninstall.sh"),
        ] {
            assert!(
                Command::new("/bin/sh")
                    .args(["-n", "-c", script])
                    .status()
                    .unwrap()
                    .success()
            );
        }
    }
}
