use super::*;
use std::net::Shutdown;

const KEY: [u8; 32] = [7; 32];
const SECOND: Duration = Duration::from_secs(1);

fn sockets() -> (TcpStream, TcpStream) {
    let port = TcpListener::bind("127.0.0.1:0").unwrap();
    let client = TcpStream::connect(port.local_addr().unwrap()).unwrap();
    (client, port.accept().unwrap().0)
}

struct ServiceLink {
    live: Arc<Live>,
    shared: Arc<Shared>,
    stop: Stop,
    worker: Option<thread::JoinHandle<()>>,
    _dir: tempfile::TempDir,
}

impl ServiceLink {
    fn start(stream: TcpStream, first: bool) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let live = Arc::new(Live::default());
        let shared = Shared::with_live(History::open(dir.path(), 5).unwrap(), Some(live.clone()));
        let stop = Stop::default();
        let worker = thread::spawn({
            let (shared, stop) = (shared.clone(), stop.child());
            move || {
                if let Ok(link) = Link::open(stream, &KEY, first, stop, shared.handshake()) {
                    link.run(&shared, &|_| {});
                }
            }
        });
        Self {
            live,
            shared,
            stop,
            worker: Some(worker),
            _dir: dir,
        }
    }

    fn paused(&self) -> bool {
        self.live.pause_state().held
    }

    fn copy(&self, text: &str) {
        self.shared.history().add_text(text, "A").unwrap();
        self.shared.send();
    }
}

impl Drop for ServiceLink {
    fn drop(&mut self) {
        self.stop.stop();
        self.worker.take().unwrap().join().unwrap();
    }
}

fn wait(reason: &str, done: impl Fn() -> bool) {
    let limit = Instant::now() + Duration::from_secs(5);
    while !done() {
        assert!(Instant::now() < limit, "{reason}");
        thread::sleep(Duration::from_millis(5));
    }
}

struct Peer {
    link: Link,
    sent: Mutex<u64>,
    received: u64,
}

impl Peer {
    fn open(stream: TcpStream, first: bool, payload: &[u8]) -> Self {
        Self {
            link: Link::open(stream, &KEY, first, Stop::default(), payload).unwrap(),
            sent: Mutex::new(0),
            received: 0,
        }
    }

    fn send(&self, msg: Message) {
        self.link.write(&self.sent, &msg, &[]).unwrap();
    }

    fn entry(&mut self, expected: &str) {
        let Message::Copied { copied, .. } = self.message(SECOND * 5) else {
            panic!("the next message should be a clipboard entry");
        };
        assert_eq!(self.read(SECOND), expected.as_bytes());
        self.send(Message::Kept(copied));
    }

    fn message(&mut self, timeout: Duration) -> Message {
        serde_json::from_slice(&self.read(timeout)).unwrap()
    }

    fn read(&mut self, timeout: Duration) -> Vec<u8> {
        let frame = read_frame(&self.link.stream, timeout, &self.link.stop).unwrap();
        let mut plain = vec![0; frame.len()];
        let n = self
            .link
            .noise
            .read_message(self.received, &frame, &mut plain)
            .unwrap();
        self.received += 1;
        plain.truncate(n);
        plain
    }
}

#[test]
fn both_computers_stay_paused_until_the_last_learning_guard_ends() {
    let (client, server) = sockets();
    let a = ServiceLink::start(client, true);
    let b = ServiceLink::start(server, false);
    let first = a.shared.pause_for_learning();
    let second = a.shared.pause_for_learning();
    wait("the peer was not paused", || b.paused());
    assert!(a.paused());

    let before = a.live.pause_state().generation;
    let reverse = b.shared.pause_for_learning();
    wait("the reverse pause did not arrive", || {
        a.live.pause_state().generation != before
    });
    drop(first);
    a.copy("still copying");
    wait("the entry did not arrive while paused", || {
        !b.shared.history().entries().is_empty()
    });
    assert!(a.paused() && b.paused());

    let before = b.live.pause_state().generation;
    drop(second);
    wait("the remote guard was not released", || {
        b.live.pause_state().generation != before
    });
    assert!(a.paused() && b.paused());
    drop(reverse);
    wait("following did not resume on both computers", || {
        !a.paused() && !b.paused()
    });
}

#[test]
fn an_empty_handshake_still_allows_entries_and_never_gets_a_pause_message() {
    for first in [true, false] {
        let (client, server) = sockets();
        let (ours, theirs) = if first {
            (client, server)
        } else {
            (server, client)
        };
        let service = ServiceLink::start(ours, first);
        let guard = service.shared.pause_for_learning();
        let mut old = Peer::open(theirs, !first, &[]);
        service.copy("during learning");
        old.entry("during learning");
        drop(guard);
        service.copy("after learning");
        old.entry("after learning");
        wait("the old peer did not confirm the copy", || {
            let history = service.shared.history();
            history.synced(&links::id(&KEY)) == history.entries()[0].copied
        });
    }
}

#[test]
fn a_held_guard_sends_renewals_and_releases_the_peer() {
    let (client, server) = sockets();
    let service = ServiceLink::start(client, true);
    let guard = service.shared.pause_for_learning();
    let mut peer = Peer::open(server, false, learning::CAPABILITY);
    assert!(matches!(
        peer.message(SECOND * 5),
        Message::PauseFollowing(60)
    ));
    assert!(matches!(
        peer.message(SECOND * 15),
        Message::PauseFollowing(60)
    ));
    drop(guard);
    assert!(matches!(
        peer.message(SECOND * 5),
        Message::PauseFollowing(0)
    ));
}

#[test]
fn a_renewal_extends_the_pause_and_it_expires_during_an_unfinished_frame() {
    let (client, server) = sockets();
    let service = ServiceLink::start(server, false);
    let peer = Peer::open(client, true, learning::CAPABILITY);
    peer.send(Message::PauseFollowing(1));
    wait("the pause did not start", || service.paused());
    peer.send(Message::PauseFollowing(2));

    // The frame that follows never finishes, but the pause must still expire.
    socket_io::write(&peer.link.stream, &[0], SECOND, &peer.link.stop).unwrap();
    thread::sleep(Duration::from_millis(1250));
    assert!(service.paused(), "the pause ended at its original deadline");
    wait("the renewed pause did not expire", || !service.paused());
}

#[test]
fn a_link_break_leaves_an_independent_pause_in_place() {
    let (client, server) = sockets();
    let service = ServiceLink::start(server, false);
    let peer = Peer::open(client, true, learning::CAPABILITY);
    peer.send(Message::PauseFollowing(60));
    wait("the peer did not pause us", || service.paused());
    let local = service.live.pause();
    let before = service.live.pause_state().generation;
    peer.link.stream.shutdown(Shutdown::Both).unwrap();
    wait("the peer's pause did not end", || {
        service.live.pause_state().generation != before
    });
    assert!(service.paused());
    drop(local);
    assert!(!service.paused());
}

#[test]
fn stopping_the_service_ends_the_pause() {
    let (client, server) = sockets();
    let service = ServiceLink::start(server, false);
    let peer = Peer::open(client, true, learning::CAPABILITY);
    peer.send(Message::PauseFollowing(60));
    wait("the peer did not pause us", || service.paused());
    let live = service.live.clone();
    drop(service);
    assert!(!live.pause_state().held);
}
