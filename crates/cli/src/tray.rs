//! HubClip's icon in Linux's top bar. It belongs to the service, so it stays
//! when the window is closed.
use hubclip_core::detector::Side;
use hubclip_core::local::Language;
use hubclip_core::service::{Service, Status};
use ksni::blocking::TrayMethods;
use ksni::menu::StandardItem;
use ksni::{Category, MenuItem};
use std::process::{Child, Command};
use std::time::{Duration, Instant};
use std::{env, thread};

const LOOK: Duration = Duration::from_secs(1);
/// How long the window may take to close before the service ends without it.
const GOODBYE: Duration = Duration::from_secs(2);

/// Shows the icon for as long as the service runs. A desktop without a place
/// for it only leaves it out; one that starts later still gets it.
pub fn run(service: &Service, status: &Status) {
    let now = || {
        // Without a TV the hub's lights say nothing of use.
        let follows = service.follows();
        Tray {
            side: status.side().filter(|_| follows),
            follows,
            chinese: chinese(service.language()),
        }
    };
    let mut shown = now();
    let handle = match shown.clone().assume_sni_available(true).spawn() {
        Ok(handle) => handle,
        Err(e) => return hubclip_core::log!("tray: {e}"),
    };
    while !handle.is_stopped() {
        thread::sleep(LOOK);
        let next = now();
        if next != shown {
            shown = next.clone();
            handle.update(|tray| *tray = next);
        }
    }
}

#[derive(Clone, PartialEq)]
struct Tray {
    side: Option<Side>,
    follows: bool,
    chinese: bool,
}

impl Tray {
    fn t(&self, english: &str, chinese: &str) -> String {
        if self.chinese { chinese } else { english }.into()
    }
}

impl ksni::Tray for Tray {
    fn id(&self) -> String {
        "com.medking82.HubClip".into()
    }

    fn title(&self) -> String {
        "HubClip".into()
    }

    fn category(&self) -> Category {
        Category::ApplicationStatus
    }

    /// Drawings from `icons`, which the desktop colours to suit its bar.
    fn icon_name(&self) -> String {
        let which = match self.side {
            _ if !self.follows => "",
            Some(Side::Here) => "-tray-here",
            Some(Side::Away) => "-tray-away",
            Some(Side::Absent) | None => "-tray-hub",
        };
        format!("com.medking82.HubClip{which}-symbolic")
    }

    /// Ubuntu calls this for a double click; a single one opens the menu.
    fn activate(&mut self, _: i32, _: i32, token: Option<String>) {
        window(None, token);
    }

    fn menu(&self) -> Vec<MenuItem<Self>> {
        let item = |label, activate| {
            MenuItem::from(StandardItem {
                label,
                activate,
                ..Default::default()
            })
        };
        vec![
            item(
                self.t("Open HubClip", "打开 HubClip"),
                Box::new(|_, token| window(Some("--open"), token)),
            ),
            item(
                self.t("Settings…", "设置…"),
                Box::new(|_, token| window(Some("--settings"), token)),
            ),
            MenuItem::Separator,
            item(
                self.t("Quit HubClip", "退出 HubClip"),
                Box::new(|_, _| quit()),
            ),
        ]
    }
}

/// Starts the window, or reaches the one that is open.
fn window(what: Option<&str>, token: Option<String>) {
    if let Some(mut child) = start(what, token) {
        thread::spawn(move || child.wait());
    }
}

fn start(what: Option<&str>, token: Option<String>) -> Option<Child> {
    // Installed side by side, also after an update replaced this program.
    let program = env::current_exe().ok()?.with_file_name("hubclip-window");
    let mut command = Command::new(program);
    command.args(what);
    // Lets the window come to the front.
    if let Some(token) = token {
        command.env("XDG_ACTIVATION_TOKEN", token);
    }
    let child = command.spawn();
    child
        .map_err(|e| hubclip_core::log!("tray: the window: {e}"))
        .ok()
}

/// Ends the window and the service. systemd leaves a service alone that ended
/// well; opening the window or the next login starts it again.
fn quit() {
    thread::spawn(|| {
        if let Some(mut child) = start(Some("--quit"), None) {
            let end = Instant::now() + GOODBYE;
            while matches!(child.try_wait(), Ok(None)) && Instant::now() < end {
                thread::sleep(Duration::from_millis(20));
            }
        }
        std::process::exit(0);
    });
}

fn chinese(language: Language) -> bool {
    match language {
        Language::Chinese => true,
        Language::English => false,
        // In the order the window's toolkit looks at them.
        Language::System => ["LANGUAGE", "LC_ALL", "LC_MESSAGES", "LANG"]
            .iter()
            .filter_map(|name| env::var(name).ok())
            .find(|value| !value.is_empty())
            .is_some_and(|value| value.starts_with("zh")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ksni::Tray as _;

    #[test]
    fn the_icon_shows_the_hub_only_where_a_tv_follows_it() {
        let tray = |follows, side| Tray {
            side,
            follows,
            chinese: false,
        };
        let name = |follows, side| tray(follows, side).icon_name();
        assert_eq!(name(false, None), "com.medking82.HubClip-symbolic");
        assert_eq!(name(true, None), "com.medking82.HubClip-tray-hub-symbolic");
        assert_eq!(
            name(true, Some(Side::Here)),
            "com.medking82.HubClip-tray-here-symbolic"
        );
        assert_eq!(
            name(true, Some(Side::Away)),
            "com.medking82.HubClip-tray-away-symbolic"
        );
    }
}
