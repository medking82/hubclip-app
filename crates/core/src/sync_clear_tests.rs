use super::*;
use crate::config::Config;
use std::sync::mpsc::{Receiver, channel};

const KEY: [u8; 32] = [7; 32];
const LIMIT: Duration = Duration::from_secs(5);

struct Computer {
    shared: Arc<Shared>,
    _dir: tempfile::TempDir,
}

impl Computer {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let history = History::open(dir.path(), 20).unwrap();
        let live = Arc::new(Live::new(Config::default(), Some(KEY)));
        Self {
            shared: Shared::with_live(history, Some(live)),
            _dir: dir,
        }
    }

    fn copy(&self, text: &str) {
        self.shared.history().add_text(text, "test").unwrap();
        self.shared.send();
    }

    fn pin_newest(&self) {
        let mut history = self.shared.history();
        let id = history.entries()[0].id.clone();
        history.set_pinned(&id, true).unwrap();
    }

    fn texts(&self) -> Vec<String> {
        let history = self.shared.history();
        let text = |e: &Entry| match &e.content {
            Content::Text(text) => text.clone(),
            Content::Image { .. } => "image".into(),
        };
        history.entries().iter().map(text).collect()
    }

    fn has(&self, wanted: &[&str]) {
        let start = Instant::now();
        while self.texts() != wanted {
            assert!(
                start.elapsed() < LIMIT,
                "{:?} is not {wanted:?}",
                self.texts()
            );
            thread::sleep(Duration::from_millis(5));
        }
    }
}

/// Links the two while `test` runs. Gives it what the second one is told.
fn linked(a: &Computer, b: &Computer, b_can: &[u8], test: impl FnOnce(&Receiver<bool>)) {
    let port = TcpListener::bind("127.0.0.1:0").unwrap();
    let client = TcpStream::connect(port.local_addr().unwrap()).unwrap();
    let server = port.accept().unwrap().0;
    let (tx, rx) = channel();
    let stop = Stop::default();
    thread::scope(|scope| {
        let ends = stop.child();
        scope.spawn(|| {
            Link::open(client, &KEY, true, ends, a.shared.handshake())
                .unwrap()
                .run(&a.shared, &|_| {})
        });
        let ends = stop.child();
        scope.spawn(move || {
            Link::open(server, &KEY, false, ends, b_can)
                .unwrap()
                .run(&b.shared, &|notice| {
                    if let Notice::Cleared { all } = notice {
                        let _ = tx.send(all);
                    }
                })
        });
        let done = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| test(&rx)));
        stop.stop();
        if let Err(e) = done {
            std::panic::resume_unwind(e);
        }
    });
}

#[test]
fn clearing_reaches_the_other_computer_and_leaves_what_each_pinned() {
    let (a, b) = (Computer::new(), Computer::new());
    linked(&a, &b, CAPABILITIES, |told| {
        a.copy("address");
        b.has(&["address"]);
        b.pin_newest();
        a.copy("password");
        b.has(&["password", "address"]);
        a.shared.clear().unwrap();
        assert!(told.recv_timeout(LIMIT).unwrap());
        assert!(a.texts().is_empty());
        b.has(&["address"]);
        // Both go on as before.
        a.copy("from a");
        b.has(&["from a", "address"]);
        b.copy("from b");
        a.has(&["from b", "from a"]);
        assert_eq!(a.shared.history().owed(&links::id(&KEY)), None);
    });
}

#[test]
fn clearing_while_apart_arrives_later_and_spares_newer_copies() {
    let (a, b) = (Computer::new(), Computer::new());
    linked(&a, &b, CAPABILITIES, |_| {
        a.copy("password");
        b.has(&["password"]);
    });
    b.copy("copied before");
    thread::sleep(Duration::from_millis(5));
    a.shared.clear().unwrap();
    assert!(a.shared.history().owed(&links::id(&KEY)).is_some());
    thread::sleep(Duration::from_millis(5));
    b.copy("copied after");
    linked(&a, &b, CAPABILITIES, |told| {
        assert!(!told.recv_timeout(LIMIT).unwrap());
        b.has(&["copied after"]);
        a.has(&["copied after"]);
        // Once is enough.
        assert!(told.recv_timeout(Duration::from_millis(100)).is_err());
    });
    assert_eq!(a.shared.history().owed(&links::id(&KEY)), None);
}

#[test]
fn an_older_version_stays_linked_and_forgets_once_updated() {
    let (a, b) = (Computer::new(), Computer::new());
    let older = b"hubclip:pause-following:1 hubclip:switch-monitor:1";
    linked(&a, &b, older, |_| {
        a.copy("password");
        b.has(&["password"]);
        a.shared.clear().unwrap();
        a.copy("later");
        b.has(&["later", "password"]);
        assert!(a.shared.history().owed(&links::id(&KEY)).is_some());
    });
    linked(&a, &b, CAPABILITIES, |told| {
        assert!(!told.recv_timeout(LIMIT).unwrap());
        b.has(&["later"]);
    });
}

#[test]
fn what_was_cleared_at_login_does_not_come_back() {
    let (a, b) = (Computer::new(), Computer::new());
    b.copy("password");
    thread::sleep(Duration::from_millis(5));
    a.shared.history().clear(&[]).unwrap();
    thread::sleep(Duration::from_millis(5));
    b.copy("later");
    linked(&a, &b, CAPABILITIES, |_| {
        a.has(&["later"]);
        // It is still the other computer's own.
        b.has(&["later", "password"]);
    });
}
