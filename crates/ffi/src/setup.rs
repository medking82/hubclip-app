//! What Swift can ask of the wizard and draw from its reply.
use crate::{Clips, Core, HubClipError, Screen, Side, failed};
use hubclip_core::setup::{Ask, Digits, Done, Item, Step, Trouble, View, Wizard};
use std::fmt;
use std::sync::Arc;

#[derive(uniffi::Object)]
pub struct Setup {
    core: Arc<Core>,
    wizard: Arc<Wizard>,
}

#[uniffi::export]
impl Setup {
    /// Uses the same live settings and history as the running workers.
    #[uniffi::constructor]
    pub fn new(
        core: Arc<Core>,
        clips: Arc<Clips>,
        name: String,
        host: Option<String>,
    ) -> Result<Self, HubClipError> {
        if !clips
            .core
            .as_ref()
            .is_some_and(|owner| Arc::ptr_eq(owner, &core))
        {
            return Err(failed("setup needs a clipboard opened with the same core"));
        }
        let wizard = Arc::new(Wizard::system(
            core.store.dir.clone(),
            name.clone(),
            host,
            core.store.live.clone(),
            clips.shared.clone(),
        ));
        // The command line links with it too.
        let _ = core.setup.set((name, wizard.clone()));
        Ok(Self { core, wizard })
    }

    pub fn needed(&self) -> bool {
        self.wizard.needed()
    }

    pub fn ask(&self, ask: SetupAsk) -> SetupView {
        let view = self.wizard.ask(ask.into());
        self.core.status.setup_view(view, &self.core.store).into()
    }
}

/// Only `Look` is asked over and over; it changes nothing but shows that a
/// window is still there.
#[derive(uniffi::Enum)]
pub enum SetupAsk {
    Look,
    /// Begins at the welcome, or goes to one thing from the settings.
    Open(Option<SetupItem>),
    /// The first computer: looks for a TV.
    FindTv,
    /// The second computer: goes to typing the digits.
    GoJoin,
    /// Goes from the TV found to typing an address.
    NotThisTv,
    /// Asks the TV in `SetupView::tvs` for permission.
    UseTv(u64),
    UseScreens {
        tv: Option<u64>,
        monitors: Vec<u64>,
    },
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
    /// Six secret digits travel as a plain String across the bridge.
    Join(String),
    Skip,
    Back,
    /// From the last step, or by closing the window at any step.
    Close,
}

impl From<SetupAsk> for Ask {
    fn from(ask: SetupAsk) -> Self {
        // An index too large for this system must stay out of range.
        let index = |n| usize::try_from(n).unwrap_or(usize::MAX);
        match ask {
            SetupAsk::Look => Self::Look,
            SetupAsk::Open(item) => Self::Open(item.map(Into::into)),
            SetupAsk::FindTv => Self::FindTv,
            SetupAsk::GoJoin => Self::GoJoin,
            SetupAsk::NotThisTv => Self::NotThisTv,
            SetupAsk::UseTv(tv) => Self::UseTv(index(tv)),
            SetupAsk::UseScreens { tv, monitors } => Self::UseScreens {
                tv: tv.map(index),
                monitors: monitors.into_iter().map(index).collect(),
            },
            SetupAsk::RetryMonitor => Self::RetryMonitor,
            SetupAsk::UseMonitorInput(input) => Self::UseMonitorInput(input),
            SetupAsk::UseAddress(address) => Self::UseAddress(address),
            SetupAsk::ConfirmInput => Self::ConfirmInput,
            SetupAsk::PickInput => Self::PickInput,
            SetupAsk::TryInput(input) => Self::TryInput(input),
            SetupAsk::SawIt => Self::SawIt,
            SetupAsk::Learn => Self::Learn,
            SetupAsk::AcceptReplug => Self::AcceptReplug,
            SetupAsk::ShowDigits => Self::ShowDigits,
            SetupAsk::NewDigits => Self::NewDigits,
            SetupAsk::Join(digits) => Self::Join(Digits(digits)),
            SetupAsk::Skip => Self::Skip,
            SetupAsk::Back => Self::Back,
            SetupAsk::Close => Self::Close,
        }
    }
}

impl From<Ask> for SetupAsk {
    fn from(ask: Ask) -> Self {
        match ask {
            Ask::Look => Self::Look,
            Ask::Open(item) => Self::Open(item.map(Into::into)),
            Ask::FindTv => Self::FindTv,
            Ask::GoJoin => Self::GoJoin,
            Ask::NotThisTv => Self::NotThisTv,
            Ask::UseTv(index) => Self::UseTv(index as u64),
            Ask::UseScreens { tv, monitors } => Self::UseScreens {
                tv: tv.map(|n| n as u64),
                monitors: monitors.into_iter().map(|n| n as u64).collect(),
            },
            Ask::MonitorAllowed | Ask::RetryMonitor => Self::RetryMonitor,
            Ask::UseMonitorInput(input) => Self::UseMonitorInput(input),
            Ask::UseAddress(address) => Self::UseAddress(address),
            Ask::ConfirmInput => Self::ConfirmInput,
            Ask::PickInput => Self::PickInput,
            Ask::TryInput(input) => Self::TryInput(input),
            Ask::SawIt => Self::SawIt,
            Ask::Learn => Self::Learn,
            Ask::AcceptReplug => Self::AcceptReplug,
            Ask::ShowDigits => Self::ShowDigits,
            Ask::NewDigits => Self::NewDigits,
            // Only the command line joins without a screen.
            Ask::Join(Digits(digits)) | Ask::JoinOnly(Digits(digits)) => Self::Join(digits),
            Ask::Skip => Self::Skip,
            Ask::Back => Self::Back,
            Ask::Close => Self::Close,
        }
    }
}

#[derive(uniffi::Enum)]
pub enum SetupItem {
    Tv,
    Input,
    Hub,
    Peer,
    Screens,
}

impl From<SetupItem> for Item {
    fn from(item: SetupItem) -> Self {
        match item {
            SetupItem::Tv => Self::Tv,
            SetupItem::Input => Self::Input,
            SetupItem::Hub => Self::Hub,
            SetupItem::Peer => Self::Peer,
            SetupItem::Screens => Self::Screens,
        }
    }
}

impl From<Item> for SetupItem {
    fn from(item: Item) -> Self {
        match item {
            Item::Tv => Self::Tv,
            Item::Input => Self::Input,
            Item::Hub => Self::Hub,
            Item::Peer => Self::Peer,
            Item::Screens => Self::Screens,
        }
    }
}

#[derive(Debug, PartialEq, uniffi::Enum)]
pub enum SetupStep {
    Welcome,
    TvSearch,
    TvFound,
    TvAllow,
    TvNone,
    Hdmi,
    HdmiPick,
    HdmiTry,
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

/// The wizard's own answer at a step, for the pictures of the window.
#[uniffi::export]
fn setup_example(step: SetupStep, joined: bool, tv: &str, peer: &str) -> SetupView {
    View::example(step.into(), joined, tv, peer).into()
}

#[uniffi::export]
pub fn setup_example_with_monitors(
    step: SetupStep,
    tv: Option<String>,
    monitors: Vec<Screen>,
    peer: &str,
) -> SetupView {
    let monitors: Vec<_> = monitors.into_iter().map(Into::into).collect();
    View::example_with_monitors(step.into(), tv.as_deref(), &monitors, peer).into()
}

impl From<SetupStep> for Step {
    fn from(step: SetupStep) -> Self {
        match step {
            SetupStep::Welcome => Self::Welcome,
            SetupStep::TvSearch => Self::TvSearch,
            SetupStep::TvFound => Self::TvFound,
            SetupStep::TvAllow => Self::TvAllow,
            SetupStep::TvNone => Self::TvNone,
            SetupStep::Hdmi => Self::Hdmi,
            SetupStep::HdmiPick => Self::HdmiPick,
            SetupStep::HdmiTry => Self::HdmiTry,
            SetupStep::MonitorInput => Self::MonitorInput,
            SetupStep::MonitorPick => Self::MonitorPick,
            SetupStep::MonitorSilent => Self::MonitorSilent,
            SetupStep::Learn => Self::Learn,
            SetupStep::Learned => Self::Learned,
            SetupStep::LearnNone => Self::LearnNone,
            SetupStep::LearnTrace => Self::LearnTrace,
            SetupStep::Code => Self::Code,
            SetupStep::Join => Self::Join,
            SetupStep::Check => Self::Check,
        }
    }
}

impl From<Step> for SetupStep {
    fn from(step: Step) -> Self {
        match step {
            Step::Welcome => Self::Welcome,
            Step::TvSearch => Self::TvSearch,
            Step::TvFound => Self::TvFound,
            Step::TvAllow => Self::TvAllow,
            Step::TvNone => Self::TvNone,
            Step::Hdmi => Self::Hdmi,
            Step::HdmiPick => Self::HdmiPick,
            Step::HdmiTry => Self::HdmiTry,
            Step::MonitorInput => Self::MonitorInput,
            Step::MonitorPick => Self::MonitorPick,
            // Only Ubuntu asks for permission.
            Step::MonitorAllow | Step::MonitorSilent => Self::MonitorSilent,
            Step::Learn => Self::Learn,
            Step::Learned => Self::Learned,
            Step::LearnNone => Self::LearnNone,
            Step::LearnTrace => Self::LearnTrace,
            Step::Code => Self::Code,
            Step::Join => Self::Join,
            Step::Check => Self::Check,
        }
    }
}

/// What went wrong at the present step, until the next try.
#[derive(Debug, PartialEq, uniffi::Enum)]
pub enum SetupTrouble {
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

impl From<Trouble> for SetupTrouble {
    fn from(trouble: Trouble) -> Self {
        match trouble {
            Trouble::NotAllowed => Self::NotAllowed,
            Trouble::TvUnreachable => Self::TvUnreachable,
            Trouble::WrongDigits { tries_left } => Self::WrongDigits { tries_left },
            Trouble::DigitsOver => Self::DigitsOver,
            Trouble::NoPeer => Self::NoPeer,
            Trouble::CouldNotSave => Self::CouldNotSave,
            Trouble::Other => Self::Other,
            Trouble::MonitorsAlike => Self::MonitorsAlike,
        }
    }
}

#[derive(uniffi::Record)]
pub struct SetupDone {
    pub tv: bool,
    pub input: bool,
    pub hub: bool,
    pub peer: bool,
}

impl From<Done> for SetupDone {
    fn from(
        Done {
            tv,
            input,
            hub,
            peer,
        }: Done,
    ) -> Self {
        Self {
            tv,
            input,
            hub,
            peer,
        }
    }
}

#[derive(uniffi::Record)]
pub struct SetupView {
    pub step: SetupStep,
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
    /// Six secret digits travel as a plain String across the bridge.
    pub digits: Option<String>,
    /// Typed digits are being checked.
    pub joining: bool,
    /// The other computer's name, once known.
    pub peer: Option<String>,
    pub done: SetupDone,
    /// The hub leaves nothing behind, so plugging it in may switch the TV too.
    pub replug: bool,
    pub trouble: Option<SetupTrouble>,
    pub monitors: Vec<String>,
    pub monitor: Option<String>,
    pub monitor_input: Option<u8>,
    // Swift uses an array here. UniFFI turns Vec<u8> into Data.
    pub monitor_inputs: Vec<u16>,
    pub monitor_busy: bool,
    pub screens: Vec<Screen>,
}

impl fmt::Debug for SetupView {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SetupView")
            .field("step", &self.step)
            .field("trouble", &self.trouble)
            .finish_non_exhaustive()
    }
}

impl From<View> for SetupView {
    fn from(view: View) -> Self {
        let View {
            step,
            joined,
            tvs,
            tv,
            input,
            seconds_left,
            presses,
            settling,
            side,
            digits,
            joining,
            peer,
            done,
            replug,
            trouble,
            monitors,
            monitor,
            monitor_input,
            monitor_inputs,
            monitor_busy,
            screens,
        } = view;
        Self {
            step: step.into(),
            joined,
            tvs,
            tv,
            input,
            seconds_left,
            presses,
            settling,
            side: side.map(Into::into),
            digits: digits.map(|Digits(digits)| digits),
            joining,
            peer,
            done: done.into(),
            replug,
            trouble: trouble.map(Into::into),
            monitors,
            monitor,
            monitor_input,
            monitor_inputs: monitor_inputs.into_iter().map(u16::from).collect(),
            monitor_busy,
            screens: screens.into_iter().map(Into::into).collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ScreenId;
    use hubclip_core::detector;

    #[test]
    fn swift_can_ask_for_every_action_and_open_every_item() {
        for (swift, core) in [
            (SetupAsk::Look, Ask::Look),
            (SetupAsk::Open(None), Ask::Open(None)),
            (
                SetupAsk::Open(Some(SetupItem::Tv)),
                Ask::Open(Some(Item::Tv)),
            ),
            (
                SetupAsk::Open(Some(SetupItem::Input)),
                Ask::Open(Some(Item::Input)),
            ),
            (
                SetupAsk::Open(Some(SetupItem::Hub)),
                Ask::Open(Some(Item::Hub)),
            ),
            (
                SetupAsk::Open(Some(SetupItem::Peer)),
                Ask::Open(Some(Item::Peer)),
            ),
            (
                SetupAsk::Open(Some(SetupItem::Screens)),
                Ask::Open(Some(Item::Screens)),
            ),
            (SetupAsk::FindTv, Ask::FindTv),
            (SetupAsk::GoJoin, Ask::GoJoin),
            (SetupAsk::NotThisTv, Ask::NotThisTv),
            (SetupAsk::UseTv(513), Ask::UseTv(513)),
            (
                SetupAsk::UseScreens {
                    tv: Some(2),
                    monitors: vec![513, 0],
                },
                Ask::UseScreens {
                    tv: Some(2),
                    monitors: vec![513, 0],
                },
            ),
            (
                SetupAsk::UseScreens {
                    tv: None,
                    monitors: vec![1],
                },
                Ask::UseScreens {
                    tv: None,
                    monitors: vec![1],
                },
            ),
            (SetupAsk::RetryMonitor, Ask::RetryMonitor),
            (SetupAsk::UseMonitorInput(0xee), Ask::UseMonitorInput(0xee)),
            (
                SetupAsk::UseAddress("192.0.2.12".into()),
                Ask::UseAddress("192.0.2.12".into()),
            ),
            (SetupAsk::ConfirmInput, Ask::ConfirmInput),
            (SetupAsk::PickInput, Ask::PickInput),
            (SetupAsk::TryInput(3), Ask::TryInput(3)),
            (SetupAsk::SawIt, Ask::SawIt),
            (SetupAsk::Learn, Ask::Learn),
            (SetupAsk::AcceptReplug, Ask::AcceptReplug),
            (SetupAsk::ShowDigits, Ask::ShowDigits),
            (SetupAsk::NewDigits, Ask::NewDigits),
            (
                SetupAsk::Join("064281".into()),
                Ask::Join(Digits("064281".into())),
            ),
            (SetupAsk::Skip, Ask::Skip),
            (SetupAsk::Back, Ask::Back),
            (SetupAsk::Close, Ask::Close),
        ] {
            assert_eq!(Ask::from(swift), core);
            assert_eq!(Ask::from(SetupAsk::from(core.clone())), core);
        }
    }

    #[test]
    fn swift_can_draw_every_step_and_report_every_trouble() {
        for (step, expected) in [
            (Step::Welcome, SetupStep::Welcome),
            (Step::TvSearch, SetupStep::TvSearch),
            (Step::TvFound, SetupStep::TvFound),
            (Step::TvAllow, SetupStep::TvAllow),
            (Step::TvNone, SetupStep::TvNone),
            (Step::Hdmi, SetupStep::Hdmi),
            (Step::HdmiPick, SetupStep::HdmiPick),
            (Step::HdmiTry, SetupStep::HdmiTry),
            (Step::MonitorInput, SetupStep::MonitorInput),
            (Step::MonitorPick, SetupStep::MonitorPick),
            (Step::MonitorSilent, SetupStep::MonitorSilent),
            (Step::Learn, SetupStep::Learn),
            (Step::Learned, SetupStep::Learned),
            (Step::LearnNone, SetupStep::LearnNone),
            (Step::LearnTrace, SetupStep::LearnTrace),
            (Step::Code, SetupStep::Code),
            (Step::Join, SetupStep::Join),
            (Step::Check, SetupStep::Check),
        ] {
            assert_eq!(
                SetupView::from(View {
                    step,
                    tvs: vec!["Example TV".into()],
                    ..View::default()
                })
                .step,
                expected
            );
            assert_eq!(Step::from(expected), step);
        }
        for (trouble, expected) in [
            (Trouble::NotAllowed, SetupTrouble::NotAllowed),
            (Trouble::TvUnreachable, SetupTrouble::TvUnreachable),
            (
                Trouble::WrongDigits { tries_left: 2 },
                SetupTrouble::WrongDigits { tries_left: 2 },
            ),
            (Trouble::DigitsOver, SetupTrouble::DigitsOver),
            (Trouble::NoPeer, SetupTrouble::NoPeer),
            (Trouble::CouldNotSave, SetupTrouble::CouldNotSave),
            (Trouble::Other, SetupTrouble::Other),
            (Trouble::MonitorsAlike, SetupTrouble::MonitorsAlike),
        ] {
            let view = SetupView::from(View {
                trouble: Some(trouble),
                ..View::default()
            });
            assert_eq!(view.trouble, Some(expected));
        }
    }

    #[test]
    fn swift_can_offer_monitors_even_when_no_tv_was_found() {
        let view = SetupView::from(View {
            step: Step::TvFound,
            monitors: vec!["Example Screen".into()],
            ..View::default()
        });
        assert_eq!(view.step, SetupStep::TvFound);
        assert!(view.tvs.is_empty());
        assert_eq!(view.monitors, ["Example Screen"]);
    }

    #[test]
    fn swift_offers_a_retry_in_place_of_the_ubuntu_permission_step() {
        let view = SetupView::from(View {
            step: Step::MonitorAllow,
            monitor: Some("Example Screen".into()),
            monitor_busy: true,
            ..View::default()
        });
        assert_eq!(view.step, SetupStep::MonitorSilent);
        assert_eq!(view.monitor.as_deref(), Some("Example Screen"));
        assert!(view.monitor_busy);
        assert!(matches!(
            SetupAsk::from(Ask::MonitorAllowed),
            SetupAsk::RetryMonitor
        ));
    }

    #[test]
    fn the_example_keeps_a_monitor_and_its_inputs_without_a_tv() {
        let monitor = Screen {
            id: ScreenId::Monitor {
                maker: "XYZ".into(),
                model: 0x1234,
                serial: 0,
                serial_text: Some("Unit B".into()),
                name: None,
            },
            name: "Sample display".into(),
            input: 0x1b,
            enabled: true,
        };
        let view = setup_example_with_monitors(
            SetupStep::MonitorPick,
            None,
            vec![monitor.clone()],
            "Sample peer",
        );
        assert_eq!(view.step, SetupStep::MonitorPick);
        assert_eq!(view.monitor.as_deref(), Some("Sample display"));
        assert_eq!(view.monitor_input, Some(0x1b));
        assert_eq!(view.monitor_inputs, [0x0fu16, 0x10, 0x11, 0x1b]);
        let view = setup_example_with_monitors(
            SetupStep::Check,
            None,
            vec![monitor.clone()],
            "Sample peer",
        );
        assert_eq!(view.tv, None);
        assert!(!view.done.tv);
        assert_eq!(view.screens, [monitor]);
    }

    #[test]
    fn the_digits_reach_swift_but_stay_out_of_debug_output() {
        let secret = "064281";
        let digits = Digits(secret.into());
        let ask = Ask::from(SetupAsk::Join(secret.into()));
        let view = View {
            step: Step::Code,
            side: Some(detector::Side::Away),
            digits: Some(digits.clone()),
            ..View::default()
        };
        let core_view_debug = format!("{view:?}");
        let swift = SetupView::from(view);
        assert_eq!(swift.digits.as_deref(), Some(secret));
        assert!(matches!(swift.side, Some(Side::Away)));
        for debug in [
            format!("{digits:?}"),
            format!("{ask:?}"),
            core_view_debug,
            format!("{swift:?}"),
        ] {
            assert!(!debug.contains(secret));
        }
    }
}
