#[path = "monitor_tests.rs"]
mod monitor_tests;

use super::*;
use crate::live::Live;
use crate::nearby::Role;
use crate::settings;
use crate::setup::store::Store;
use anyhow::bail;
use std::fs;
use std::net::IpAddr;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, AtomicUsize, Ordering::SeqCst};

const TV: &str = "192.0.2.10";
const PEER: &str = "Spruce";
const SYNC_HOST: &str = "spruce.local";
const PEER_ADDRESS: std::net::Ipv4Addr = std::net::Ipv4Addr::new(192, 0, 2, 30);

fn found() -> Target {
    Target::new(TV.into(), Some("Test screen".into()))
}

struct Fake {
    store: Store,
    clock: Instant,
    elapsed: AtomicU64,
    prompts: AtomicUsize,
    block_prompt: AtomicBool,
    prompt_cancelled: AtomicBool,
    refusal: Mutex<Option<Trouble>>,
    picture: Arc<AtomicU8>,
    trial_seconds: Arc<AtomicU64>,
    hold_trial: Arc<AtomicBool>,
    paused: Arc<AtomicBool>,
    learned: Mutex<Option<Learned>>,
    offer_taken: AtomicBool,
    offering: AtomicUsize,
    screens: monitor_tests::Screens,
    _dir: tempfile::TempDir,
}

impl Fake {
    fn new() -> Arc<Self> {
        let dir = tempfile::tempdir().unwrap();
        Arc::new(Fake {
            store: Store {
                dir: dir.path().into(),
                live: Arc::new(Live::open(dir.path()).unwrap()),
            },
            clock: Instant::now(),
            elapsed: AtomicU64::new(0),
            prompts: AtomicUsize::new(0),
            block_prompt: AtomicBool::new(false),
            prompt_cancelled: AtomicBool::new(false),
            refusal: Mutex::new(None),
            picture: Arc::new(AtomicU8::new(1)),
            trial_seconds: Arc::new(AtomicU64::new(8)),
            hold_trial: Arc::new(AtomicBool::new(false)),
            paused: Arc::default(),
            learned: Mutex::new(None),
            offer_taken: AtomicBool::new(false),
            offering: AtomicUsize::new(0),
            screens: Default::default(),
            _dir: dir,
        })
    }

    fn wizard(self: &Arc<Self>) -> Wizard {
        Wizard::new(self.clone())
    }

    fn pairing() -> Pairing {
        Pairing {
            key: "test-pairing".into(),
            certificate: "test-certificate".into(),
        }
    }

    fn peer() -> Peer {
        Peer {
            name: PEER.into(),
            connector: Role::Joins,
            sync_host: Some(SYNC_HOST.into()),
            sync_address: Some(PEER_ADDRESS),
        }
    }

    fn bytes(&self) -> [Option<Vec<u8>>; 3] {
        ["config.toml", "tv-pairing", "clipboard-key"]
            .map(|name| fs::read(self.store.dir.join(name)).ok())
    }
}

impl Host for Fake {
    fn now(&self) -> Instant {
        self.clock
            + Duration::from_secs(self.elapsed.load(SeqCst))
            + Duration::from_millis(self.screens.elapsed.load(SeqCst))
    }

    fn present(&self) -> Present {
        self.store.present()
    }

    fn needed(&self) -> bool {
        self.store.needed()
    }

    fn mark(&self, finished: bool) -> Result<()> {
        self.store.mark(finished)
    }

    fn find(&self) -> Result<Vec<Target>> {
        if self.screens.search_fails.load(SeqCst) {
            bail!("TV discovery failed");
        }
        if self.screens.no_tv.load(SeqCst) {
            return Ok(Vec::new());
        }
        Ok(vec![found()])
    }

    fn list_monitors(&self) -> Vec<MonitorTarget> {
        self.screens.list()
    }

    fn open_monitor(&self, target: &MonitorTarget) -> Result<ReadOnly, MonitorError> {
        self.screens.open(target)
    }

    fn save_monitor(&self, id: &Identity, input: u8) -> Result<()> {
        if self.screens.save_fails.load(SeqCst) {
            bail!("settings could not be written");
        }
        let connected: Vec<_> = self
            .screens
            .list()
            .into_iter()
            .map(|m| m.identity)
            .collect();
        self.store.monitor(id, input, &connected)
    }

    fn wait_for_monitor(&self, stop: &Stop, time: Duration) -> bool {
        self.screens
            .elapsed
            .fetch_add(time.as_millis() as u64, SeqCst);
        stop.is_stopped()
    }

    fn connect(
        &self,
        target: &Target,
        reuse: bool,
        stop: &Stop,
        prompt: &dyn Fn(),
    ) -> Result<Connected, Trouble> {
        let trouble = *self.refusal.lock().unwrap();
        if trouble == Some(Trouble::TvUnreachable) {
            return Err(Trouble::TvUnreachable);
        }
        if !reuse || !self.present().paired || target.host != TV {
            self.prompts.fetch_add(1, SeqCst);
            prompt();
            while self.block_prompt.load(SeqCst) {
                if stop.wait(POLL) {
                    self.prompt_cancelled.store(true, SeqCst);
                    return Err(Trouble::NotAllowed);
                }
            }
        }
        if let Some(trouble) = trouble {
            return Err(trouble);
        }
        let input = self.picture.load(SeqCst);
        Ok(Connected {
            address: None,
            pairing: Self::pairing(),
            input: (input > 0).then_some(input),
        })
    }

    fn trial(&self, _: &Target, _: Arc<Pairing>) -> Box<dyn InputTrial> {
        Box::new(FakeTrial {
            picture: self.picture.clone(),
            seconds: self.trial_seconds.clone(),
            hold: self.hold_trial.clone(),
            before: None,
        })
    }

    fn save_input(
        &self,
        target: &Target,
        address: Option<IpAddr>,
        hdmi: u8,
        pairing: &Pairing,
    ) -> Result<()> {
        self.store.input(target, address, hdmi, pairing)
    }

    fn pause_for_learning(&self) -> Box<dyn Send> {
        self.paused.store(true, SeqCst);
        Box::new(Pause(self.paused.clone()))
    }

    fn learn(&self, stop: &Stop, report: &mut dyn FnMut(Progress)) -> Result<Option<Learned>> {
        report(Progress {
            steps: 1,
            settling: true,
        });
        while !stop.is_stopped() {
            if let Some(result) = self.learned.lock().unwrap().take() {
                report(Progress {
                    steps: 4,
                    settling: false,
                });
                return Ok(Some(result));
            }
            stop.wait(Duration::from_millis(5));
        }
        Ok(None)
    }

    fn save_hub(&self, hub: &Model) -> Result<()> {
        self.store.hub(hub)
    }

    fn show(&self, offer: &Offer, _: &Present, stop: &Stop) -> Result<Option<Peer>> {
        self.offering.fetch_add(1, SeqCst);
        while matches!(offer.status(), OfferStatus::Waiting) && !stop.is_stopped() {
            if self.offer_taken.swap(false, SeqCst) {
                self.store.peer(PEER, &[9; 32], None, None, None)?.commit();
                return Ok(Some(Self::peer()));
            }
            stop.wait(Duration::from_millis(5));
        }
        Ok(None)
    }

    fn join(&self, digits: &Digits, _: &Stop) -> Result<Joined, Trouble> {
        if digits.0 != "234567" {
            return Err(Trouble::WrongDigits { tries_left: 2 });
        }
        let peer = Self::peer();
        self.store
            .peer(
                PEER,
                &[8; 32],
                peer.sync_host.as_deref(),
                peer.sync_address,
                Some(&Model::default()),
            )
            .map_err(|_| Trouble::CouldNotSave)?
            .commit();
        Ok(Joined {
            target: (!self.screens.no_tv.load(SeqCst)).then(found),
            hub: true,
            peer,
        })
    }
}

struct Pause(Arc<AtomicBool>);

impl Drop for Pause {
    fn drop(&mut self) {
        self.0.store(false, SeqCst);
    }
}

struct FakeTrial {
    picture: Arc<AtomicU8>,
    seconds: Arc<AtomicU64>,
    hold: Arc<AtomicBool>,
    before: Option<u8>,
}

impl InputTrial for FakeTrial {
    fn start(&mut self, hdmi: u8) -> Result<()> {
        self.before = Some(self.picture.swap(hdmi, SeqCst));
        until(|| !self.hold.load(SeqCst));
        Ok(())
    }

    fn seconds_left(&self) -> u64 {
        self.seconds.load(SeqCst)
    }

    fn confirm(&mut self) -> Result<bool> {
        if self.seconds_left() == 0 {
            return Ok(false);
        }
        self.before = None;
        Ok(true)
    }

    fn restore(&mut self) -> Result<()> {
        if let Some(before) = self.before.take() {
            self.picture.store(before, SeqCst);
        }
        Ok(())
    }
}

fn until(mut ready: impl FnMut() -> bool) {
    let start = Instant::now();
    while !ready() {
        assert!(
            start.elapsed() < Duration::from_secs(3),
            "timed out waiting for the wizard"
        );
        thread::sleep(Duration::from_millis(5));
    }
}

fn look(wizard: &Wizard, want: Step) -> View {
    let mut view = wizard.ask(Ask::Look);
    until(|| {
        view = wizard.ask(Ask::Look);
        view.step == want
    });
    view
}

fn find_tv(wizard: &Wizard) {
    wizard.ask(Ask::FindTv);
    assert_eq!(look(wizard, Step::TvFound).tvs, ["Test screen"]);
}

fn discover_and_pair(wizard: &Wizard) {
    find_tv(wizard);
    wizard.ask(Ask::UseTv(0));
    look(wizard, Step::Hdmi);
}

#[test]
fn the_first_computer_confirms_the_picture_learns_and_offers_digits() {
    let host = Fake::new();
    let wizard = host.wizard();
    assert!(wizard.needed());
    assert_eq!(wizard.ask(Ask::Open(None)).step, Step::Welcome);
    discover_and_pair(&wizard);
    assert_eq!(host.bytes(), [None, None, None]);
    wizard.ask(Ask::ConfirmInput);
    let view = look(&wizard, Step::Learn);
    assert!(view.done.tv && view.done.input);
    assert_eq!(host.store.live.current().1.config.tv.hdmi, 1);
    *host.learned.lock().unwrap() = Some(Learned::Known(Model::default()));
    assert_eq!(look(&wizard, Step::Learned).presses, 4);
    assert!(!host.present().done.hub);
    wizard.ask(Ask::ShowDigits);
    until(|| wizard.ask(Ask::Look).digits.is_some());
    assert!(host.present().done.hub);
    assert!(!host.paused.load(SeqCst));
    host.offer_taken.store(true, SeqCst);
    let view = look(&wizard, Step::Check);
    assert_eq!(
        view.done,
        Done {
            tv: true,
            input: true,
            hub: true,
            peer: true
        }
    );
    assert_eq!(view.peer.as_deref(), Some(PEER));
    assert!(host.store.live.current().1.config.clipboard.peer.is_none());
    wizard.ask(Ask::Close);
    assert_eq!(
        fs::read(host.store.dir.join("setup-seen")).unwrap(),
        b"new finished\n"
    );
    assert!(!host.wizard().needed());
}

#[test]
fn joining_from_the_command_line_leaves_the_tv_alone() {
    let host = Fake::new();
    let wizard = host.wizard();
    wizard.ask(Ask::JoinOnly(Digits("765432".into())));
    until(|| wizard.ask(Ask::Look).trouble == Some(Trouble::WrongDigits { tries_left: 2 }));
    wizard.ask(Ask::Open(None));
    wizard.ask(Ask::JoinOnly(Digits("234567".into())));
    let view = look(&wizard, Step::Check);
    assert!(view.done.peer && !view.done.tv);
    assert_eq!(view.peer.as_deref(), Some(PEER));
    assert_eq!(host.prompts.load(SeqCst), 0);
}

#[test]
fn the_second_computer_retries_wrong_digits_then_gets_its_own_tv_pairing() {
    let host = Fake::new();
    let wizard = host.wizard();
    assert_eq!(wizard.ask(Ask::GoJoin).step, Step::Join);
    wizard.ask(Ask::Join(Digits("765432".into())));
    until(|| wizard.ask(Ask::Look).trouble == Some(Trouble::WrongDigits { tries_left: 2 }));
    host.block_prompt.store(true, SeqCst);
    wizard.ask(Ask::Join(Digits("234567".into())));
    let view = look(&wizard, Step::TvAllow);
    assert!(view.joined && view.done.hub && view.done.peer);
    assert_eq!(view.peer.as_deref(), Some(PEER));
    assert!(host.store.live.current().1.config.tv.host.is_empty());
    assert_eq!(
        host.store.live.current().1.config.clipboard.peer.as_deref(),
        Some(SYNC_HOST)
    );
    let kept = crate::address::last_address(&host.store.dir, SYNC_HOST);
    assert_eq!(fs::read_to_string(kept).unwrap(), PEER_ADDRESS.to_string());
    host.block_prompt.store(false, SeqCst);
    look(&wizard, Step::Hdmi);
    wizard.ask(Ask::ConfirmInput);
    let view = look(&wizard, Step::Check);
    assert!(view.joined && view.done.tv && view.done.input);
    assert_eq!(host.prompts.load(SeqCst), 1);
}

#[test]
fn skipping_welcome_join_tv_input_hub_or_peer_keeps_the_settings_bytes() {
    let host = Fake::new();
    for from in [
        Step::Welcome,
        Step::Join,
        Step::TvFound,
        Step::Hdmi,
        Step::Learn,
        Step::Code,
    ] {
        let wizard = host.wizard();
        match from {
            Step::Welcome => {}
            Step::Join => {
                wizard.ask(Ask::GoJoin);
            }
            Step::TvFound => find_tv(&wizard),
            Step::Hdmi => discover_and_pair(&wizard),
            Step::Learn => {
                wizard.ask(Ask::Open(Some(Item::Hub)));
            }
            Step::Code => {
                wizard.ask(Ask::Open(Some(Item::Peer)));
            }
            _ => unreachable!(),
        }
        let next = match from {
            Step::TvFound | Step::Hdmi => Step::Learn,
            Step::Learn => Step::Code,
            _ => Step::Check,
        };
        assert_eq!(wizard.ask(Ask::Skip).step, next);
        assert_eq!(host.bytes(), [None, None, None]);
    }
}

#[test]
fn going_back_cancels_permission_and_a_late_reply_cannot_save_it() {
    let host = Fake::new();
    let wizard = host.wizard();
    host.block_prompt.store(true, SeqCst);
    find_tv(&wizard);
    wizard.ask(Ask::UseTv(0));
    look(&wizard, Step::TvAllow);
    assert_eq!(wizard.ask(Ask::Back).step, Step::TvFound);
    until(|| host.prompt_cancelled.load(SeqCst));
    assert_eq!(wizard.ask(Ask::Back).step, Step::Welcome);
    assert_eq!(host.bytes(), [None, None, None]);
}

#[test]
fn tv_permission_is_cancelled_when_the_window_disappears() {
    let host = Fake::new();
    let wizard = host.wizard();
    host.block_prompt.store(true, SeqCst);
    find_tv(&wizard);
    wizard.ask(Ask::UseTv(0));
    look(&wizard, Step::TvAllow);
    host.elapsed.store(15, SeqCst);
    until(|| host.prompt_cancelled.load(SeqCst));
    assert_eq!(wizard.ask(Ask::Look).step, Step::TvFound);
    assert_eq!(host.bytes(), [None, None, None]);
}

#[test]
fn an_existing_tv_can_be_redone_from_check_without_another_prompt() {
    let host = Fake::new();
    host.store
        .input(&found(), None, 2, &Fake::pairing())
        .unwrap();
    let wizard = host.wizard();
    let check = wizard.ask(Ask::Skip);
    assert_eq!(check.step, Step::Check);
    assert!(check.done.tv && check.done.input);
    let hdmi = wizard.ask(Ask::Open(Some(Item::Input)));
    assert!(hdmi.done.tv && hdmi.done.input);
    assert_eq!(look(&wizard, Step::Hdmi).input, Some(1));
    wizard.ask(Ask::ConfirmInput);
    look(&wizard, Step::Learn);
    assert_eq!(host.store.live.current().1.config.tv.hdmi, 1);
    assert_eq!(host.prompts.load(SeqCst), 0);
}

#[test]
fn closing_a_replacement_draft_keeps_existing_files_byte_for_byte() {
    let host = Fake::new();
    let other = Target::new("192.0.2.22".into(), None);
    host.store.input(&other, None, 4, &Fake::pairing()).unwrap();
    host.store
        .peer(PEER, &[9; 32], Some(SYNC_HOST), None, None)
        .unwrap()
        .commit();
    let before = host.bytes();
    let wizard = host.wizard();
    discover_and_pair(&wizard);
    wizard.ask(Ask::Close);
    assert_eq!(host.bytes(), before);
}

#[test]
fn permission_refusal_and_unreachable_addresses_return_to_different_steps() {
    let host = Fake::new();
    let wizard = host.wizard();
    find_tv(&wizard);
    *host.refusal.lock().unwrap() = Some(Trouble::NotAllowed);
    wizard.ask(Ask::UseTv(0));
    until(|| {
        let view = wizard.ask(Ask::Look);
        view.step == Step::TvFound && view.trouble == Some(Trouble::NotAllowed)
    });
    wizard.ask(Ask::NotThisTv);
    *host.refusal.lock().unwrap() = Some(Trouble::TvUnreachable);
    assert_eq!(wizard.ask(Ask::UseAddress(TV.into())).step, Step::TvNone);
    until(|| {
        let view = wizard.ask(Ask::Look);
        view.step == Step::TvNone && view.trouble == Some(Trouble::TvUnreachable)
    });
}

#[test]
fn the_picture_returns_after_the_trial_or_window_times_out() {
    for window_gone in [false, true] {
        let host = Fake::new();
        host.picture.store(0, SeqCst);
        let wizard = host.wizard();
        find_tv(&wizard);
        wizard.ask(Ask::UseTv(0));
        look(&wizard, Step::HdmiPick);
        wizard.ask(Ask::TryInput(2));
        until(|| wizard.ask(Ask::Look).seconds_left == 8);
        assert_eq!(host.picture.load(SeqCst), 2);
        if window_gone {
            host.elapsed.store(15, SeqCst);
            until(|| host.picture.load(SeqCst) == 0);
        } else {
            host.trial_seconds.store(0, SeqCst);
        }
        assert_eq!(look(&wizard, Step::HdmiPick).seconds_left, 0);
        until(|| host.picture.load(SeqCst) == 0);
        assert_eq!(host.bytes(), [None, None, None]);
    }
}

#[test]
fn the_window_can_look_and_go_back_while_a_trial_is_starting() {
    let host = Fake::new();
    let wizard = host.wizard();
    discover_and_pair(&wizard);
    wizard.ask(Ask::PickInput);
    host.hold_trial.store(true, SeqCst);
    wizard.ask(Ask::TryInput(2));
    until(|| host.picture.load(SeqCst) == 2);
    assert_eq!(wizard.ask(Ask::Look).step, Step::HdmiTry);
    assert_eq!(wizard.ask(Ask::Back).step, Step::HdmiPick);
    host.hold_trial.store(false, SeqCst);
    until(|| host.picture.load(SeqCst) == 1);
}

#[test]
fn seeing_the_tried_input_keeps_it_and_saves_it() {
    let host = Fake::new();
    let wizard = host.wizard();
    discover_and_pair(&wizard);
    wizard.ask(Ask::PickInput);
    wizard.ask(Ask::TryInput(3));
    until(|| wizard.ask(Ask::Look).seconds_left == 8);
    wizard.ask(Ask::SawIt);
    assert!(look(&wizard, Step::Learn).done.input);
    assert_eq!(host.picture.load(SeqCst), 3);
    assert_eq!(host.store.live.current().1.config.tv.hdmi, 3);
}

#[test]
fn learning_releases_its_pause_when_the_window_disappears() {
    let host = Fake::new();
    let wizard = host.wizard();
    wizard.ask(Ask::Open(Some(Item::Hub)));
    until(|| host.paused.load(SeqCst) && wizard.ask(Ask::Look).settling);
    host.elapsed.store(15, SeqCst);
    until(|| !host.paused.load(SeqCst));
    assert_eq!(wizard.ask(Ask::Look).step, Step::LearnNone);
    assert_eq!(host.bytes(), [None, None, None]);
}

#[test]
fn a_linkless_hub_is_only_saved_after_explicit_consent() {
    for accept in [false, true] {
        let host = Fake::new();
        let wizard = host.wizard();
        wizard.ask(Ask::Open(Some(Item::Hub)));
        *host.learned.lock().unwrap() = Some(Learned::NoTrace(Model {
            link_product: None,
            ..Model::default()
        }));
        look(&wizard, Step::LearnTrace);
        assert!(!host.present().done.hub);
        wizard.ask(if accept { Ask::AcceptReplug } else { Ask::Skip });
        look(&wizard, Step::Code);
        assert_eq!(host.store.live.current().1.config.hub.replug_counts, accept);
        assert_eq!(host.present().done.hub, accept);
        assert_eq!(wizard.ask(Ask::Look).replug, accept);
        // Also when the wizard is opened again.
        assert_eq!(host.wizard().ask(Ask::Open(None)).replug, accept);
    }
}

#[test]
fn existing_settings_and_explicit_dismissal_suppress_automatic_setup() {
    let host = Fake::new();
    let wizard = host.wizard();
    assert!(wizard.needed());
    wizard.ask(Ask::Close);
    assert!(!host.wizard().needed());
    assert_eq!(
        fs::read(host.store.dir.join("setup-seen")).unwrap(),
        b"new dismissed\n"
    );
    assert_eq!(host.bytes(), [None, None, None]);

    let host = Fake::new();
    settings::apply_in(
        &host.store.dir,
        settings::Changes {
            tv_host: Some(TV),
            ..Default::default()
        },
    )
    .unwrap();
    assert!(!host.wizard().needed());

    let host = Fake::new();
    host.store
        .peer(PEER, &[8; 32], None, None, None)
        .unwrap()
        .commit();
    assert!(!host.wizard().needed());
}

#[test]
fn digits_survive_a_missing_window_and_only_reappear_in_code_replies() {
    let host = Fake::new();
    let wizard = host.wizard();
    assert!(wizard.ask(Ask::Open(Some(Item::Peer))).digits.is_none());
    until(|| wizard.ask(Ask::Look).digits.is_some());
    let view = wizard.ask(Ask::Look);
    let digits = view.digits.unwrap();
    assert!(!format!("{:?}", Ask::Join(digits.clone())).contains(&digits.0));
    assert!(!format!("{:?}", wizard.ask(Ask::Look)).contains(&digits.0));
    assert!(wizard.ask(Ask::GoJoin).digits.is_none());
    host.elapsed.store(16, SeqCst);
    assert_eq!(wizard.ask(Ask::Look).digits.as_ref(), Some(&digits));
    host.elapsed.store(601, SeqCst);
    let expired = wizard.ask(Ask::Look);
    assert!(expired.digits.is_none());
    assert_eq!(expired.trouble, Some(Trouble::DigitsOver));
    wizard.ask(Ask::NewDigits);
    until(|| host.offering.load(SeqCst) == 2 && wizard.ask(Ask::Look).digits.is_some());
    wizard.ask(Ask::Skip);
    assert!(wizard.ask(Ask::Look).digits.is_none());
}

#[test]
fn a_failed_link_receipt_restores_the_previous_files_and_never_publishes_the_draft() -> Result<()> {
    let host = Fake::new();
    host.store
        .peer(PEER, &[9; 32], Some(SYNC_HOST), None, None)?
        .commit();
    let before = host.bytes();
    let (revision, _) = host.store.live.current();
    let draft = host
        .store
        .peer(PEER, &[8; 32], None, None, Some(&Model::default()))?;
    let (_, current) = host.store.live.current();
    if current.clipboard_key != Some([9; 32])
        || current.config.clipboard.peer.as_deref() != Some(SYNC_HOST)
    {
        bail!("the live link changed before the receipt");
    }
    draft.undo()?;
    assert_eq!(host.bytes(), before);
    assert_eq!(host.store.live.current().0, revision);
    Ok(())
}

#[test]
fn a_tv_from_before_the_wizard_brings_its_working_hub() -> Result<()> {
    let host = Fake::new();
    crate::config::write_private(&host.store.dir.join("tv-pairing"), b"made-up")?;
    settings::apply_in(
        &host.store.dir,
        settings::Changes {
            tv_host: Some(TV),
            ..Default::default()
        },
    )?;
    host.store.live.reload_written(&host.store.dir);
    let known = || {
        let present = host.present();
        (present.done.hub, present.hub)
    };
    assert_eq!(known(), (true, Some(Model::default())));
    host.store.mark(false)?;
    assert_eq!(known(), (true, Some(Model::default())));
    host.store.mark(true)?;
    assert_eq!(known(), (true, Some(Model::default())));
    Ok(())
}

/// Held to the real answers, so that a picture cannot show a state that the
/// wizard never gives.
fn as_in_the_example(view: &View) {
    let example = View::example(view.step, view.joined, "Test screen", PEER);
    same_picture(view.clone(), example);
}

fn same_picture(mut view: View, mut example: View) {
    assert_eq!(view.digits.is_some(), example.digits.is_some());
    view.digits = None;
    example.digits = None;
    view.side = None;
    assert_eq!(view, example);
}

#[test]
fn the_examples_for_pictures_are_what_the_first_computer_shows() {
    let host = Fake::new();
    let wizard = host.wizard();
    let step = |step| as_in_the_example(&look(&wizard, step));
    step(Step::Welcome);
    host.block_prompt.store(true, SeqCst);
    find_tv(&wizard);
    step(Step::TvFound);
    wizard.ask(Ask::UseTv(0));
    step(Step::TvAllow);
    host.block_prompt.store(false, SeqCst);
    step(Step::Hdmi);
    wizard.ask(Ask::PickInput);
    step(Step::HdmiPick);
    wizard.ask(Ask::TryInput(1));
    until(|| wizard.ask(Ask::Look).seconds_left == 8);
    step(Step::HdmiTry);
    wizard.ask(Ask::SawIt);
    let learn = look(&wizard, Step::Learn);
    assert_eq!(learn.done, View::example(Step::Learn, false, "", "").done);
    let learned = |result| *host.learned.lock().unwrap() = Some(result);
    learned(Learned::Known(Model::default()));
    step(Step::Learned);
    wizard.ask(Ask::ShowDigits);
    until(|| wizard.ask(Ask::Look).digits.is_some());
    step(Step::Code);
    host.offer_taken.store(true, SeqCst);
    step(Step::Check);
}

#[test]
fn the_examples_for_pictures_are_what_the_second_computer_shows() {
    let host = Fake::new();
    let wizard = host.wizard();
    let step = |step| {
        let view = look(&wizard, step);
        assert_eq!(view.joined, step != Step::Join);
        as_in_the_example(&view);
    };
    wizard.ask(Ask::GoJoin);
    step(Step::Join);
    host.block_prompt.store(true, SeqCst);
    wizard.ask(Ask::Join(Digits("234567".into())));
    step(Step::TvAllow);
    host.block_prompt.store(false, SeqCst);
    step(Step::Hdmi);
    wizard.ask(Ask::PickInput);
    step(Step::HdmiPick);
    wizard.ask(Ask::TryInput(1));
    until(|| wizard.ask(Ask::Look).seconds_left == 8);
    step(Step::HdmiTry);
    wizard.ask(Ask::SawIt);
    step(Step::Check);
}

#[test]
fn the_tvs_own_name_is_there_when_the_wizard_opens_again() {
    let host = Fake::new();
    host.store
        .input(&found(), None, 2, &Fake::pairing())
        .unwrap();
    let name = |host: &Fake| host.present().target.unwrap().name;
    assert_eq!(name(&host), "Test screen");
    let unnamed = Target::new("192.0.2.22".into(), None);
    host.store
        .input(&unnamed, None, 2, &Fake::pairing())
        .unwrap();
    assert_eq!(name(&host), "LG TV");
    assert_eq!(host.store.live.current().1.config.tv.name, None);
}

#[test]
fn an_undone_link_forgets_the_address_too() {
    let host = Fake::new();
    let kept = crate::address::last_address(&host.store.dir, SYNC_HOST);
    let link = |address| {
        host.store
            .peer(PEER, &[8; 32], Some(SYNC_HOST), Some(address), None)
            .unwrap()
    };
    link(PEER_ADDRESS).undo().unwrap();
    assert!(!kept.exists());
    link(PEER_ADDRESS).commit();
    link(std::net::Ipv4Addr::new(192, 0, 2, 31)).undo().unwrap();
    assert_eq!(fs::read_to_string(kept).unwrap(), PEER_ADDRESS.to_string());
}

#[test]
fn linking_another_computer_keeps_the_first_unless_undone() {
    let host = Fake::new();
    let link = |name: &str, key: u8, peer| {
        host.store
            .peer(name, &[key; 32], Some(peer), None, None)
            .unwrap()
    };
    let keys = || {
        let links = crate::sharing::links(&host.store.live.current().1);
        links.iter().map(|link| link.key[0]).collect::<Vec<_>>()
    };
    link("Cedar", 1, "cedar.local").commit();
    link("PINE", 2, "pine.local").commit();
    assert_eq!(keys(), [2, 1]);
    link("Oak", 3, "oak.local").undo().unwrap();
    host.store.live.reload(&host.store.dir).unwrap();
    assert_eq!(keys(), [2, 1]);
    link("Cedar", 4, "cedar.local").commit();
    assert_eq!(keys(), [4, 2]);
    // The next start reads the same.
    let again = Live::open(&host.store.dir).unwrap();
    assert_eq!(crate::sharing::links(&again.current().1).len(), 2);
}

#[test]
fn a_tv_given_by_name_is_kept_with_the_address_it_answered_at() {
    let host = Fake::new();
    let kept = |name: &str| crate::address::last_address(&host.store.dir, name);
    let address = Some(IpAddr::from([192, 0, 2, 40]));
    let named = Target::new("test-tv.local".into(), None);
    host.store
        .input(&named, address, 2, &Fake::pairing())
        .unwrap();
    assert_eq!(
        fs::read_to_string(kept("test-tv.local")).unwrap(),
        "192.0.2.40"
    );
    host.store
        .input(&found(), address, 2, &Fake::pairing())
        .unwrap();
    assert!(!kept(TV).exists());
}
