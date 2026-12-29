use super::*;
use crate::config::MonitorConfig;
use crate::screen::Press;
use std::sync::mpsc::{self, Receiver};

const KEY: [u8; 32] = [7; 32];
pub(crate) const LIMIT: Duration = Duration::from_secs(3);

// What 0.3.2 did: no payload, its reply ignored, and only these messages.
mod old {
    use super::*;

    #[derive(Serialize, Deserialize, Debug)]
    pub(super) enum Message {
        Ping,
        Copied {
            image: bool,
            source: String,
            copied: u64,
            size: usize,
        },
        Kept(u64),
    }

    pub(super) struct Peer {
        pub(super) stream: TcpStream,
        pub(super) payload: Vec<u8>,
        noise: StatelessTransportState,
        sent: u64,
        received: u64,
    }

    impl Peer {
        pub(super) fn open(stream: TcpStream, first: bool) -> Self {
            let builder = Builder::new(NOISE.parse().unwrap()).psk(0, &KEY).unwrap();
            let mut noise = if first {
                builder.build_initiator().unwrap()
            } else {
                builder.build_responder().unwrap()
            };
            let mut buffer = [0; 256];
            let mut received = Vec::new();
            let stop = Stop::default();
            while !noise.is_handshake_finished() {
                if noise.is_my_turn() {
                    let n = noise.write_message(&[], &mut buffer).unwrap();
                    write_frame(&stream, &buffer[..n], &stop).unwrap();
                } else {
                    let frame = read_frame(&stream, HANDSHAKE, &stop).unwrap();
                    let n = noise.read_message(&frame, &mut buffer).unwrap();
                    received.extend_from_slice(&buffer[..n]);
                }
            }
            Self {
                stream,
                payload: received,
                noise: noise.into_stateless_transport_mode().unwrap(),
                sent: 0,
                received: 0,
            }
        }

        fn read(&mut self) -> Vec<u8> {
            let frame = read_frame(&self.stream, LIMIT, &Stop::default()).unwrap();
            let mut plain = vec![0; frame.len()];
            let n = self
                .noise
                .read_message(self.received, &frame, &mut plain)
                .unwrap();
            self.received += 1;
            plain.truncate(n);
            plain
        }

        pub(super) fn message(&mut self) -> Message {
            serde_json::from_slice(&self.read()).unwrap()
        }

        pub(super) fn entry(&mut self, text: &str) {
            let Message::Copied { copied, .. } = self.message() else {
                panic!("expected a clipboard entry");
            };
            assert_eq!(self.read(), text.as_bytes());
            self.send(Message::Kept(copied));
        }

        pub(super) fn send(&mut self, message: Message) {
            let plain = serde_json::to_vec(&message).unwrap();
            let mut sealed = vec![0; plain.len() + 16];
            let n = self
                .noise
                .write_message(self.sent, &plain, &mut sealed)
                .unwrap();
            self.sent += 1;
            write_frame(&self.stream, &sealed[..n], &Stop::default()).unwrap();
        }
    }
}

pub(crate) struct Computer {
    pub(crate) live: Arc<Live>,
    pub(crate) shared: Arc<Shared>,
    _dir: tempfile::TempDir,
}

impl Computer {
    pub(crate) fn new(wait: Duration) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let live = Arc::new(Live::with_asking_time(wait));
        let shared = Shared::with_live(History::open(dir.path(), 20).unwrap(), Some(live.clone()));
        Self {
            live,
            shared,
            _dir: dir,
        }
    }

    pub(crate) fn copy(&self, text: &str) {
        self.shared.history().add_text(text, "test").unwrap();
        self.shared.send();
    }

    pub(crate) fn has(&self, text: &str) -> bool {
        self.shared
            .history()
            .entries()
            .iter()
            .any(|entry| matches!(&entry.content, Content::Text(copied) if copied == text))
    }
}

pub(crate) struct Running {
    stop: Stop,
    worker: Option<thread::JoinHandle<()>>,
    linked: Receiver<()>,
}

impl Running {
    fn start(
        computer: &Computer,
        open: impl FnOnce(Stop, &Shared) -> Result<Link> + Send + 'static,
    ) -> Self {
        let stop = Stop::default();
        let (send, linked) = mpsc::channel();
        let worker = thread::spawn({
            let (shared, stop) = (computer.shared.clone(), stop.clone());
            move || {
                let link = open(stop, &shared).unwrap();
                link.run(&shared, &|notice| {
                    if matches!(notice, Notice::Linked) {
                        send.send(()).unwrap();
                    }
                });
            }
        });
        Self {
            stop,
            worker: Some(worker),
            linked,
        }
    }

    pub(crate) fn wait(&self) {
        self.linked.recv_timeout(LIMIT).unwrap();
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        self.stop.stop();
        self.worker.take().unwrap().join().unwrap();
    }
}

fn listener() -> TcpListener {
    TcpListener::bind("127.0.0.1:0").unwrap()
}

fn sockets() -> (TcpStream, TcpStream) {
    let listener = listener();
    let client = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
    (client, listener.accept().unwrap().0)
}

pub(crate) fn pair(a: &Computer, b: &Computer) -> [Running; 2] {
    let (client, server) = sockets();
    let a = Running::start(a, |stop, shared| {
        Link::open(client, &KEY, true, stop, shared.handshake())
    });
    let b = Running::start(b, |stop, shared| {
        Link::open(server, &KEY, false, stop, shared.handshake())
    });
    a.wait();
    b.wait();
    [a, b]
}

pub(crate) fn without_monitor_capability(a: &Computer, b: &Computer) -> [Running; 2] {
    let (client, server) = sockets();
    let a = Running::start(a, |stop, _| {
        Link::open(client, &KEY, true, stop, learning::CAPABILITY)
    });
    let b = Running::start(b, |stop, shared| {
        Link::open(server, &KEY, false, stop, shared.handshake())
    });
    a.wait();
    b.wait();
    [a, b]
}

pub(crate) fn wait(done: impl Fn() -> bool) {
    let deadline = Instant::now() + LIMIT;
    while !done() {
        assert!(Instant::now() < deadline, "condition never arrived");
        thread::sleep(Duration::from_millis(1));
    }
}

fn config() -> MonitorConfig {
    MonitorConfig {
        enabled: true,
        maker: "XYZ".into(),
        model: 1,
        serial: 1234,
        serial_text: None,
        name: None,
        input: 0x11,
    }
}

fn neither_sends_monitor_messages(computer: &Computer, peer: &mut old::Peer) {
    let press = Press::new(&computer.live, computer.live.pause_state().generation);
    let request = Request::new(&config(), 1);
    assert_eq!(
        computer.live.asking.ask(request, press),
        Some(Err("the other computer does not support monitor requests"))
    );
    computer.copy("old format");
    peer.entry("old format");
}

#[test]
fn a_released_peer_links_both_ways_and_is_sent_nothing_new() {
    for first in [true, false] {
        let computer = Computer::new(LIMIT);
        let (client, server) = sockets();
        let (ours, theirs) = if first {
            (client, server)
        } else {
            (server, client)
        };
        let running = Running::start(&computer, move |stop, shared| {
            Link::open(ours, &KEY, first, stop, shared.handshake())
        });
        let mut peer = old::Peer::open(theirs, !first);
        running.wait();
        assert_eq!(peer.payload, CAPABILITIES);
        let learning = computer.shared.pause_for_learning();
        computer.copy("copy during learning");
        peer.entry("copy during learning");
        drop(learning);
        neither_sends_monitor_messages(&computer, &mut peer);
    }
}

#[test]
fn both_sides_without_live_settings_exchange_empty_payloads() {
    let dir = tempfile::tempdir().unwrap();
    let shared = Shared::new(History::open(dir.path(), 5).unwrap());
    let (client, server) = sockets();
    thread::scope(|scope| {
        scope.spawn(|| {
            Link::open(client, &KEY, true, Stop::default(), shared.handshake())
                .unwrap()
                .run(&shared, &|_| {});
        });
        let mut peer = old::Peer::open(server, false);
        assert!(peer.payload.is_empty());
        shared.history().add_text("a legacy copy", "test").unwrap();
        shared.send();
        peer.entry("a legacy copy");
    });
}

#[test]
fn unknown_capabilities_are_ignored_and_known_ones_still_work() {
    let a = Computer::new(LIMIT);
    let b = Computer::new(LIMIT);
    let (client, server) = sockets();
    let a_link = Running::start(&a, |stop, _| {
        Link::open(
            client,
            &KEY,
            true,
            stop,
            b"hubclip:pause-following:1 hubclip:switch-monitor:1 hubclip:extra:1",
        )
    });
    let b_link = Running::start(&b, |stop, shared| {
        Link::open(server, &KEY, false, stop, shared.handshake())
    });
    a_link.wait();
    b_link.wait();
    assert!(a.live.asking.can_ask() && b.live.asking.can_ask());
    let _pause = a.shared.pause_for_learning();
    wait(|| b.live.pause_state().held);
    let press = Press::new(&b.live, b.live.pause_state().generation);
    assert!(!press.counts());
}

#[test]
fn unnegotiated_monitor_messages_break_the_link() {
    for message in [
        Message::SwitchMonitor(Request::new(&config(), 1)),
        Message::MonitorAnswer {
            number: 1,
            answer: Answer::AlreadyThere,
        },
    ] {
        let computer = Computer::new(LIMIT);
        let (client, server) = sockets();
        thread::scope(|scope| {
            let result = scope.spawn(|| {
                Link::open(
                    server,
                    &KEY,
                    false,
                    Stop::default(),
                    computer.shared.handshake(),
                )
                .unwrap()
                .run(&computer.shared, &|_| {})
            });
            let peer = Link::open(client, &KEY, true, Stop::default(), &[]).unwrap();
            peer.write(&Mutex::new(0), &message, &[]).unwrap();
            assert_eq!(
                result.join().unwrap().to_string(),
                "monitor requests were not negotiated"
            );
        });
    }
}

#[test]
fn the_other_computer_hears_once_that_the_hub_has_left() {
    use crate::detector::Side;
    let (a, b) = (Computer::new(LIMIT), Computer::new(LIMIT));
    let _links = pair(&a, &b);
    // Found away, or arriving, is no news.
    for side in [Side::Away, Side::Absent, Side::Here] {
        a.live.asking.report_side(side);
    }
    a.copy("before");
    wait(|| b.has("before"));
    assert!(b.live.asking.other_left().is_none());

    a.live.asking.report_side(Side::Absent);
    wait(|| b.live.asking.other_left().is_some());
    let first = b.live.asking.other_left();
    a.live.asking.report_side(Side::Away);
    a.copy("after");
    wait(|| b.has("after"));
    assert_eq!(b.live.asking.other_left(), first);
    assert!(a.live.asking.other_left().is_none());
}

#[test]
fn a_computer_that_does_not_know_hub_news_stays_linked_and_gets_none() {
    use crate::detector::Side;
    let (a, b) = (Computer::new(LIMIT), Computer::new(LIMIT));
    let (client, server) = sockets();
    let before = b"hubclip:pause-following:1 hubclip:switch-monitor:1 hubclip:clear:1";
    let _a = Running::start(&a, |stop, _| Link::open(client, &KEY, true, stop, before));
    let _b = Running::start(&b, |stop, shared| {
        Link::open(server, &KEY, false, stop, shared.handshake())
    });
    _a.wait();
    _b.wait();
    for computer in [&a, &b] {
        computer.live.asking.report_side(Side::Here);
        computer.live.asking.report_side(Side::Absent);
        computer.copy("still linked");
    }
    a.copy("from the old one");
    b.copy("from the new one");
    wait(|| b.has("from the old one") && a.has("from the new one"));
    assert!(a.live.asking.other_left().is_none() && b.live.asking.other_left().is_none());
}

#[test]
fn news_of_the_hub_wakes_the_watcher_at_once() {
    let live = Live::default();
    thread::scope(|scope| {
        let (ready, watching) = mpsc::channel();
        let live = &live;
        let watcher = scope.spawn(move || {
            let _woken = live.asking.watching();
            ready.send(()).unwrap();
            let since = Instant::now();
            while live.asking.other_left().is_none() && since.elapsed() < LIMIT {
                thread::park_timeout(LIMIT);
            }
            since.elapsed()
        });
        watching.recv().unwrap();
        live.asking.hub_left_other();
        assert!(watcher.join().unwrap() < Duration::from_secs(1));
    });
}
