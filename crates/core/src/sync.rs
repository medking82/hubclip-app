//! Shares the clipboard history with the other computer.
//!
//! One computer connects to the other. Both prove they hold the same key, and
//! everything after that is encrypted (Noise, NNpsk0). Each sends what was
//! copied on it and remembers how far the other has confirmed, so what was
//! copied while apart arrives later and what was deleted does not come back.
#[path = "sync_pause.rs"]
mod learning;
pub use learning::LearningPause;

use crate::asking::{self, Answer, Outgoing, Request};
use crate::clipboard::{Content, Entry, History, MAX_IMAGE};
use crate::live::Live;
use crate::{address, links, resolver::Resolver, sharing, socket_io, stop::Stop};
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use snow::{Builder, HandshakeState, StatelessTransportState};
use socket2::{Domain, Protocol, Socket, Type};
use std::collections::HashMap;
use std::fs;
use std::io::ErrorKind;
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::Path;
use std::sync::atomic::AtomicUsize;
use std::sync::mpsc::Sender;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

pub const PORT: u16 = 47815;

/// Tests take a free port, as HubClip may run on the same computer.
#[cfg(test)]
pub(crate) fn port() -> u16 {
    static FREE: std::sync::OnceLock<u16> = std::sync::OnceLock::new();
    *FREE.get_or_init(|| {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.local_addr().unwrap().port()
    })
}

#[cfg(not(test))]
pub(crate) fn port() -> u16 {
    PORT
}

const NOISE: &str = "Noise_NNpsk0_25519_ChaChaPoly_SHA256";
const OTHER_KEY: &str = "the other computer has a different key";
const HANDSHAKE: Duration = Duration::from_secs(3);
const PING: Duration = Duration::from_secs(10);
/// Nothing for this long means the other computer is gone.
const SILENCE: Duration = Duration::from_secs(25);
const ACCEPT_POLL: Duration = Duration::from_secs(1);
const RETRY: Duration = Duration::from_secs(3);
/// Noise allows 65535 bytes a message, 16 of them for its seal.
const CHUNK: usize = 65535 - 16;
/// What this version can do beyond the clipboard. 0.3.2 and older send nothing
/// here and end the link on a message they do not know.
const CAPABILITIES: &[u8] =
    b"hubclip:pause-following:1 hubclip:switch-monitor:1 hubclip:clear:1 hubclip:hub-left:1";
const CLEAR: &[u8] = b"hubclip:clear:1";
const HUB_LEFT: &[u8] = b"hubclip:hub-left:1";
/// Older news of the hub is of no use to the other computer.
const HUB_LEFT_FRESH: Duration = Duration::from_secs(2);

fn has(payload: &[u8], capability: &[u8]) -> bool {
    payload
        .split(|byte| *byte == b' ')
        .any(|name| name == capability)
}

/// The history, and a signal that something was added.
pub struct Shared {
    history: Mutex<History>,
    added: Condvar,
    live: Option<Arc<Live>>,
    learning: AtomicUsize,
}

impl Shared {
    pub fn new(history: History) -> Arc<Self> {
        Self::with_live(history, None)
    }

    /// Uses the follower's settings so learning can pause it during sharing.
    pub fn with_live(history: History, live: Option<Arc<Live>>) -> Arc<Self> {
        Arc::new(Shared {
            history: Mutex::new(history),
            added: Condvar::new(),
            live,
            learning: AtomicUsize::new(0),
        })
    }

    fn handshake(&self) -> &'static [u8] {
        if self.live.is_some() {
            CAPABILITIES
        } else {
            &[]
        }
    }

    pub fn history(&self) -> MutexGuard<'_, History> {
        self.history.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Forgets everything that is not pinned, here and on each linked computer.
    /// One that is not reached now forgets once it is.
    pub fn clear(&self) -> Result<()> {
        let links = self.live.as_ref().map(|live| {
            let links = sharing::links(&live.current().1);
            links.iter().map(links::Link::id).collect::<Vec<_>>()
        });
        let done = self.history().clear(&links.unwrap_or_default());
        self.send();
        done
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
    /// The history was cleared on the other computer. `all` if nothing newer
    /// was copied since, so the clipboard should be emptied too.
    Cleared {
        all: bool,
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
    /// Forget what was copied up to this time, apart from what is pinned.
    Clear(u64),
    /// That is done.
    Cleared(u64),
    /// Seconds of pause, or zero when learning has ended.
    PauseFollowing(u8),
    SwitchMonitor(Request),
    MonitorAnswer {
        number: u64,
        answer: Answer,
    },
    /// The hub has just left the sender.
    HubLeft,
}

pub fn new_key() -> Result<[u8; 32]> {
    let pair = Builder::new(NOISE.parse()?).generate_keypair()?;
    pair.private.try_into().ok().context("no key")
}

/// Connects to `peer`, again after each failure, until it is stopped.
pub(crate) fn connect_live(
    shared: &Shared,
    key: &[u8; 32],
    peer: &str,
    dir: &Path,
    cancel: (&Resolver, &Stop),
    notify: &dyn Notify,
) {
    connect_retry(shared, key, cancel.1, notify, || {
        address::connect_in(dir, peer, port(), HANDSHAKE, Some(cancel))
    });
}

#[cfg(test)]
pub(crate) fn connect_to(shared: &Shared, key: &[u8; 32], address: SocketAddr, stop: &Stop) {
    connect_retry(shared, key, stop, &|_| {}, || {
        TcpStream::connect(address).map_err(Into::into)
    });
}

fn connect_retry(
    shared: &Shared,
    key: &[u8; 32],
    stop: &Stop,
    notify: &dyn Notify,
    connect: impl Fn() -> Result<TcpStream>,
) {
    let mut last = String::new();
    while !stop.is_stopped() {
        let result = connect()
            .and_then(|stream| Link::open(stream, key, true, stop.child(), shared.handshake()));
        let error = match result {
            Ok(link) => {
                if stop.is_stopped() {
                    return;
                }
                last.clear();
                format!("{:#}", link.run(shared, notify))
            }
            Err(e) => format!("{e:#}"),
        };
        if stop.is_stopped() {
            return;
        }
        if error != last {
            notify(Notice::Unlinked(error.clone()));
            last = error;
        }
        if stop.wait(RETRY) {
            return;
        }
    }
}

pub(crate) fn bind(address: SocketAddr) -> Result<TcpListener> {
    let socket = Socket::new(
        Domain::for_address(address),
        Type::STREAM,
        Some(Protocol::TCP),
    )?;
    // Releasing a listener must allow a replacement while old connections are
    // in TIME_WAIT. On Windows reuse would also let two active listeners bind.
    #[cfg(unix)]
    socket.set_reuse_address(true)?;
    socket.bind(&address.into())?;
    socket.listen(128)?;
    Ok(socket.into())
}

/// Owns the accepted connection, including its sender thread, until another
/// peer replaces it or the listener ends.
struct Accepted(Stop, Option<thread::JoinHandle<()>>);

impl Drop for Accepted {
    fn drop(&mut self) {
        self.0.stop();
        if let Some(worker) = self.1.take() {
            let _ = worker.join();
        }
    }
}

/// `notify` gives each connection its own listener for news.
pub(crate) fn listen(
    shared: &Arc<Shared>,
    keys: &[[u8; 32]],
    listener: &TcpListener,
    notify: &dyn Fn() -> Arc<dyn Notify>,
    stop: &Stop,
) -> Result<()> {
    listener.set_nonblocking(true)?;
    let mut current = HashMap::new();
    while !stop.is_stopped() {
        let stream = match listener.accept() {
            Ok((stream, _)) => stream,
            Err(e) if e.kind() == ErrorKind::WouldBlock => {
                stop.wait(ACCEPT_POLL);
                continue;
            }
            Err(e) if e.kind() == ErrorKind::Interrupted => continue,
            Err(e) => return Err(e.into()),
        };
        stream.set_nonblocking(false)?;
        let connection = stop.child();
        // One at a time: whoever lacks the key is gone within seconds.
        let Ok(link) = Link::accept(stream, keys, connection.clone(), shared.handshake()) else {
            continue;
        };
        // The same computer connected again, so its old connection is dead.
        // Its end is told before the new one's start.
        drop(current.remove(&link.id));
        if stop.is_stopped() {
            break;
        }
        let (shared, notify) = (shared.clone(), notify());
        let id = link.id.clone();
        let running = thread::spawn(move || {
            let error = link.run(&shared, &*notify);
            notify(Notice::Unlinked(format!("{error:#}")));
        });
        current.insert(id, Accepted(connection, Some(running)));
    }
    Ok(())
}

struct Link {
    /// Which computer this is, for the history.
    id: links::Id,
    stream: TcpStream,
    noise: StatelessTransportState,
    stop: Stop,
    _cancel: Arc<TcpStream>,
    can_pause: bool,
    can_switch: bool,
    can_clear: bool,
    can_tell_hub: bool,
}

impl Link {
    fn open(
        stream: TcpStream,
        key: &[u8; 32],
        first: bool,
        stop: Stop,
        payload: &[u8],
    ) -> Result<Self> {
        if !first {
            return Self::accept(stream, std::slice::from_ref(key), stop, payload);
        }
        stream.set_nodelay(true)?;
        let cancel = stop.socket(&stream)?;
        let mut noise = Builder::new(NOISE.parse()?)
            .psk(0, key)?
            .build_initiator()?;
        let mut buffer = [0; 256];
        let n = noise.write_message(payload, &mut buffer)?;
        write_frame(&stream, &buffer[..n], &stop)?;
        let frame = read_frame(&stream, HANDSHAKE, &stop)?;
        let n = noise.read_message(&frame, &mut buffer).context(OTHER_KEY)?;
        let peer = buffer[..n].to_vec();
        Self::ready(stream, key, noise, (stop, cancel), payload, &peer)
    }

    /// Answers a computer that holds one of `keys`.
    fn accept(stream: TcpStream, keys: &[[u8; 32]], stop: Stop, payload: &[u8]) -> Result<Self> {
        stream.set_nodelay(true)?;
        let cancel = stop.socket(&stream)?;
        let frame = read_frame(&stream, HANDSHAKE, &stop)?;
        let mut buffer = [0; 256];
        for key in keys {
            let mut noise = Builder::new(NOISE.parse()?)
                .psk(0, key)?
                .build_responder()?;
            // Only the right key opens the first message.
            let Ok(n) = noise.read_message(&frame, &mut buffer) else {
                continue;
            };
            let peer = buffer[..n].to_vec();
            let n = noise.write_message(payload, &mut buffer)?;
            write_frame(&stream, &buffer[..n], &stop)?;
            return Self::ready(stream, key, noise, (stop, cancel), payload, &peer);
        }
        bail!(OTHER_KEY)
    }

    fn ready(
        stream: TcpStream,
        key: &[u8; 32],
        noise: HandshakeState,
        (stop, cancel): (Stop, Arc<TcpStream>),
        payload: &[u8],
        peer: &[u8],
    ) -> Result<Self> {
        Ok(Link {
            id: links::id(key),
            stream,
            noise: noise.into_stateless_transport_mode()?,
            stop,
            _cancel: cancel,
            can_pause: has(payload, learning::CAPABILITY) && has(peer, learning::CAPABILITY),
            can_switch: has(payload, asking::CAPABILITY) && has(peer, asking::CAPABILITY),
            can_clear: has(payload, CLEAR) && has(peer, CLEAR),
            can_tell_hub: has(payload, HUB_LEFT) && has(peer, HUB_LEFT),
        })
    }

    /// Returns why the link ended.
    fn run(&self, shared: &Shared, notify: &dyn Notify) -> anyhow::Error {
        let out = Mutex::new(0);
        let ended = Mutex::new(false);
        thread::scope(|s| {
            let monitor = shared.live.as_ref().map(|live| {
                if !self.can_switch {
                    return live.asking.linked(None);
                }
                let (send, receive) = std::sync::mpsc::channel();
                let link = live.asking.linked(Some(send));
                let number = link.1;
                let out = &out;
                // The exchange alone owns the sender. A monitor may outlive this link.
                s.spawn(move || {
                    if self
                        .send_monitors(out, &live.asking, number, receive)
                        .is_err()
                    {
                        self.stop.stop();
                    }
                });
                link
            });
            notify(Notice::Linked);
            let sender = s.spawn(|| {
                let result = self.send(shared, &out, &ended);
                self.stop.stop();
                result
            });
            let pause = shared.live.as_ref().filter(|_| self.can_pause).map(|live| {
                let (tx, rx) = std::sync::mpsc::channel();
                s.spawn(move || learning::hold_remote(live, rx));
                tx
            });
            let received = self.receive(shared, &out, notify, pause.as_ref(), monitor.as_ref());
            drop(monitor);
            self.stop.stop();
            drop(pause);
            {
                // Under this lock the sender is either waiting or yet to look.
                let _history = shared.history();
                *ended.lock().unwrap() = true;
            }
            shared.send();
            let sent = sender.join();
            match (received, sent) {
                (_, Ok(Err(e))) if !is_closed(&e) => e,
                (Err(e), _) => e,
                _ => anyhow::anyhow!("closed"),
            }
        })
    }

    fn send(&self, shared: &Shared, out: &Mutex<u64>, ended: &Mutex<bool>) -> Result<()> {
        let mut history = shared.history();
        let mut sent = history.synced(&self.id);
        let mut cleared = None;
        let mut pause = learning::Outgoing::default();
        loop {
            if *ended.lock().unwrap() {
                return Ok(());
            }
            if self.can_clear && history.owed(&self.id) != cleared {
                cleared = history.owed(&self.id);
                if let Some(time) = cleared {
                    drop(history);
                    self.write(out, &Message::Clear(time), &[])?;
                    history = shared.history();
                    continue;
                }
            }
            let mut renewal = None;
            if self.can_pause {
                let now = Instant::now();
                if let Some(seconds) = pause.update(shared, now) {
                    drop(history);
                    self.write(out, &Message::PauseFollowing(seconds), &[])?;
                    history = shared.history();
                    continue;
                }
                renewal = pause.until_renewal(now);
            }
            let Some(entry) = history.next_after(sent).cloned() else {
                let (h, waited) = shared
                    .added
                    .wait_timeout(history, renewal.unwrap_or(PING))
                    .unwrap_or_else(PoisonError::into_inner);
                if waited.timed_out() && renewal.is_none() {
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

    fn send_monitors(
        &self,
        out: &Mutex<u64>,
        exchange: &asking::Asking,
        link: u64,
        receive: std::sync::mpsc::Receiver<Outgoing>,
    ) -> Result<()> {
        for message in receive {
            if self.stop.is_stopped() || !exchange.current_link(link) {
                break;
            }
            match message {
                Outgoing::Ask(request, deadline) => {
                    let number = request.number;
                    self.write_if(out, &Message::SwitchMonitor(request), &[], || {
                        Instant::now() < deadline && exchange.waiting(link, number)
                    })?;
                }
                Outgoing::HubLeft(at) => {
                    if self.can_tell_hub {
                        self.write_if(out, &Message::HubLeft, &[], || {
                            at.elapsed() < HUB_LEFT_FRESH
                        })?;
                    }
                }
                Outgoing::Answer(number, answer) => {
                    self.write(out, &Message::MonitorAnswer { number, answer }, &[])?;
                }
            }
        }
        Ok(())
    }

    fn receive(
        &self,
        shared: &Shared,
        out: &Mutex<u64>,
        notify: &dyn Notify,
        pause: Option<&Sender<Option<Instant>>>,
        monitor: Option<&asking::Link<'_>>,
    ) -> Result<()> {
        let mut nonce = 0;
        let mut next = || -> Result<Vec<u8>> {
            let frame = read_frame(&self.stream, SILENCE, &self.stop)?;
            let mut plain = vec![0; frame.len()];
            let n = self.noise.read_message(nonce, &frame, &mut plain)?;
            nonce += 1;
            plain.truncate(n);
            Ok(plain)
        };
        loop {
            match serde_json::from_slice(&next()?)? {
                Message::Ping => {}
                Message::PauseFollowing(seconds) => {
                    if let Some(pause) = pause {
                        pause.send(learning::expires_at(seconds))?;
                    }
                }
                Message::SwitchMonitor(request) => {
                    ensure!(self.can_switch, "monitor requests were not negotiated");
                    if let (Some(live), Some(link)) = (&shared.live, monitor) {
                        live.asking.incoming(live, link.1, request);
                    }
                }
                Message::MonitorAnswer { number, answer } => {
                    ensure!(self.can_switch, "monitor requests were not negotiated");
                    if let (Some(live), Some(link)) = (&shared.live, monitor) {
                        live.asking.received(link.1, number, answer);
                    }
                }
                Message::HubLeft => {
                    ensure!(self.can_tell_hub, "news of the hub was not negotiated");
                    if let Some(live) = &shared.live {
                        live.asking.hub_left_other();
                    }
                }
                Message::Clear(time) => {
                    ensure!(self.can_clear, "clearing was not negotiated");
                    let all = shared.history().clear_until(time)?;
                    // First, so that the clipboard is not read in between.
                    notify(Notice::Cleared { all });
                    self.write(out, &Message::Cleared(time), &[])?;
                }
                Message::Cleared(time) => shared.history().settle(&self.id, time)?,
                Message::Kept(time) => shared.history().set_synced(&self.id, time)?,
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
    fn write(&self, out: &Mutex<u64>, message: &Message, content: &[u8]) -> Result<()> {
        self.write_if(out, message, content, || true)
    }

    fn write_if(
        &self,
        out: &Mutex<u64>,
        message: &Message,
        content: &[u8],
        counts: impl FnOnce() -> bool,
    ) -> Result<()> {
        let Ok(mut out) = out.lock() else {
            bail!("closed")
        };
        if !counts() {
            return Ok(());
        }
        let nonce = &mut *out;
        let mut sealed = vec![0; CHUNK + 16];
        let head = serde_json::to_vec(message)?;
        for part in std::iter::once(&head[..]).chain(content.chunks(CHUNK)) {
            let n = self.noise.write_message(*nonce, part, &mut sealed)?;
            *nonce += 1;
            write_frame(&self.stream, &sealed[..n], &self.stop)?;
        }
        Ok(())
    }
}

fn is_closed(e: &anyhow::Error) -> bool {
    e.downcast_ref::<std::io::Error>().is_some()
}

fn write_frame(stream: &TcpStream, frame: &[u8], stop: &Stop) -> Result<()> {
    let mut whole = Vec::with_capacity(2 + frame.len());
    whole.extend((frame.len() as u16).to_be_bytes());
    whole.extend(frame);
    Ok(socket_io::write(stream, &whole, SILENCE, stop)?)
}

fn read_frame(stream: &TcpStream, timeout: Duration, stop: &Stop) -> Result<Vec<u8>> {
    let mut size = [0; 2];
    socket_io::read(stream, &mut size, timeout, stop)?;
    let mut frame = vec![0; u16::from_be_bytes(size) as usize];
    socket_io::read(stream, &mut frame, timeout, stop)?;
    Ok(frame)
}

#[cfg(test)]
#[path = "sync_monitor_tests.rs"]
pub(crate) mod monitor_tests;

#[cfg(test)]
#[path = "sync_clear_tests.rs"]
mod clear_tests;

#[cfg(test)]
#[path = "sync_pause_tests.rs"]
mod pause_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::Shutdown;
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
        thread::spawn(move || {
            Link::open(client, &key, true, Stop::default(), a.handshake())
                .unwrap()
                .run(&a, &|_| {})
        });
        thread::spawn(move || {
            Link::open(server, &key, false, Stop::default(), b.handshake())
                .unwrap()
                .run(&b, &|_| {})
        });
        handle
    }

    #[test]
    fn removing_the_key_closes_connections_and_frees_the_port() {
        use crate::{config::Config, live::Live, sharing};

        struct StopOnDrop(Stop);
        impl Drop for StopOnDrop {
            fn drop(&mut self) {
                self.0.stop();
            }
        }

        let dir = tempfile::tempdir().unwrap();
        let shared = Shared::new(History::open(dir.path(), 5).unwrap());
        let key = [7; 32];
        let live = Live::new(Config::default(), Some(key));
        let stop = Stop::default();
        let port = bind(([127, 0, 0, 1], 0).into()).unwrap();
        let address = port.local_addr().unwrap();
        drop(port);
        let (tx, rx) = mpsc::channel();
        let notify: Arc<dyn Notify> = Arc::new(move |notice| {
            if matches!(notice, Notice::Linked) {
                let _ = tx.send(());
            }
        });
        let (tx, disabled) = mpsc::channel();
        let second = Duration::from_secs(1);

        thread::scope(|scope| {
            let _stop = StopOnDrop(stop.clone());
            scope.spawn(|| {
                live.run(&stop, sharing::links, |links, cancel| {
                    if let Some(link) = links.first() {
                        sharing::listen(&shared, &[link.key], address, &|| notify.clone(), cancel);
                    } else {
                        tx.send(()).unwrap();
                    }
                });
            });

            let started = Instant::now();
            let stream = loop {
                if let Ok(stream) = TcpStream::connect(address) {
                    break stream;
                }
                assert!(started.elapsed() < second, "the listener did not start");
                thread::sleep(Duration::from_millis(5));
            };
            let peer = Link::open(stream, &key, true, Stop::default(), &[]).unwrap();
            rx.recv_timeout(HANDSHAKE).unwrap();
            let mut pending = TcpStream::connect(address).unwrap();
            // Give the idle listener time to accept the split handshake.
            pending.write_all(&[0]).unwrap();
            thread::sleep(ACCEPT_POLL + Duration::from_millis(100));

            live.replace(Config::default(), None);
            disabled.recv_timeout(second).unwrap();
            for mut stream in [pending, peer.stream] {
                stream.set_read_timeout(Some(second)).unwrap();
                match stream.read(&mut [0]) {
                    Ok(0) => {}
                    Err(e)
                        if matches!(
                            e.kind(),
                            ErrorKind::ConnectionReset | ErrorKind::ConnectionAborted
                        ) => {}
                    result => panic!("old connection survived: {result:?}"),
                }
            }
            let _replacement = bind(address).unwrap();
        });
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
            let id = links::id(&[7; 32]);
            a.history().synced(&id) > 0 && b.history().synced(&id) > 0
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
        thread::spawn(move || {
            tx.send(Link::open(client, &[1; 32], true, Stop::default(), &[]).is_err())
        });
        assert!(
            Link::open(
                port.accept().unwrap().0,
                &[2; 32],
                false,
                Stop::default(),
                &[]
            )
            .is_err()
        );
        assert!(rx.recv().unwrap());
    }
}
