//! What a window may ask of the wizard, and what it draws. The words are the
//! window's; the service only says where the wizard stands.
use crate::detector::Side;
use crate::local::{ScreenId, ScreenInfo};
use serde::{Deserialize, Serialize};
use std::fmt;

/// Only `Look` is asked over and over; it changes nothing but shows that a
/// window is still there.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Ask {
    Look,
    /// Begins at the welcome, or goes to one thing from the settings.
    Open(Option<Item>),
    /// The first computer: looks for a TV.
    FindTv,
    /// The second computer: goes to typing the digits.
    GoJoin,
    /// Goes from the TV found to typing an address.
    NotThisTv,
    /// Asks the TV in `View::tvs` for permission.
    UseTv(usize),
    UseScreens {
        tv: Option<usize>,
        monitors: Vec<usize>,
    },
    MonitorAllowed,
    RetryMonitor,
    UseMonitorInput(u8),
    UseAddress(String),
    /// The input the TV reports is this computer's.
    ConfirmInput,
    /// Goes to choosing an input by hand.
    PickInput,
    TryInput(u8),
    /// The tried input showed this window.
    SawIt,
    Learn,
    AcceptReplug,
    /// From `Learned` on to the digits.
    ShowDigits,
    NewDigits,
    Join(Digits),
    /// Joins from any step and sets up nothing else, for a computer without a
    /// screen.
    JoinOnly(Digits),
    Skip,
    Back,
    /// From the last step, or by closing the window at any step.
    Close,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Item {
    Tv,
    Input,
    Hub,
    Peer,
    Screens,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Step {
    #[default]
    Welcome,
    TvSearch,
    TvFound,
    TvAllow,
    TvNone,
    Hdmi,
    HdmiPick,
    HdmiTry,
    MonitorAllow,
    MonitorInput,
    MonitorPick,
    MonitorSilent,
    Learn,
    Learned,
    LearnNone,
    LearnTrace,
    Code,
    Join,
    Check,
}

/// Six digits. They are secret, so printing them shows nothing.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Digits(pub String);

impl fmt::Debug for Digits {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("Digits(..)")
    }
}

/// What went wrong at the present step, until the next try.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Trouble {
    /// The viewer refused, or did not answer in time.
    NotAllowed,
    /// Nothing answers at that address, or the TV went away.
    TvUnreachable,
    WrongDigits {
        tries_left: u8,
    },
    /// Expired, already used, or tried too often: new digits are needed.
    DigitsOver,
    /// No other computer is showing digits.
    NoPeer,
    CouldNotSave,
    Other,
    MonitorsAlike,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Done {
    pub tv: bool,
    pub input: bool,
    pub hub: bool,
    pub peer: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct View {
    pub step: Step,
    /// This computer came by the digits of another.
    pub joined: bool,
    /// Names of the TVs found, for `UseTv`.
    pub tvs: Vec<String>,
    /// The TV in use or being asked; None before one is chosen.
    pub tv: Option<String>,
    /// The input being asked about or tried; at `Check` this computer's.
    pub input: Option<u8>,
    /// Until the TV returns by itself.
    pub seconds_left: u64,
    /// Button presses seen, 0 to 4, and whether the last is still settling.
    pub presses: u8,
    pub settling: bool,
    pub side: Option<Side>,
    pub digits: Option<Digits>,
    /// Typed digits are being checked.
    pub joining: bool,
    /// The other computer's name, once known.
    pub peer: Option<String>,
    pub done: Done,
    /// The hub leaves nothing behind, so plugging it in may switch the TV too.
    pub replug: bool,
    pub trouble: Option<Trouble>,
    pub monitors: Vec<String>,
    pub monitor: Option<String>,
    pub monitor_input: Option<u8>,
    pub monitor_inputs: Vec<u8>,
    pub monitor_busy: bool,
    pub screens: Vec<ScreenInfo>,
}

impl View {
    /// What the wizard answers at a step, for the pictures of a window. A test
    /// walks through the real wizard and holds this to its answers, except for
    /// `side`, which the hub decides.
    pub fn example(step: Step, joined: bool, tv: &str, peer: &str) -> Self {
        use Step::*;
        let joined = joined && !matches!(step, Welcome | Join);
        let saved = matches!(
            step,
            MonitorAllow
                | MonitorInput
                | MonitorPick
                | MonitorSilent
                | Learn
                | Learned
                | LearnNone
                | LearnTrace
                | Code
                | Check
        );
        let has_tv = saved || matches!(step, TvAllow | Hdmi | HdmiPick | HdmiTry);
        Self {
            step,
            joined,
            tvs: if matches!(step, Welcome | TvSearch | TvNone | Join) {
                Vec::new()
            } else {
                vec![tv.into()]
            },
            tv: has_tv.then(|| tv.into()),
            input: (saved || matches!(step, Hdmi | HdmiPick | HdmiTry)).then_some(1),
            seconds_left: if step == HdmiTry { 8 } else { 0 },
            presses: if matches!(step, Learned | Code) || step == Check && !joined {
                4
            } else {
                0
            },
            digits: (step == Code).then(|| Digits("482916".into())),
            peer: (joined || step == Check).then(|| peer.into()),
            done: Done {
                tv: saved,
                input: saved,
                hub: joined || matches!(step, Code | Check),
                peer: joined || step == Check,
            },
            screens: if saved {
                vec![ScreenInfo {
                    screen: ScreenId::Tv,
                    name: tv.into(),
                    input: 1,
                    enabled: true,
                }]
            } else {
                Vec::new()
            },
            ..Self::default()
        }
    }

    /// The same on the first computer with monitors, of which the first is
    /// being asked, and with or without a TV.
    pub fn example_with_monitors(
        step: Step,
        tv: Option<&str>,
        monitors: &[ScreenInfo],
        peer: &str,
    ) -> Self {
        use Step::*;
        let mut view = Self::example(step, false, tv.unwrap_or_default(), peer);
        if tv.is_none() {
            view.tvs.clear();
            view.tv = None;
            view.input = None;
            view.done.tv = false;
            view.done.input = false;
            view.screens.clear();
        }
        if !matches!(step, Welcome | TvSearch | Join) {
            view.monitors = monitors.iter().map(|screen| screen.name.clone()).collect();
        }
        if matches!(
            step,
            MonitorAllow | MonitorInput | MonitorPick | MonitorSilent
        ) {
            view.monitor = view.monitors.first().cloned();
        } else if matches!(
            step,
            Learn | Learned | LearnNone | LearnTrace | Code | Check
        ) {
            view.screens.extend_from_slice(monitors);
        }
        if matches!(step, MonitorInput | MonitorPick) {
            view.monitor_input = monitors.first().map(|screen| screen.input);
        }
        if step == MonitorPick {
            view.monitor_inputs = vec![0x0f, 0x10, 0x11, 0x1b];
        }
        view
    }
}
