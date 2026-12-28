//! Shares the clipboard history with the other computer.
//!
//! One computer connects to the other. Both prove they hold the same key, and
//! everything after that is encrypted (Noise, NNpsk0). Each sends what was
//! copied on it and remembers how far the other has confirmed, so what was
//! copied while apart arrives later and what was deleted does not come back.
use crate::address;
use crate::clipboard::{Content, Entry, History, MAX_IMAGE};
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use snow::{Builder, StatelessTransportState};
use std::fs;
use std::io::{Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::Duration;

pub const PORT: u16 = 47815;
const NOISE: &str = "Noise_NNpsk0_25519_ChaChaPoly_SHA256";
const HANDSHAKE: Duration = Duration::from_secs(3);
const PING: Duration = Duration::from_secs(10);
/// Nothing for this long means the other computer is gone.
const SILENCE: Duration = Duration::from_secs(25);
const RETRY: Duration = Duration::from_secs(3);
/// Noise allows 65535 bytes a message, 16 of them for its seal.
const CHUNK: usize = 65535 - 16;

/// The history, and a signal that something was added.
pub struct Shared {
    history: Mutex<History>,
    added: Condvar,
}

impl Shared {
    pub fn new(history: History) -> Arc<Self> {
        Arc::new(Shared {
            history: Mutex::new(history),
            added: Condvar::new(),
        })
    }

    pub fn history(&self) -> MutexGuard<'_, History> {
        self.history.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Sends what was just added.
    pub fn send(&self) {
        self.added.notify_all();
    }
}

#[derive(Debug)]
pub enum Notice {
    Linked,
    Unlinked(String),
    /// The history changed. `newest` belongs on the clipboard now.
    Received {
        newest: Option<Entry>,
    },
}

pub trait Notify: Fn(Notice) + Send + Sync {}
impl<F: Fn(Notice) + Send + Sync> Notify for F {}

#[derive(Serialize, Deserialize)]
enum Message {
    Ping,
    /// `size` bytes of text or PNG follow.
    Copied {
        image: bool,
        source: String,
        copied: u64,
        size: usize,
    },
    /// Everything up to this time has been kept.
    Kept(u64),
}

pub fn new_key() -> Result<[u8; 32]> {
    let pair = Builder::new(NOISE.parse()?).generate_keypair()?;
    pair.private.try_into().ok().context("no key")
}

/// Connects to `peer`, again after each failure. Runs for good.
pub fn connect(shared: &Shared, key: &[u8; 32], peer: &str, notify: &dyn Notify) {
    let mut last = String::new();
    loop {
        let result = address::connect(peer, PORT, HANDSHAKE).and_then(|s| Link::open(s, key, true));
        let error = match result {
            Ok(link) => {
                notify(Notice::Linked);
                last.clear();
                format!("{:#}", link.run(shared, notify))
            }
            Err(e) => format!("{e:#}"),
        };
        if error != last {
            notify(Notice::Unlinked(error.clone()));
            last = error;
        }
        thread::sleep(RETRY);
    }
}

/// Waits for the other computer. Runs until the port fails.
pub fn listen(
    shared: &Arc<Shared>,
    key: &[u8; 32],
    listener: &TcpListener,
    notify: &Arc<dyn Notify>,
) -> Result<()> {
    let mut current: Option<(TcpStream, thread::JoinHandle<()>)> = None;
    loop {
        let (stream, _) = listener.accept()?;
        // One at a time: whoever lacks the key is gone within seconds.
        let Ok(link) = Link::open(stream, key, false) else {
            continue;
        };
        // It connected again, so the old connection is dead.
        // Its end is told before the new one's start.
        if let Some((old, running)) = current.take() {
            let _ = old.shutdown(Shutdown::Both);
            let _ = running.join();
        }
        let stream = link.stream.try_clone()?;
        let (shared, notify) = (shared.clone(), notify.clone());
        let running = thread::spawn(move || {
            notify(Notice::Linked);
            let error = link.run(&shared, &*notify);
            notify(Notice::Unlinked(format!("{error:#}")));
        });
        current = Some((stream, running));
    }
}

struct Link {
    stream: TcpStream,
    noise: StatelessTransportState,
}

impl Link {
    fn open(mut stream: TcpStream, key: &[u8; 32], first: bool) -> Result<Self> {
        stream.set_nodelay(true)?;
        stream.set_read_timeout(Some(HANDSHAKE))?;
        stream.set_write_timeout(Some(SILENCE))?;
        let builder = Builder::new(NOISE.parse()?).psk(0, key)?;
        let mut noise = if first {
            builder.build_initiator()?
        } else {
            builder.build_responder()?
        };
        let mut buffer = [0; 256];
        while !noise.is_handshake_finished() {
            if noise.is_my_turn() {
                let n = noise.write_message(&[], &mut buffer)?;
                write_frame(&mut stream, &buffer[..n])?;
            } else {
                let frame = read_frame(&mut stream)?;
                noise
                    .read_message(&frame, &mut buffer)
                    .context("the other computer has a different key")?;
            }
        }
        stream.set_read_timeout(Some(SILENCE))?;
        Ok(Link {
            stream,
            noise: noise.into_stateless_transport_mode()?,
        })
    }

    /// Returns why the link ended.
    fn run(&self, shared: &Shared, notify: &dyn Notify) -> anyhow::Error {
        let out = Mutex::new((&self.stream, 0));
        let ended = Mutex::new(false);
        thread::scope(|s| {
            let sender = s.spawn(|| {
                let result = self.send(shared, &out, &ended);
                let _ = self.stream.shutdown(Shutdown::Both);
                result
            });
            let received = self.receive(shared, &out, notify);
            {
                // Under this lock the sender is either waiting or yet to look.
                let _history = shared.history();
                *ended.lock().unwrap() = true;
            }
            let _ = self.stream.shutdown(Shutdown::Both);
            shared.send();
            let sent = sender.join();
            match (received, sent) {
                (_, Ok(Err(e))) if !is_closed(&e) => e,
                (Err(e), _) => e,
                _ => anyhow::anyhow!("closed"),
            }
        })
    }

    fn send(
        &self,
        shared: &Shared,
        out: &Mutex<(&TcpStream, u64)>,
        ended: &Mutex<bool>,
    ) -> Result<()> {
        let mut history = shared.history();
        let mut sent = history.synced();
        loop {
            if *ended.lock().unwrap() {
                return Ok(());
            }
            let Some(entry) = history.next_after(sent).cloned() else {
                let (h, waited) = shared
                    .added
                    .wait_timeout(history, PING)
                    .unwrap_or_else(PoisonError::into_inner);
                if waited.timed_out() {
                    drop(h);
                    self.write(out, &Message::Ping, &[])?;
                    history = shared.history();
                } else {
                    history = h;
                }
                continue;
            };
            sent = entry.copied;
            let (image, content) = match entry.content {
                Content::Text(t) => (false, t.into_bytes()),
                Content::Image { .. } => match fs::read(history.image(&entry.id)) {
                    Ok(png) => (true, png),
                    Err(_) => continue,
                },
            };
            // A large image must not hold up copying.
            drop(history);
            let message = Message::Copied {
                image,
                source: entry.source,
                copied: entry.copied,
                size: content.len(),
            };
            self.write(out, &message, &content)?;
            history = shared.history();
        }
    }

    fn receive(
        &self,
        shared: &Shared,
        out: &Mutex<(&TcpStream, u64)>,
        notify: &dyn Notify,
    ) -> Result<()> {
        let mut nonce = 0;
        let mut next = || -> Result<Vec<u8>> {
            let frame = read_frame(&mut &self.stream)?;
            let mut plain = vec![0; frame.len()];
            let n = self.noise.read_message(nonce, &frame, &mut plain)?;
            nonce += 1;
            plain.truncate(n);
            Ok(plain)
        };
        loop {
            match serde_json::from_slice(&next()?)? {
                Message::Ping => {}
                Message::Kept(time) => shared.history().set_synced(time)?,
                Message::Copied {
                    image,
                    source,
                    copied,
                    size,
                } => {
                    ensure!(size <= MAX_IMAGE, "too large");
                    let mut content = Vec::with_capacity(size);
                    while content.len() < size {
                        content.extend(next()?);
                    }
                    ensure!(content.len() == size, "wrong size");
                    let newest = shared.history().receive(&content, image, source, copied)?;
                    self.write(out, &Message::Kept(copied), &[])?;
                    notify(Notice::Received { newest });
                }
            }
        }
    }

    /// Holding `out` keeps a message and its content together.
    fn write(
        &self,
        out: &Mutex<(&TcpStream, u64)>,
        message: &Message,
        content: &[u8],
    ) -> Result<()> {
        let Ok(mut out) = out.lock() else {
            bail!("closed")
        };
        let (stream, nonce) = &mut *out;
        let mut sealed = vec![0; CHUNK + 16];
        let head = serde_json::to_vec(message)?;
        for part in std::iter::once(&head[..]).chain(content.chunks(CHUNK)) {
            let n = self.noise.write_message(*nonce, part, &mut sealed)?;
            *nonce += 1;
            write_frame(stream, &sealed[..n])?;
        }
        Ok(())
    }
}

fn is_closed(e: &anyhow::Error) -> bool {
    e.downcast_ref::<std::io::Error>().is_some()
}

fn write_frame(stream: &mut impl Write, frame: &[u8]) -> Result<()> {
    let mut whole = Vec::with_capacity(2 + frame.len());
    whole.extend((frame.len() as u16).to_be_bytes());
    whole.extend(frame);
    Ok(stream.write_all(&whole)?)
}

fn read_frame(stream: &mut impl Read) -> Result<Vec<u8>> {
    let mut size = [0; 2];
    stream.read_exact(&mut size)?;
    let mut frame = vec![0; u16::from_be_bytes(size) as usize];
    stream.read_exact(&mut frame)?;
    Ok(frame)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;
    use std::time::Instant;

    fn shared(name: &str) -> Arc<Shared> {
        let d = std::env::temp_dir().join(format!("hubclip-sync-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        Shared::new(History::open(&d, 200).unwrap())
    }

    fn texts(s: &Shared) -> Vec<String> {
        let h = s.history();
        h.entries()
            .iter()
            .map(|e| match &e.content {
                Content::Text(t) => t.clone(),
                Content::Image { width, .. } => format!("image {width}"),
            })
            .collect()
    }

    fn wait(what: &str, done: impl Fn() -> bool) {
        let start = Instant::now();
        while !done() {
            assert!(start.elapsed() < Duration::from_secs(5), "{what}");
            thread::sleep(Duration::from_millis(5));
        }
    }

    /// Runs one link between the two until the returned stream is shut.
    fn join(a: &Arc<Shared>, b: &Arc<Shared>, port: &TcpListener) -> TcpStream {
        let key = [7; 32];
        let client = TcpStream::connect(port.local_addr().unwrap()).unwrap();
        let handle = client.try_clone().unwrap();
        let server = port.accept().unwrap().0;
        let (a, b) = (a.clone(), b.clone());
        thread::spawn(move || Link::open(client, &key, true).unwrap().run(&a, &|_| {}));
        thread::spawn(move || Link::open(server, &key, false).unwrap().run(&b, &|_| {}));
        handle
    }

    #[test]
    fn copies_go_both_ways_and_survive_a_break() {
        let (a, b) = (shared("a"), shared("b"));
        let port = TcpListener::bind("127.0.0.1:0").unwrap();
        a.history().add_text("before", "A").unwrap();
        let first = join(&a, &b, &port);
        wait("the earlier copy", || texts(&b) == ["before"]);

        // Larger than one message.
        let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\x02\x80\0\0\0\x07".to_vec();
        png.resize(3_000_000, 9);
        b.history().add_image(&png, "B").unwrap();
        b.send();
        wait("the image", || texts(&a) == ["image 640", "before"]);
        let id = a.history().entries()[0].id.clone();
        assert_eq!(fs::read(a.history().image(&id)).unwrap(), png);
        wait("both confirmations", || {
            a.history().synced() > 0 && b.history().synced() > 0
        });

        first.shutdown(Shutdown::Both).unwrap();
        // Deleted on one side only, it must not come back.
        let before = b.history().entries()[1].id.clone();
        b.history().remove(&before).unwrap();
        a.history().add_text("apart", "A").unwrap();
        let _second = join(&a, &b, &port);
        wait("what was copied while apart", || {
            texts(&b) == ["apart", "image 640"]
        });
        thread::sleep(Duration::from_millis(100));
        assert_eq!(texts(&a), ["apart", "image 640", "before"]);
        assert_eq!(texts(&b), ["apart", "image 640"]);
    }

    #[test]
    fn only_a_newer_copy_goes_on_the_clipboard() {
        let s = shared("newest");
        s.history().add_text("here", "A").unwrap();
        let here = s.history().entries()[0].copied;
        let get = |text: &str, copied| {
            let r = s
                .history()
                .receive(text.as_bytes(), false, "B".into(), copied);
            r.unwrap().is_some()
        };
        assert!(get("later", here + 5));
        assert!(!get("between", here + 2));
        assert_eq!(texts(&s), ["later", "between", "here"]);
        // Copied before this computer began to look.
        assert!(
            !History::open(&std::env::temp_dir().join("hubclip-sync-none"), 5)
                .unwrap()
                .receive(b"old", false, "B".into(), 1)
                .unwrap()
                .is_some()
        );
    }

    #[test]
    fn a_different_key_gets_nothing() {
        let port = TcpListener::bind("127.0.0.1:0").unwrap();
        let client = TcpStream::connect(port.local_addr().unwrap()).unwrap();
        let (tx, rx) = mpsc::channel();
        thread::spawn(move || tx.send(Link::open(client, &[1; 32], true).is_err()));
        assert!(Link::open(port.accept().unwrap().0, &[2; 32], false).is_err());
        assert!(rx.recv().unwrap());
    }
}
