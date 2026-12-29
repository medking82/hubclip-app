use super::*;
use crate::asking::{Answer, Incoming, Request};
use crate::monitor::{Ddc, Monitor};
use crate::sync::monitor_tests::{Computer, LIMIT, pair, wait, without_monitor_capability};
use anyhow::bail;
use std::num::NonZeroUsize;
use std::sync::atomic::{AtomicBool, AtomicU8};
use std::sync::{Arc, Mutex};

const A: u8 = 0x11;
const B: u8 = 0x12;

fn config(input: u8) -> MonitorConfig {
    MonitorConfig {
        enabled: true,
        maker: "XYZ".into(),
        model: input.into(),
        serial: 932_714,
        serial_text: Some("test-shared".into()),
        name: Some(format!("Screen on {input}")),
        input,
    }
}

fn next<T>(receive: &Receiver<T>) -> T {
    receive.recv_timeout(LIMIT).unwrap()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Access {
    Open(u8),
    Read(u8),
    Write(u8, u8),
}

struct Held {
    entered: mpsc::Sender<()>,
    release: Receiver<()>,
}

impl Held {
    fn block(self) {
        self.entered.send(()).unwrap();
        next(&self.release);
    }
}

#[derive(Default)]
struct Display {
    input: AtomicU8,
    silent_other: AtomicBool,
    hide_here: AtomicU8,
    fail_write: AtomicU8,
    panic_write: AtomicU8,
    read: Mutex<Option<(u8, Held)>>,
    write: Mutex<Option<(u8, Held)>>,
    access: Mutex<Vec<Access>>,
}

impl Display {
    fn new(input: u8, silent_other: bool) -> Arc<Self> {
        Arc::new(Self {
            input: input.into(),
            silent_other: silent_other.into(),
            ..Self::default()
        })
    }

    fn record(&self, access: Access) {
        self.access.lock().unwrap().push(access);
    }

    fn take_access(&self) -> Vec<Access> {
        std::mem::take(&mut *self.access.lock().unwrap())
    }

    fn hold(&self, input: u8, write: bool) -> (Receiver<()>, mpsc::Sender<()>) {
        let (entered, waiting) = mpsc::channel();
        let (resume, release) = mpsc::channel();
        let gate = if write { &self.write } else { &self.read };
        *gate.lock().unwrap() = Some((input, Held { entered, release }));
        (waiting, resume)
    }
}

struct Connection(u8, Arc<Display>);

fn held(gate: &Mutex<Option<(u8, Held)>>, input: u8) {
    let held = {
        let mut gate = gate.lock().unwrap();
        if gate.as_ref().is_some_and(|(side, _)| *side == input) {
            gate.take()
        } else {
            None
        }
    };
    if let Some((_, held)) = held {
        held.block();
    }
}

impl Ddc for Connection {
    fn read_input(&mut self) -> Result<u16> {
        let Self(here, display) = self;
        display.record(Access::Read(*here));
        held(&display.read, *here);
        let input = display.input.load(Ordering::Acquire);
        if (*here != input && display.silent_other.load(Ordering::Acquire))
            || (*here == input && display.hide_here.load(Ordering::Acquire) == *here)
        {
            bail!("no reply");
        }
        Ok(input.into())
    }

    fn write_input(&mut self, input: u8) -> Result<()> {
        let Self(here, display) = self;
        display.record(Access::Write(*here, input));
        held(&display.write, *here);
        assert_ne!(
            display.panic_write.load(Ordering::Acquire),
            *here,
            "simulated write panic"
        );
        if display.fail_write.load(Ordering::Acquire) == *here {
            bail!("simulated write failure");
        }
        if *here == display.input.load(Ordering::Acquire) {
            display.input.store(input, Ordering::Release);
        }
        Ok(())
    }

    fn capabilities(&mut self) -> Result<Vec<u8>> {
        panic!("following should only read input select")
    }
}

enum Command {
    Side(Side),
    Press,
}

struct Follower {
    commands: Option<mpsc::Sender<Command>>,
    applied: Receiver<()>,
    events: Receiver<Event>,
    worker: Option<thread::JoinHandle<()>>,
}

impl Follower {
    fn start(
        computer: &Computer,
        side: u8,
        configs: Vec<MonitorConfig>,
        display: &Arc<Display>,
    ) -> Self {
        Self::start_with_model(computer, side, configs, display, Model::default())
    }

    fn start_with_model(
        computer: &Computer,
        side: u8,
        configs: Vec<MonitorConfig>,
        display: &Arc<Display>,
        model: Model,
    ) -> Self {
        let live = computer.live.clone();
        let display = display.clone();
        let (send, commands) = mpsc::channel();
        let (applied, done) = mpsc::channel();
        let (report, events) = mpsc::channel();
        let worker = thread::spawn(move || {
            let open = |config: &MonitorConfig, _: Press<'_>| -> Result<Option<Box<dyn Screen>>> {
                display.record(Access::Open(side));
                let monitor = Monitor::new(Connection(side, display.clone()), config.input)
                    .with_read_back(Duration::ZERO, NonZeroUsize::MIN);
                Ok(Some(Box::new(monitor)))
            };
            dispatch(
                &model,
                &live,
                &Stop::default(),
                &|event| {
                    let _ = report.send(event);
                },
                &Screens {
                    tv: None,
                    monitors: &configs,
                    open_monitor: Some(&open),
                },
                |report, pressed| {
                    let _ = applied.send(());
                    for command in commands {
                        match command {
                            Command::Side(side) => report(Event::Side(side)),
                            Command::Press => pressed(
                                Instant::now(),
                                Duration::ZERO,
                                live.pause_state().generation,
                            ),
                        }
                        let _ = applied.send(());
                    }
                    Ok(())
                },
            )
            .unwrap()
            .unwrap();
        });
        next(&done);
        Self {
            commands: Some(send),
            applied: done,
            events,
            worker: Some(worker),
        }
    }

    fn apply(&self, command: Command) {
        self.commands.as_ref().unwrap().send(command).unwrap();
        next(&self.applied);
    }

    fn side(&self, side: Side) {
        self.apply(Command::Side(side));
        assert!(matches!(next(&self.events), Event::Side(seen) if seen == side));
    }

    fn press(&self) {
        self.apply(Command::Press);
    }

    fn note(&self) -> String {
        match next(&self.events) {
            Event::Note(note) => note,
            event => panic!("expected a monitor note, got {event:?}"),
        }
    }

    fn stop(&mut self) {
        self.commands.take();
        if let Some(worker) = self.worker.take() {
            worker.join().unwrap();
        }
    }
}

impl Drop for Follower {
    fn drop(&mut self) {
        self.stop();
    }
}

fn ask(computer: &Computer, config: &MonitorConfig, count: usize) -> Answer {
    let press = Press::new(&computer.live, computer.live.pause_state().generation);
    computer
        .live
        .asking
        .ask(Request::new(config, count), press)
        .unwrap()
        .unwrap()
}

fn hold_requests(computer: &Computer) -> (crate::asking::Following<'_>, Receiver<Incoming>) {
    let (send, receive) = mpsc::channel();
    let following = computer
        .live
        .asking
        .following(Some(Arc::new(move |_, request| {
            let _ = send.send(request);
        })));
    (following, receive)
}

#[test]
fn two_computers_take_turns_and_remember_the_working_way_until_settings_change() {
    let (a, b) = (Computer::new(LIMIT), Computer::new(LIMIT));
    let display = Display::new(B, false);
    let mut first = Follower::start(&a, A, vec![config(A)], &display);
    let second = Follower::start(&b, B, vec![config(B)], &display);
    let _links = pair(&a, &b);
    for round in 0..2 {
        for (gaining, losing, here, away) in [(&first, &second, A, B), (&second, &first, B, A)] {
            gaining.side(Side::Here);
            losing.side(Side::Away);
            gaining.press();
            assert!(gaining.note().contains("switched by the other computer"));
            assert_eq!(display.input.load(Ordering::Acquire), here);
            let access = display.take_access();
            if round == 0 {
                assert_eq!(access[0], Access::Open(here));
                assert!(access.contains(&Access::Write(here, here)));
            } else {
                assert_eq!(access[0], Access::Open(away));
                assert!(!access.contains(&Access::Open(here)));
            }
            assert!(access.contains(&Access::Write(away, here)));
        }
    }
    first.stop();
    let changed = MonitorConfig {
        name: Some("Another test name".into()),
        ..config(A)
    };
    let first = Follower::start(&a, A, vec![changed], &display);
    first.side(Side::Here);
    second.side(Side::Away);
    first.press();
    assert!(first.note().contains("switched by the other computer"));
    assert_eq!(display.take_access()[0], Access::Open(A));
}

#[test]
fn the_asked_computer_refuses_each_unsafe_request() {
    let (a, b) = (Computer::new(LIMIT), Computer::new(LIMIT));
    let display = Display::new(B, false);
    let _links = pair(&a, &b);
    let asking = config(A);
    assert_eq!(
        ask(&a, &asking, 1),
        Answer::refused("no enabled monitor is following")
    );

    let mut second = Follower::start(&b, B, vec![config(B)], &display);
    assert_eq!(
        ask(&a, &asking, 1),
        Answer::refused("the hub side is unknown")
    );
    second.side(Side::Here);
    assert_eq!(ask(&a, &asking, 1), Answer::refused("the hub is here"));
    second.side(Side::Away);
    let pause = b.live.pause();
    assert_eq!(ask(&a, &asking, 1), Answer::refused("following is paused"));
    drop(pause);
    assert_eq!(
        ask(&a, &config(B), 1),
        Answer::refused("that input is used by this computer")
    );
    for different in [
        MonitorConfig {
            maker: "ABC".into(),
            ..asking.clone()
        },
        MonitorConfig {
            serial: 78,
            ..asking.clone()
        },
        MonitorConfig {
            serial_text: Some("different".into()),
            ..asking.clone()
        },
    ] {
        assert_eq!(
            ask(&a, &different, 1),
            Answer::refused("no enabled monitor matches")
        );
    }
    second.stop();

    let second = Follower::start(&b, B, vec![config(B), config(B)], &display);
    second.side(Side::Away);
    assert_eq!(
        ask(&a, &asking, 1),
        Answer::refused("more than one enabled monitor matches")
    );
    assert!(display.take_access().is_empty());
}

#[test]
fn an_absent_hub_allows_requests_with_or_without_a_link_device() {
    for has_link in [false, true] {
        let (a, b) = (Computer::new(LIMIT), Computer::new(LIMIT));
        let display = Display::new(B, false);
        let mut model = Model::default();
        if !has_link {
            model.link_product = None;
            model.replug_counts = true;
        }
        let second = Follower::start_with_model(&b, B, vec![config(B)], &display, model);
        let _links = pair(&a, &b);
        second.side(Side::Here);
        second.side(Side::Absent);
        assert_eq!(ask(&a, &config(A), 1), Answer::Switched);
        assert_eq!(display.input.load(Ordering::Acquire), A);
    }
}

#[test]
fn read_back_survives_a_late_link_device_but_not_the_hub_returning() {
    for (sides, answer) in [
        (&[Side::Away][..], Answer::Switched),
        (&[Side::Here][..], Answer::refused("the hub is here")),
        (
            &[Side::Here, Side::Away][..],
            Answer::refused("the hub returned"),
        ),
    ] {
        let (a, b) = (Computer::new(LIMIT), Computer::new(LIMIT));
        let display = Display::new(B, false);
        let (writing, write) = display.hold(B, true);
        let second = Follower::start(&b, B, vec![config(B)], &display);
        let _links = pair(&a, &b);
        second.side(Side::Absent);
        thread::scope(|scope| {
            let result = scope.spawn(|| ask(&a, &config(A), 1));
            next(&writing);
            let (reading_back, read_back) = display.hold(B, false);
            write.send(()).unwrap();
            next(&reading_back);
            for &side in sides {
                second.side(side);
            }
            read_back.send(()).unwrap();
            assert_eq!(result.join().unwrap(), answer);
        });
    }
}

#[test]
fn monitors_without_usable_serials_match_only_one_on_each_computer() {
    let (a, b) = (Computer::new(LIMIT), Computer::new(LIMIT));
    let display = Display::new(B, false);
    let no_serial = |input, serial, serial_text: &str| MonitorConfig {
        serial,
        serial_text: Some(serial_text.into()),
        ..config(input)
    };
    let _links = pair(&a, &b);
    let mut second = Follower::start(&b, B, vec![no_serial(B, 1, "ZZZ")], &display);
    second.side(Side::Away);
    for (number, text) in [
        (0, ""),
        (1, "Q"),
        (0x01010101, "1111"),
        (0xFFFFFFFF, "AAAA"),
    ] {
        let input = no_serial(A, number, text);
        assert_eq!(
            ask(&a, &input, 2),
            Answer::refused("no enabled monitor matches")
        );
        let answer = ask(&a, &input, 1);
        assert!(matches!(answer, Answer::Switched | Answer::AlreadyThere));
    }
    second.stop();
    let second = Follower::start(
        &b,
        B,
        vec![no_serial(B, 0, ""), no_serial(B, 1, "ZZ")],
        &display,
    );
    second.side(Side::Away);
    assert_eq!(
        ask(&a, &no_serial(A, 0, ""), 1),
        Answer::refused("no enabled monitor matches")
    );
}

#[test]
fn an_unconfirmed_remote_switch_is_checked_here_once_without_writing() {
    for succeeds in [true, false] {
        let (a, b) = (Computer::new(LIMIT), Computer::new(LIMIT));
        let display = Display::new(B, true);
        if !succeeds {
            display.hide_here.store(A, Ordering::Release);
        }
        let first = Follower::start(&a, A, vec![config(A)], &display);
        let second = Follower::start(&b, B, vec![config(B)], &display);
        let _links = pair(&a, &b);
        first.side(Side::Here);
        second.side(Side::Away);
        first.press();
        let note = first.note();
        assert!(
            note.contains(if succeeds {
                "switched by the other computer"
            } else {
                "sent the switch but it was not confirmed"
            }),
            "{note}"
        );
        assert_eq!(
            &display.take_access()[6..],
            [
                Access::Open(B),
                Access::Read(B),
                Access::Write(B, A),
                Access::Read(B),
                Access::Open(A),
                Access::Read(A),
            ]
        );
    }
}

#[test]
fn an_unlinked_peer_and_a_peer_that_never_answers_are_reported() {
    let (a, b) = (
        Computer::new(Duration::from_millis(120)),
        Computer::new(LIMIT),
    );
    let display = Display::new(B, true);
    let first = Follower::start(&a, A, vec![config(A)], &display);
    first.side(Side::Here);
    first.press();
    assert!(first.note().contains("not linked"));
    let (_hold, requests) = hold_requests(&b);
    let _links = pair(&a, &b);
    first.press();
    next(&requests);
    assert!(first.note().contains("did not answer in time"));
}

#[test]
fn a_peer_without_monitor_requests_is_reported_in_the_note() {
    let (a, b) = (Computer::new(LIMIT), Computer::new(LIMIT));
    let display = Display::new(B, true);
    let first = Follower::start(&a, A, vec![config(A)], &display);
    first.side(Side::Here);
    let _links = without_monitor_capability(&a, &b);
    first.press();
    assert!(first.note().contains("does not support monitor requests"));
}

#[test]
fn ending_an_old_link_leaves_a_newer_one_in_place() {
    let (a, b) = (Computer::new(LIMIT), Computer::new(LIMIT));
    let first = pair(&a, &b);
    let _new = pair(&a, &b);
    drop(first);
    assert_eq!(
        ask(&a, &config(A), 1),
        Answer::refused("no enabled monitor is following")
    );
}

#[test]
fn a_lost_link_wakes_a_waiting_press_before_its_deadline() {
    let (a, b) = (Computer::new(Duration::from_secs(30)), Computer::new(LIMIT));
    let display = Display::new(B, true);
    let first = Follower::start(&a, A, vec![config(A)], &display);
    first.side(Side::Here);
    let (_hold, requests) = hold_requests(&b);
    let links = pair(&a, &b);
    first.press();
    next(&requests);
    drop(links);
    assert!(first.note().contains("the link ended"));
}

#[test]
fn moving_the_hub_on_cancels_the_wait_and_the_queued_write() {
    let (a, b) = (Computer::new(LIMIT), Computer::new(LIMIT));
    let display = Display::new(B, true);
    let (entered, release) = display.hold(B, false);
    let mut first = Follower::start(&a, A, vec![config(A)], &display);
    let mut second = Follower::start(&b, B, vec![config(B)], &display);
    let _links = pair(&a, &b);
    first.side(Side::Here);
    second.side(Side::Away);
    first.press();
    next(&entered);
    first.side(Side::Away);
    second.side(Side::Here);
    release.send(()).unwrap();
    first.stop();
    second.stop();
    assert!(first.events.try_recv().is_err());
    assert!(
        !display
            .take_access()
            .iter()
            .any(|event| matches!(event, Access::Write(..)))
    );
}

#[test]
fn late_unknown_and_repeated_answers_cannot_complete_the_next_request() {
    let (a, b) = (
        Computer::new(Duration::from_millis(180)),
        Computer::new(LIMIT),
    );
    let display = Display::new(B, true);
    let first = Follower::start(
        &a,
        A,
        vec![MonitorConfig {
            serial: 2,
            ..config(A)
        }],
        &display,
    );
    first.side(Side::Here);
    let (_hold, requests) = hold_requests(&b);
    let _links = pair(&a, &b);

    first.press();
    let old = next(&requests);
    assert!(first.note().contains("did not answer in time"));
    b.live
        .asking
        .reply(old.link, old.request.number, Answer::Switched);
    first.press();
    let current = next(&requests);
    b.live
        .asking
        .reply(old.link, old.request.number, Answer::Switched);
    b.live
        .asking
        .reply(current.link, u64::MAX, Answer::Switched);
    b.live.asking.reply(
        current.link,
        current.request.number,
        Answer::Failed(format!("bad\n\t\x1B input 0x12 {}", "x".repeat(200))),
    );
    b.live
        .asking
        .reply(current.link, current.request.number, Answer::Switched);
    let note = first.note();
    let reason = format!("bad input 0x12 {}", "x".repeat(105));
    assert!(note.contains(&format!("failed: {reason},")));
    assert!(!note.chars().any(char::is_control));
    assert!(first.events.try_recv().is_err());
}

#[test]
fn monitor_failure_notes_and_answers_leave_out_both_serial_fields() {
    let (a, b) = (Computer::new(LIMIT), Computer::new(LIMIT));
    let display = Display::new(B, true);
    display.fail_write.store(B, Ordering::Release);
    let first = Follower::start(&a, A, vec![config(A)], &display);
    let second = Follower::start(&b, B, vec![config(B)], &display);
    let _links = pair(&a, &b);
    first.side(Side::Here);
    second.side(Side::Away);

    first.press();
    let note = first.note();
    assert!(note.contains("could not switch: no reply; the other computer failed"));
    let Answer::Failed(reason) = ask(&a, &config(A), 1) else {
        panic!("expected a failed switch");
    };
    assert_eq!(reason, "the monitor write failed");
    for text in [note, reason] {
        assert!(!text.contains("932714"));
        assert!(!text.to_ascii_lowercase().contains("000e3b6a"));
        assert!(!text.contains("test-shared"));
    }
}

#[test]
fn a_hung_monitor_leaves_clipboard_and_reconnection_running_and_cannot_write_after_expiry() {
    let (a, b) = (
        Computer::new(Duration::from_millis(350)),
        Computer::new(Duration::from_millis(100)),
    );
    let display = Display::new(B, true);
    let first = Follower::start(&a, A, vec![config(A)], &display);
    let mut second = Follower::start(&b, B, vec![config(B)], &display);
    first.side(Side::Here);
    second.side(Side::Away);

    let mut links = pair(&a, &b);
    for reconnect in [false, true] {
        let (entered, release) = display.hold(B, false);
        first.press();
        next(&entered);
        assert!(first.note().contains("did not answer in time"));
        let from_a = format!("copy from A {reconnect}");
        let from_b = format!("copy from B {reconnect}");
        a.copy(&from_a);
        wait(|| b.has(&from_a));
        b.copy(&from_b);
        wait(|| a.has(&from_b));

        if reconnect {
            drop(links);
            links = pair(&a, &b);
            a.copy("after reconnect");
            wait(|| b.has("after reconnect"));
        }

        release.send(()).unwrap();
        // The worker has to finish the hung request before it can accept this one.
        assert_eq!(ask(&a, &config(A), 1), Answer::Unconfirmed);
        assert_eq!(
            display
                .take_access()
                .iter()
                .filter(|event| matches!(event, Access::Write(..)))
                .count(),
            1
        );
        display.input.store(B, Ordering::Release);
    }
    second.stop();
}

#[test]
fn a_request_that_expires_during_a_read_is_refused_before_writing() {
    let time = Duration::from_millis(20);
    let (a, b) = (Computer::new(LIMIT), Computer::new(time));
    let display = Display::new(B, false);
    let (entered, release) = display.hold(B, false);
    let second = Follower::start(&b, B, vec![config(B)], &display);
    second.side(Side::Away);
    let _links = pair(&a, &b);
    thread::scope(|scope| {
        let result = scope.spawn(|| ask(&a, &config(A), 1));
        next(&entered);
        thread::sleep(time);
        release.send(()).unwrap();
        assert_eq!(
            result.join().unwrap(),
            Answer::refused("the request expired")
        );
    });
    assert_eq!(display.take_access(), [Access::Open(B), Access::Read(B)]);
}

#[test]
fn a_newer_request_refuses_the_one_waiting_in_the_monitor() {
    let (a, b) = (Computer::new(LIMIT), Computer::new(LIMIT));
    let display = Display::new(B, false);
    let (entered, release) = display.hold(B, false);
    let second = Follower::start(&b, B, vec![config(B)], &display);
    second.side(Side::Away);
    let _links = pair(&a, &b);
    let (answered, answer) = mpsc::channel();
    thread::scope(|scope| {
        scope.spawn(|| answered.send(ask(&a, &config(A), 1)).unwrap());
        next(&entered);
        let newer = scope.spawn(|| ask(&a, &config(A), 1));
        assert_eq!(
            next(&answer),
            Answer::refused("a newer request replaced this one")
        );
        release.send(()).unwrap();
        assert_eq!(newer.join().unwrap(), Answer::Switched);
    });
    assert_eq!(
        display
            .take_access()
            .iter()
            .filter(|event| matches!(event, Access::Write(..)))
            .count(),
        1
    );
}

#[test]
fn the_asked_worker_retries_reads_but_never_retries_a_write_or_a_panic() {
    let (a, b) = (Computer::new(LIMIT), Computer::new(LIMIT));
    let display = Display::new(B, false);
    let second = Follower::start(&b, B, vec![config(B)], &display);
    second.side(Side::Away);
    let _links = pair(&a, &b);

    display.hide_here.store(B, Ordering::Release);
    assert_eq!(
        ask(&a, &config(A), 1),
        Answer::Failed("could not open or read the monitor".into())
    );
    assert_eq!(
        display.take_access(),
        [Access::Open(B), Access::Read(B)].repeat(3)
    );
    display.hide_here.store(0, Ordering::Release);

    let one_write = || [Access::Open(B), Access::Read(B), Access::Write(B, A)];
    display.fail_write.store(B, Ordering::Release);
    assert_eq!(
        ask(&a, &config(A), 1),
        Answer::Failed("the monitor write failed".into())
    );
    assert_eq!(display.take_access(), one_write());
    display.fail_write.store(0, Ordering::Release);

    display.panic_write.store(B, Ordering::Release);
    assert_eq!(
        ask(&a, &config(A), 1),
        Answer::Failed("the monitor worker crashed".into())
    );
    assert_eq!(display.take_access(), one_write());
    display.panic_write.store(0, Ordering::Release);

    assert_eq!(ask(&a, &config(A), 1), Answer::Switched);
}

#[test]
fn silence_after_a_local_write_asks_once_without_repeating_the_local_write() {
    let (a, b) = (Computer::new(LIMIT), Computer::new(LIMIT));
    let display = Display::new(B, false);
    display.hide_here.store(A, Ordering::Release);
    let first = Follower::start(&a, A, vec![config(A)], &display);
    first.side(Side::Here);
    let (following, requests) = hold_requests(&b);
    let _links = pair(&a, &b);
    // The first read sees B. Let a local write succeed for this one press.
    let (entered, release) = display.hold(A, true);
    first.press();
    next(&entered);
    display.input.store(A, Ordering::Release);
    release.send(()).unwrap();
    let incoming = next(&requests);
    b.live
        .asking
        .reply(incoming.link, incoming.request.number, Answer::AlreadyThere);
    assert!(first.note().contains("already on this input"));
    assert_eq!(
        display.take_access(),
        [
            Access::Open(A),
            Access::Read(A),
            Access::Write(A, A),
            Access::Read(A),
        ]
    );
    assert!(requests.try_recv().is_err());
    drop(following);
}

#[test]
fn a_pause_on_the_asked_computer_waits_for_a_write_already_under_way() {
    let (a, b) = (Computer::new(LIMIT), Computer::new(LIMIT));
    let display = Display::new(B, false);
    let (entered, release) = display.hold(B, true);
    let second = Follower::start(&b, B, vec![config(B)], &display);
    second.side(Side::Away);
    let _links = pair(&a, &b);
    let (paused, guard) = mpsc::channel();
    thread::scope(|scope| {
        let request = scope.spawn(|| ask(&a, &config(A), 1));
        next(&entered);
        scope.spawn(|| paused.send(b.live.pause()).unwrap());
        wait(|| b.live.pause_state().held);
        assert!(guard.try_recv().is_err());
        release.send(()).unwrap();
        let _pause = next(&guard);
        assert_eq!(
            request.join().unwrap(),
            Answer::refused("following was paused")
        );
        assert_eq!(
            ask(&a, &config(A), 1),
            Answer::refused("following is paused")
        );
    });
}
