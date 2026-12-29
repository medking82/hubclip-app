//! What Swift can ask of the wizard and draw from its reply.
use crate::{Clips, Core, HubClipError, Side, failed};
use hubclip_core::setup::{Ask, Digits, Done, Item, Step, Trouble, View, Wizard};
use std::fmt;
use std::sync::Arc;

#[derive(uniffi::Object)]
pub struct Setup {
    core: Arc<Core>,
    wizard: Wizard,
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
        let wizard = Wizard::system(
            core.dir.clone(),
            name,
            host,
            core.live.clone(),
            clips.shared.clone(),
        );
        Ok(Self { core, wizard })
    }

    pub fn needed(&self) -> bool {
        self.wizard.needed()
    }

    pub fn ask(&self, ask: SetupAsk) -> SetupView {
        let mut view = self.wizard.ask(ask.into());
        if view.step == Step::Check {
            view.side = self.core.status.side().or(view.side);
        }
        view.into()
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
        match ask {
            SetupAsk::Look => Self::Look,
            SetupAsk::Open(item) => Self::Open(item.map(Into::into)),
            SetupAsk::FindTv => Self::FindTv,
            SetupAsk::GoJoin => Self::GoJoin,
            SetupAsk::NotThisTv => Self::NotThisTv,
            SetupAsk::UseTv(index) => Self::UseTv(usize::try_from(index).unwrap_or(usize::MAX)),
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
            Ask::UseAddress(address) => Self::UseAddress(address),
            Ask::ConfirmInput => Self::ConfirmInput,
            Ask::PickInput => Self::PickInput,
            Ask::TryInput(input) => Self::TryInput(input),
            Ask::SawIt => Self::SawIt,
            Ask::Learn => Self::Learn,
            Ask::AcceptReplug => Self::AcceptReplug,
            Ask::ShowDigits => Self::ShowDigits,
            Ask::NewDigits => Self::NewDigits,
            Ask::Join(Digits(digits)) => Self::Join(digits),
            Ask::Skip => Self::Skip,
            Ask::Back => Self::Back,
            Ask::Close => Self::Close,
            // Swift has no words for these: the Mac cannot switch monitors yet.
            Ask::UseScreens { .. }
            | Ask::MonitorAllowed
            | Ask::RetryMonitor
            | Ask::UseMonitorInput(_) => Self::Look,
        }
    }
}

#[derive(uniffi::Enum)]
pub enum SetupItem {
    Tv,
    Input,
    Hub,
    Peer,
}

impl From<SetupItem> for Item {
    fn from(item: SetupItem) -> Self {
        match item {
            SetupItem::Tv => Self::Tv,
            SetupItem::Input => Self::Input,
            SetupItem::Hub => Self::Hub,
            SetupItem::Peer => Self::Peer,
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
            Item::Screens => Self::Tv,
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
            Step::Learn => Self::Learn,
            Step::Learned => Self::Learned,
            Step::LearnNone => Self::LearnNone,
            Step::LearnTrace => Self::LearnTrace,
            Step::Code => Self::Code,
            Step::Join => Self::Join,
            Step::Check => Self::Check,
            // The Mac finds no monitors, so the wizard never gets here. If it
            // did, this page offers to look again, and its Skip goes on.
            Step::MonitorAllow | Step::MonitorInput | Step::MonitorPick | Step::MonitorSilent => {
                Self::TvNone
            }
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
            Trouble::Other | Trouble::MonitorsAlike => Self::Other,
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
            // Only monitors need these. The TV is in `tv` and `input` too.
            monitors: _,
            monitor: _,
            monitor_input: _,
            monitor_inputs: _,
            monitor_busy: _,
            screens: _,
        } = view;
        // A list without a TV would be empty.
        let step = if step == Step::TvFound && tvs.is_empty() {
            Step::TvNone
        } else {
            step
        };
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
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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
            (SetupAsk::FindTv, Ask::FindTv),
            (SetupAsk::GoJoin, Ask::GoJoin),
            (SetupAsk::NotThisTv, Ask::NotThisTv),
            (SetupAsk::UseTv(513), Ask::UseTv(513)),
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
        ] {
            let view = SetupView::from(View {
                trouble: Some(trouble),
                ..View::default()
            });
            assert_eq!(view.trouble, Some(expected));
        }
    }

    #[test]
    fn swift_never_gets_a_step_about_monitors() {
        for step in [
            Step::TvFound,
            Step::MonitorAllow,
            Step::MonitorInput,
            Step::MonitorPick,
            Step::MonitorSilent,
        ] {
            let view = View {
                step,
                monitors: vec!["Example Screen".into()],
                trouble: Some(Trouble::MonitorsAlike),
                ..View::default()
            };
            let swift = SetupView::from(view);
            assert_eq!(swift.step, SetupStep::TvNone);
            assert_eq!(swift.trouble, Some(SetupTrouble::Other));
        }
        assert!(matches!(SetupItem::from(Item::Screens), SetupItem::Tv));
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
