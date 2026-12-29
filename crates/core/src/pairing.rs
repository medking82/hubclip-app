//! Links two computers without using the displayed digits as an encryption key.

use crate::hub::Model;
use crate::nearby::{Connection, Nearby, POLL, Peer, Role, TIMEOUT, VERSION};
use anyhow::{Result, anyhow, ensure};
use aws_lc_rs::{constant_time, digest, hkdf, hmac, rand};
use serde::{Deserialize, Serialize};
use snow::{Builder, HandshakeState, TransportState};
use spake2::{Ed25519Group, Identity, Password, Spake2};
use std::fmt;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};
use zeroize::{Zeroize, Zeroizing};

const LIFETIME: Duration = Duration::from_secs(600);
const FIRST_SEARCH: Duration = Duration::from_secs(15);
const TRIES: u8 = 3;
const NOISE: &str = "Noise_NNpsk0_25519_ChaChaPoly_SHA256";
const PAKE_SIZE: usize = 33;
const NOISE_SIZE: usize = 48;
const INVALID: u8 = TRIES;
const READY: &[u8] = b"ready";
const STORED: &[u8] = b"stored";
const COMMITTED: &[u8] = b"HubClip pairing settings committed";

/// The display and input value. Debug output is empty so it can safely reach a log.
pub struct Code(Zeroizing<[u8; 6]>);

impl Code {
    pub fn parse(digits: &str) -> Result<Self> {
        ensure!(
            digits.len() == 6 && digits.bytes().all(|c| c.is_ascii_digit()),
            "Enter six digits"
        );
        let mut code = Zeroizing::new([0; 6]);
        code.copy_from_slice(digits.as_bytes());
        Ok(Self(code))
    }

    fn random() -> Result<Self> {
        let mut code = Zeroizing::new([0; 6]);
        for digit in code.iter_mut() {
            let mut byte = Zeroizing::new([0]);
            loop {
                random(byte.as_mut())?;
                // Each digit has exactly 25 representatives in this range.
                if byte[0] < 250 {
                    *digit = b'0' + byte[0] % 10;
                    break;
                }
            }
        }
        Ok(Self(code))
    }

    /// Only the wizard's code display should use this.
    pub fn digits(&self) -> &[u8; 6] {
        &self.0
    }
}

impl fmt::Debug for Code {
    fn fmt(&self, _: &mut fmt::Formatter<'_>) -> fmt::Result {
        Ok(())
    }
}

/// The TV as one computer tells the other: its address and its own name.
pub type SharedTv<'a> = (&'a str, Option<&'a str>);

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Settings {
    pub clipboard_key: [u8; 32],
    pub tv_host: Option<String>,
    #[serde(default)]
    pub tv_name: Option<String>,
    pub hub: Option<Model>,
    pub name: String,
    // The second computer asks the TV itself for permission.
}

impl Drop for Settings {
    fn drop(&mut self) {
        self.clipboard_key.zeroize();
    }
}

impl fmt::Debug for Settings {
    fn fmt(&self, _: &mut fmt::Formatter<'_>) -> fmt::Result {
        Ok(())
    }
}

/// Progress on the computer showing the digits.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Status {
    Waiting,
    Wrong { tries_left: u8 },
    Expired,
    UsedUp,
    Done(String),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Failed {
    Wrong { tries_left: u8 },
    NoLongerValid,
    NotFound,
    ConnectionLost,
    CouldNotStore,
    Cancelled,
}

impl fmt::Display for Failed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Wrong { tries_left } => write!(f, "Wrong code ({tries_left} tries left)"),
            Self::NoLongerValid => f.write_str("This code is no longer valid"),
            Self::NotFound => f.write_str("No other computer found"),
            Self::ConnectionLost => f.write_str("The connection was lost"),
            Self::CouldNotStore => f.write_str("Could not save pairing settings"),
            Self::Cancelled => f.write_str("Pairing was cancelled"),
        }
    }
}

impl std::error::Error for Failed {}

/// A single offer and the shared attempt count for all its connections.
pub struct Offer {
    code: Code,
    started: Instant,
    clock: Box<dyn Fn() -> Instant + Send + Sync>,
    state: Mutex<State>,
    session: [u8; 16],
    showing: Mutex<()>,
}

struct State {
    remaining: u8,
    active: u8,
    wrong: bool,
    sending: bool,
    done: Option<String>,
}

impl Offer {
    pub fn new() -> Result<Self> {
        Self::with_clock(Instant::now)
    }

    pub fn with_clock(clock: impl Fn() -> Instant + Send + Sync + 'static) -> Result<Self> {
        Self::from_code(Code::random()?, clock)
    }

    fn from_code(code: Code, clock: impl Fn() -> Instant + Send + Sync + 'static) -> Result<Self> {
        let mut session = [0; 16];
        random(&mut session)?;
        Ok(Self {
            code,
            started: clock(),
            clock: Box::new(clock),
            state: Mutex::new(State {
                remaining: TRIES,
                active: 0,
                wrong: false,
                sending: false,
                done: None,
            }),
            session,
            showing: Mutex::new(()),
        })
    }

    pub fn code(&self) -> &Code {
        &self.code
    }

    pub fn status(&self) -> Status {
        let state = self.state();
        if let Some(name) = &state.done {
            Status::Done(name.clone())
        } else if state.remaining == 0 && state.active == 0 {
            Status::UsedUp
        } else if !state.sending && self.expired() {
            Status::Expired
        } else if state.wrong && state.remaining != 0 {
            Status::Wrong {
                tries_left: state.remaining,
            }
        } else {
            Status::Waiting
        }
    }

    /// Advertises only while waiting or exchanging. The caller can poll status
    /// from another thread and cancel when the code screen closes. Once settings
    /// are sent, the offer waits for acknowledgment before returning.
    pub fn show(
        &self,
        name: &str,
        host: &str,
        tv: Option<SharedTv<'_>>,
        hub: Option<&Model>,
        cancelled: impl Fn() -> bool,
        mut store: impl FnMut(&[u8; 32], &Peer) -> Result<()>,
    ) -> Result<Option<Peer>> {
        if self.ended() || cancelled() {
            return Ok(None);
        }
        let _showing = self
            .showing
            .try_lock()
            .map_err(|_| anyhow!("This offer is already being shown"))?;
        let mut nearby = Nearby::advertise_session(Role::Shows, name, host, self.session)?;
        let stop = || self.ended() || cancelled();
        while !stop() {
            let link = match nearby.find(TIMEOUT, &[], stop) {
                Ok(Some(link)) => link,
                Ok(None) => continue,
                Err(_) => {
                    if !stop() {
                        thread::sleep(POLL);
                    }
                    continue;
                }
            };
            match self.exchange_while(link, tv, hub, &|| !cancelled(), &mut store) {
                Ok(peer) => return Ok(Some(peer)),
                Err(Failed::CouldNotStore) => return Err(Failed::CouldNotStore.into()),
                Err(Failed::Cancelled) => return Ok(None),
                Err(_) => {}
            }
        }
        Ok(None)
    }

    fn ended(&self) -> bool {
        matches!(
            self.status(),
            Status::Expired | Status::UsedUp | Status::Done(_)
        )
    }

    /// The store callback runs only after the other computer confirms its save.
    /// It must update the local key and peer together or leave both alone.
    pub fn exchange(
        &self,
        link: Connection,
        tv: Option<SharedTv<'_>>,
        hub: Option<&Model>,
        store: impl FnOnce(&[u8; 32], &Peer) -> Result<()>,
    ) -> Result<Peer, Failed> {
        self.exchange_while(link, tv, hub, &|| true, store)
    }

    fn exchange_while(
        &self,
        link: Connection,
        tv: Option<SharedTv<'_>>,
        hub: Option<&Model>,
        running: &impl Fn() -> bool,
        store: impl FnOnce(&[u8; 32], &Peer) -> Result<()>,
    ) -> Result<Peer, Failed> {
        if link.role() != Role::Shows {
            return Err(Failed::ConnectionLost);
        }
        let first = link.receive_while(running).map_err(link_lost)?;
        let mut attempt = match self.begin(&first) {
            Ok(attempt) => attempt,
            Err(Failed::NoLongerValid) => return rejected(&link, INVALID, running),
            Err(e) => return Err(e),
        };
        let (pake, second) = start(&link, &self.code);
        let Ok(shared) = pake.finish(&first).map(Zeroizing::new) else {
            return rejected(&link, attempt.wrong(), running);
        };
        link.send_while(&second, running).map_err(link_lost)?;
        let (mut noise, receipt) = handshake(&link, &shared, &first, &second).map_err(lost)?;

        let hello = link.receive_while(running).map_err(link_lost)?;
        if !check_noise(&mut noise, &hello) {
            return rejected(&link, attempt.wrong(), running);
        }
        send_noise(&link, &mut noise, running).map_err(link_lost)?;
        let mut noise = noise.into_transport_mode().map_err(lost)?;
        let ready = receive_sealed(&link, &mut noise, false, running)?;
        if constant_time::verify_slices_are_equal(&ready, READY).is_err() {
            return rejected(&link, attempt.wrong(), running);
        }

        // Only one authenticated attempt may send settings, even if both
        // peers know the code and arrive before the offer ends.
        if !attempt.claim() {
            return rejected(&link, INVALID, running);
        }
        let mut settings = Settings {
            clipboard_key: [0; 32],
            tv_host: tv.map(|(host, _)| host.to_owned()),
            tv_name: tv.and_then(|(_, name)| name).map(str::to_owned),
            hub: hub.cloned(),
            name: link.own_name().to_owned(),
        };
        random(&mut settings.clipboard_key).map_err(lost)?;
        let body = Zeroizing::new(serde_json::to_vec(&settings).map_err(lost)?);
        if !running() {
            return Err(Failed::Cancelled);
        }
        // Once settings are sent, the joiner can save them at any moment.
        // Wait for its acknowledgment even if our code screen has closed.
        send_sealed(&link, &mut noise, &body, &|| true).map_err(lost)?;
        let ack = receive_sealed(&link, &mut noise, false, &|| true)?;
        constant_time::verify_slices_are_equal(&ack, STORED).map_err(lost)?;
        self.state().remaining = 0;
        store(&settings.clipboard_key, link.peer()).map_err(|_| Failed::CouldNotStore)?;
        attempt.finish(link.peer().name.clone());
        // The receipt carries no settings. It lets the joiner undo its save
        // when the connection breaks before we receive the acknowledgment.
        let _ = link.send(hmac::sign(&receipt, COMMITTED).as_ref());
        Ok(link.into_peer())
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn expired(&self) -> bool {
        (self.clock)().saturating_duration_since(self.started) >= LIFETIME
    }

    fn begin(&self, first: &[u8]) -> Result<Attempt<'_>, Failed> {
        let mut state = self.state();
        if self.expired() || state.done.is_some() || state.remaining == 0 || state.sending {
            return Err(Failed::NoLongerValid);
        }
        if first.len() != PAKE_SIZE || first[0] != b'A' {
            return Err(Failed::ConnectionLost);
        }
        state.remaining -= 1;
        state.active += 1;
        Ok(Attempt {
            offer: self,
            claimed: false,
        })
    }
}

struct Attempt<'a> {
    offer: &'a Offer,
    claimed: bool,
}

impl Attempt<'_> {
    fn wrong(&self) -> u8 {
        let mut state = self.offer.state();
        state.wrong = true;
        state.remaining
    }

    fn claim(&mut self) -> bool {
        let mut state = self.offer.state();
        if state.done.is_some() || state.sending || self.offer.expired() {
            return false;
        }
        state.sending = true;
        self.claimed = true;
        true
    }

    fn finish(&self, name: String) {
        self.offer.state().done = Some(name);
    }
}

impl Drop for Attempt<'_> {
    fn drop(&mut self) {
        let mut state = self.offer.state();
        state.active -= 1;
        if self.claimed {
            state.sending = false;
        }
    }
}

/// Keep one join for each entry of the code, including any discovery retries.
/// It spends at most one attempt per advertised offer, and at most three total.
pub struct Join {
    code: Code,
    tried: Vec<[u8; 16]>,
    done: bool,
}

impl Join {
    pub fn new(code: Code) -> Self {
        Self {
            code,
            tried: Vec::new(),
            done: false,
        }
    }

    /// Searches up to 15 seconds for the first peer in case the system asks
    /// for local network access, then up to five seconds between attempts.
    /// The cancellation callback is polled until we start saving settings.
    pub fn find<R: FnOnce()>(
        &mut self,
        name: &str,
        host: &str,
        cancelled: impl Fn() -> bool,
        mut store: impl FnMut(Settings, &Peer) -> Result<R>,
    ) -> Result<Peer> {
        if self.done || self.tried.len() == usize::from(TRIES) {
            return Err(Failed::NoLongerValid.into());
        }
        if cancelled() {
            return Err(Failed::Cancelled.into());
        }
        let mut nearby = Nearby::advertise(Role::Joins, name, host)?;
        let mut failure = Failed::NotFound;
        let mut wait = FIRST_SEARCH;
        while self.tried.len() < usize::from(TRIES) {
            let found = nearby.find(wait, &self.tried, &cancelled);
            if cancelled() {
                return Err(Failed::Cancelled.into());
            }
            let Some(link) = found? else {
                break;
            };
            wait = TIMEOUT;
            match self.exchange_while(link, &|| !cancelled(), &mut store) {
                Ok(peer) => return Ok(peer),
                Err(e @ (Failed::CouldNotStore | Failed::Cancelled)) => return Err(e.into()),
                Err(e) => failure = prefer_failure(failure, e),
            }
        }
        Err(failure.into())
    }

    /// Stores the settings before acknowledging. The callback returns an undo
    /// action for a failed exchange and must leave settings alone on error.
    /// If the receipt is lost after the offer saves, the offer can still have
    /// the new key. There is no atomic commit across a dropped TCP connection.
    pub fn exchange<R: FnOnce()>(
        &mut self,
        link: Connection,
        store: impl FnOnce(Settings, &Peer) -> Result<R>,
    ) -> Result<Peer, Failed> {
        self.exchange_while(link, &|| true, store)
    }

    fn exchange_while<R: FnOnce()>(
        &mut self,
        link: Connection,
        running: &impl Fn() -> bool,
        store: impl FnOnce(Settings, &Peer) -> Result<R>,
    ) -> Result<Peer, Failed> {
        if !running() {
            return Err(Failed::Cancelled);
        }
        if link.role() != Role::Joins {
            return Err(Failed::ConnectionLost);
        }
        let id = link.session_id();
        if self.done || self.tried.len() >= usize::from(TRIES) || self.tried.contains(&id) {
            return Err(Failed::NoLongerValid);
        }
        self.tried.push(id);

        let (pake, first) = start(&link, &self.code);
        link.send_while(&first, running).map_err(link_lost)?;
        let second = link.receive_while(running).map_err(link_lost)?;
        let shared = Zeroizing::new(pake.finish(expected(&second)?).map_err(lost)?);
        let (mut noise, receipt) = handshake(&link, &shared, &first, &second).map_err(lost)?;
        send_noise(&link, &mut noise, running).map_err(link_lost)?;
        if !check_noise(
            &mut noise,
            expected(&link.receive_while(running).map_err(link_lost)?)?,
        ) {
            return Err(Failed::ConnectionLost);
        }
        let mut noise = noise.into_transport_mode().map_err(lost)?;
        send_sealed(&link, &mut noise, READY, running).map_err(link_lost)?;
        let frame = receive_sealed(&link, &mut noise, true, running)?;
        let settings: Settings = serde_json::from_slice(&frame).map_err(lost)?;
        if settings.name != link.peer().name {
            return Err(Failed::ConnectionLost);
        }
        let peer = link.peer();
        if !running() {
            return Err(Failed::Cancelled);
        }
        let undo = store(settings, peer).map_err(|_| Failed::CouldNotStore)?;
        let committed = send_sealed(&link, &mut noise, STORED, &|| true)
            .and_then(|()| link.receive())
            .is_ok_and(|tag| hmac::verify(&receipt, COMMITTED, &tag).is_ok());
        if !committed {
            undo();
            return Err(Failed::ConnectionLost);
        }
        self.done = true;
        Ok(link.into_peer())
    }
}

fn prefer_failure(old: Failed, new: Failed) -> Failed {
    match (old, new) {
        (_, Failed::Wrong { .. }) => new,
        (Failed::Wrong { .. }, _) => old,
        (_, Failed::NoLongerValid) | (Failed::NotFound, _) => new,
        _ => old,
    }
}

pub(crate) fn random(bytes: &mut [u8]) -> Result<()> {
    rand::fill(bytes).map_err(|_| anyhow!("Could not obtain secure random bytes"))
}

fn start(link: &Connection, code: &Code) -> (Spake2<Ed25519Group>, Vec<u8>) {
    let (joins, shows) = link.names();
    let joins = Identity::new(format!("HubClip/{VERSION}/joins/{joins}").as_bytes());
    let shows = Identity::new(format!("HubClip/{VERSION}/shows/{shows}").as_bytes());
    let password = Password::new(code.digits());
    match link.role() {
        Role::Joins => Spake2::start_a(&password, &joins, &shows),
        Role::Shows => Spake2::start_b(&password, &joins, &shows),
    }
}

fn handshake(
    link: &Connection,
    shared: &[u8],
    first: &[u8],
    second: &[u8],
) -> Result<(HandshakeState, hmac::Key)> {
    let mut transcript = digest::Context::new(&digest::SHA256);
    transcript.update(b"HubClip pairing transcript\0");
    for frame in link.transcript().into_iter().chain([first, second]) {
        transcript.update(&(frame.len() as u16).to_be_bytes());
        transcript.update(frame);
    }
    let prologue = transcript.finish();
    let salt = hkdf::Salt::new(hkdf::HKDF_SHA256, prologue.as_ref());
    let prk = salt.extract(shared);
    let derive = |label: &[u8]| -> Result<Zeroizing<[u8; 32]>> {
        let mut key = Zeroizing::new([0; 32]);
        prk.expand(&[label], hkdf::HKDF_SHA256)
            .and_then(|value| value.fill(key.as_mut()))
            .map_err(|_| anyhow!("Could not derive a pairing key"))?;
        Ok(key)
    };
    let psk = derive(b"HubClip pairing Noise NNpsk0")?;
    let receipt = derive(b"HubClip pairing receipt HMAC-SHA256")?;
    let builder = Builder::new(NOISE.parse()?)
        .prologue(prologue.as_ref())?
        .psk(0, &psk)?;
    let noise = match link.role() {
        Role::Joins => builder.build_initiator()?,
        Role::Shows => builder.build_responder()?,
    };
    Ok((noise, hmac::Key::new(hmac::HMAC_SHA256, receipt.as_ref())))
}

fn send_noise(
    link: &Connection,
    noise: &mut HandshakeState,
    running: &impl Fn() -> bool,
) -> Result<()> {
    let mut frame = [0; NOISE_SIZE];
    let len = noise.write_message(&[], &mut frame)?;
    link.send_while(&frame[..len], running)
}

fn check_noise(noise: &mut HandshakeState, frame: &[u8]) -> bool {
    frame.len() == NOISE_SIZE && matches!(noise.read_message(frame, &mut []), Ok(0))
}

fn send_sealed(
    link: &Connection,
    noise: &mut TransportState,
    data: &[u8],
    running: &impl Fn() -> bool,
) -> Result<()> {
    ensure!(
        data.len() <= crate::nearby::MAX_FRAME - 16,
        "Pairing settings are too large"
    );
    let mut frame = vec![0; data.len() + 16];
    let len = noise.write_message(data, &mut frame)?;
    link.send_while(&frame[..len], running)
}

fn receive_sealed(
    link: &Connection,
    noise: &mut TransportState,
    allow_status: bool,
    running: &impl Fn() -> bool,
) -> Result<Zeroizing<Vec<u8>>, Failed> {
    let frame = link.receive_while(running).map_err(link_lost)?;
    let mut data = Zeroizing::new(vec![0; frame.len()]);
    let sealed = if allow_status {
        expected(&frame)?
    } else {
        &frame
    };
    let len = noise.read_message(sealed, &mut data).map_err(lost)?;
    data.truncate(len);
    Ok(data)
}

// Until Noise has authenticated a peer, these single-byte replies are only
// progress hints. No success can be reported without the sealed exchange.
fn expected(frame: &[u8]) -> Result<&[u8], Failed> {
    match frame {
        [INVALID] => Err(Failed::NoLongerValid),
        [tries_left] if *tries_left < TRIES => Err(Failed::Wrong {
            tries_left: *tries_left,
        }),
        _ => Ok(frame),
    }
}

fn rejected(link: &Connection, status: u8, running: &impl Fn() -> bool) -> Result<Peer, Failed> {
    link.send_while(&[status], running).map_err(link_lost)?;
    match expected(&[status]) {
        Err(e) => Err(e),
        Ok(_) => Err(Failed::ConnectionLost),
    }
}

fn link_lost(error: anyhow::Error) -> Failed {
    error.downcast::<Failed>().unwrap_or(Failed::ConnectionLost)
}

fn lost(_: impl Sized) -> Failed {
    Failed::ConnectionLost
}

impl fmt::Debug for Offer {
    fn fmt(&self, _: &mut fmt::Formatter<'_>) -> fmt::Result {
        Ok(())
    }
}

impl fmt::Debug for Join {
    fn fmt(&self, _: &mut fmt::Formatter<'_>) -> fmt::Result {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::nearby::tests::links;
    use std::sync::Barrier;
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
    use std::sync::mpsc;
    use std::thread;

    const RIGHT: &str = "001247";
    const WRONG: &str = "009813";
    const NAMES: (&str, &str) = ("Pine", "Cedar");
    const WIRE_ORDER: [Role; 8] = [
        Role::Joins,
        Role::Shows, // SPAKE2
        Role::Joins,
        Role::Shows, // Noise
        Role::Joins,
        Role::Shows, // Ready and settings
        Role::Joins,
        Role::Shows, // Stored and receipt
    ];

    fn offer() -> Offer {
        Offer::from_code(Code::parse(RIGHT).unwrap(), Instant::now).unwrap()
    }

    fn try_code(offer: &Offer, digits: &str) -> (Result<Peer, Failed>, Result<Peer, Failed>) {
        let (show, join, _) = links(offer.session, NAMES, false);
        thread::scope(|task| {
            let show = task.spawn(|| offer.exchange(show, None, None, |_, _| Ok(())));
            let join = Join::new(Code::parse(digits).unwrap()).exchange(join, |_, _| Ok(|| {}));
            (show.join().unwrap(), join)
        })
    }

    #[test]
    fn the_right_code_saves_the_same_fresh_key_and_only_the_requested_settings() {
        let offer = offer();
        let (show, join, _) = links(offer.session, NAMES, false);
        let order = Mutex::new(Vec::new());
        let hub = Model::default();
        thread::scope(|task| {
            let show = task.spawn(|| {
                offer.exchange(
                    show,
                    Some(("192.0.2.30", Some("Den TV"))),
                    Some(&hub),
                    |key, peer| {
                        assert_eq!(peer.name, "Pine");
                        order.lock().unwrap().push(*key);
                        Ok(())
                    },
                )
            });
            let peer = Join::new(Code::parse(RIGHT).unwrap())
                .exchange(join, |settings, peer| {
                    assert_eq!(settings.name, "Cedar");
                    assert_eq!(settings.tv_host.as_deref(), Some("192.0.2.30"));
                    assert_eq!(settings.tv_name.as_deref(), Some("Den TV"));
                    assert_eq!(settings.hub.as_ref(), Some(&hub));
                    assert_eq!(peer.name, "Cedar");
                    let keys = &mut *order.lock().unwrap();
                    assert!(keys.is_empty());
                    keys.push(settings.clipboard_key);
                    let names: serde_json::Value = serde_json::to_value(&settings).unwrap();
                    assert_eq!(names.as_object().unwrap().len(), 5);
                    Ok(|| panic!("successful settings must remain stored"))
                })
                .unwrap();
            assert_eq!(peer.connector, Role::Joins);
            show.join().unwrap().unwrap();
        });
        let keys = order.into_inner().unwrap();
        assert_eq!(keys.len(), 2);
        assert!(constant_time::verify_slices_are_equal(&keys[0], &keys[1]).is_ok());
        assert!(constant_time::verify_slices_are_equal(&keys[0], &[0; 32]).is_err());
        assert_eq!(offer.status(), Status::Done("Pine".into()));
        assert_eq!(try_code(&offer, RIGHT).1, Err(Failed::NoLongerValid));
    }

    #[test]
    fn an_expired_code_gives_the_same_reply_as_a_used_one() {
        let now = Instant::now();
        let seconds = AtomicU64::new(0);
        let offer = Offer::from_code(Code::parse(RIGHT).unwrap(), move || {
            now + Duration::from_secs(seconds.fetch_add(600, Ordering::Relaxed))
        })
        .unwrap();
        assert_eq!(offer.status(), Status::Expired);
        assert_eq!(try_code(&offer, RIGHT).1, Err(Failed::NoLongerValid));
    }

    #[test]
    fn three_wrong_codes_end_the_offer() {
        let offer = offer();
        assert_eq!(offer.status(), Status::Waiting);
        for tries_left in (0..3).rev() {
            let wrong = Err(Failed::Wrong { tries_left });
            assert_eq!(try_code(&offer, WRONG), (wrong.clone(), wrong));
            let status = if tries_left == 0 {
                Status::UsedUp
            } else {
                Status::Wrong { tries_left }
            };
            assert_eq!(offer.status(), status);
        }
        assert_eq!(try_code(&offer, RIGHT).1, Err(Failed::NoLongerValid));
    }

    #[test]
    fn parallel_wrong_codes_share_the_same_three_tries() {
        let offer = &offer();
        let barrier = &Barrier::new(5);
        thread::scope(|task| {
            let attempts: Vec<_> = (0..5)
                .map(|_| {
                    task.spawn(|| {
                        barrier.wait();
                        try_code(offer, WRONG).1
                    })
                })
                .collect();
            let answers: Vec<_> = attempts.into_iter().map(|a| a.join().unwrap()).collect();
            assert_eq!(
                answers
                    .iter()
                    .filter(|a| matches!(a, Err(Failed::Wrong { .. })))
                    .count(),
                3
            );
            assert_eq!(
                answers
                    .iter()
                    .filter(|a| **a == Err(Failed::NoLongerValid))
                    .count(),
                2
            );
        });
        assert_eq!(offer.status(), Status::UsedUp);
    }

    #[test]
    fn a_joiner_spends_at_most_one_try_on_an_offer_and_three_in_total() {
        let mut join = Join::new(Code::parse(WRONG).unwrap());
        let old = offer();
        let mut attempt = |offer: &Offer| {
            let (show, link, _) = links(offer.session, NAMES, false);
            thread::scope(|task| {
                let show =
                    task.spawn(|| offer.exchange(show, None, None, |_, _| panic!("wrong code")));
                let result = join.exchange(link, |_, _| -> Result<fn()> { panic!("wrong code") });
                let _ = show.join().unwrap();
                result
            })
        };
        assert_eq!(attempt(&old), Err(Failed::Wrong { tries_left: 2 }));
        assert_eq!(attempt(&old), Err(Failed::NoLongerValid));
        assert_eq!(old.status(), Status::Wrong { tries_left: 2 });
        assert_eq!(attempt(&offer()), Err(Failed::Wrong { tries_left: 2 }));
        assert_eq!(attempt(&offer()), Err(Failed::Wrong { tries_left: 2 }));
        let another = offer();
        assert_eq!(attempt(&another), Err(Failed::NoLongerValid));
        assert_eq!(another.status(), Status::Waiting);
    }

    #[test]
    fn swapped_or_edited_names_prevent_key_confirmation() {
        for names in [("Cedar", "Pine"), ("Birch", "Cedar"), ("Pine", "Birch")] {
            let offer = offer();
            let (show, join, _) = links(offer.session, names, false);
            thread::scope(|task| {
                let show =
                    task.spawn(|| offer.exchange(show, None, None, |_, _| panic!("unproved key")));
                let join =
                    Join::new(Code::parse(RIGHT).unwrap()).exchange(join, |_, _| -> Result<fn()> {
                        panic!("unproved key");
                    });
                assert!(matches!(join, Err(Failed::Wrong { .. })));
                assert!(matches!(show.join().unwrap(), Err(Failed::Wrong { .. })));
            });
        }
    }

    #[test]
    fn a_break_before_the_offer_receives_the_ack_leaves_both_stores_as_they_were() {
        for passed in 0..=6 {
            let offer = offer();
            let (show, join, relay) = links(offer.session, NAMES, true);
            let relay = relay.unwrap();
            let before = [77; 32];
            let stored = &Mutex::new(before);
            thread::scope(|task| {
                let show = task
                    .spawn(|| offer.exchange(show, None, None, |_, _| panic!("no acknowledgment")));
                let join = task.spawn(|| {
                    Join::new(Code::parse(RIGHT).unwrap()).exchange(join, |settings, _| {
                        *stored.lock().unwrap() = settings.clipboard_key;
                        Ok(move || *stored.lock().unwrap() = before)
                    })
                });
                for from in WIRE_ORDER.into_iter().take(passed) {
                    relay.forward(from, |_| {});
                }
                drop(relay);
                assert_eq!(show.join().unwrap(), Err(Failed::ConnectionLost));
                assert_eq!(join.join().unwrap(), Err(Failed::ConnectionLost));
            });
            assert_eq!(*stored.lock().unwrap(), before);
            assert_eq!(offer.state().remaining, if passed == 0 { 3 } else { 2 });
        }
    }

    #[test]
    fn a_break_after_settings_spends_one_try_and_the_next_key_is_different() {
        for wrong_first in [false, true] {
            let offer = offer();
            if wrong_first {
                assert_eq!(
                    try_code(&offer, WRONG).1,
                    Err(Failed::Wrong { tries_left: 2 })
                );
            }
            let (show, join, relay) = links(offer.session, NAMES, true);
            let relay = relay.unwrap();
            let (saved, observed) = mpsc::channel();
            thread::scope(|task| {
                let show = task
                    .spawn(|| offer.exchange(show, None, None, |_, _| panic!("no acknowledgment")));
                let join = task.spawn(|| {
                    Join::new(Code::parse(RIGHT).unwrap()).exchange(join, |settings, _| {
                        saved.send(settings.clipboard_key).unwrap();
                        Ok(|| {})
                    })
                });
                for from in WIRE_ORDER.into_iter().take(6) {
                    relay.forward(from, |_| {});
                }
                // Let the joiner save, then lose its acknowledgment in transit.
                relay.receive(Role::Joins).unwrap();
                drop(relay);
                assert_eq!(join.join().unwrap(), Err(Failed::ConnectionLost));
                assert_eq!(show.join().unwrap(), Err(Failed::ConnectionLost));
            });
            let abandoned_key = observed.try_recv().unwrap();
            if wrong_first {
                assert_eq!(
                    try_code(&offer, WRONG).1,
                    Err(Failed::Wrong { tries_left: 0 })
                );
                assert_eq!(try_code(&offer, RIGHT).1, Err(Failed::NoLongerValid));
            } else {
                assert_eq!(
                    try_code(&offer, WRONG).1,
                    Err(Failed::Wrong { tries_left: 1 })
                );
                let (show, join, _) = links(offer.session, NAMES, false);
                thread::scope(|task| {
                    let show = task.spawn(|| {
                        offer.exchange(show, None, None, |key, _| {
                            assert_ne!(*key, abandoned_key);
                            Ok(())
                        })
                    });
                    Join::new(Code::parse(RIGHT).unwrap())
                        .exchange(join, |settings, _| {
                            assert_ne!(settings.clipboard_key, abandoned_key);
                            Ok(|| {})
                        })
                        .unwrap();
                    show.join().unwrap().unwrap();
                });
                assert_eq!(try_code(&offer, RIGHT).1, Err(Failed::NoLongerValid));
            }
        }
    }

    #[test]
    fn cancellation_interrupts_a_waiting_exchange_at_each_pre_store_read() {
        for (role, passed) in [
            (Role::Shows, 0),
            (Role::Joins, 1),
            (Role::Shows, 2),
            (Role::Joins, 3),
            (Role::Shows, 4),
            (Role::Joins, 5),
        ] {
            let offer = offer();
            let (show, join, relay) = links(offer.session, NAMES, true);
            let relay = relay.unwrap();
            let cancelled = AtomicBool::new(false);
            let (send, result) = mpsc::channel();
            thread::scope(|task| {
                let show = task.spawn(|| {
                    let answer = offer.exchange_while(
                        show,
                        None,
                        None,
                        &|| role != Role::Shows || !cancelled.load(Ordering::Relaxed),
                        |_, _| panic!("a cancelled exchange must not save"),
                    );
                    if role == Role::Shows {
                        send.send(answer).unwrap();
                    }
                });
                let join = task.spawn(|| {
                    let answer = Join::new(Code::parse(RIGHT).unwrap()).exchange_while(
                        join,
                        &|| role != Role::Joins || !cancelled.load(Ordering::Relaxed),
                        |_, _| -> Result<fn()> { panic!("a cancelled exchange must not save") },
                    );
                    if role == Role::Joins {
                        send.send(answer).unwrap();
                    }
                });
                for from in WIRE_ORDER.into_iter().take(passed) {
                    relay.forward(from, |_| {});
                }
                cancelled.store(true, Ordering::Relaxed);
                let answer = result.recv_timeout(Duration::from_secs(1));
                drop(relay); // Keep the network stalled until the operation itself returns.
                assert_eq!(answer.unwrap(), Err(Failed::Cancelled));
                show.join().unwrap();
                join.join().unwrap();
            });
        }
    }

    #[test]
    fn cancelling_after_the_joiner_saves_still_completes_both_stores() {
        let offer = offer();
        let (show, join, relay) = links(offer.session, NAMES, true);
        let relay = relay.unwrap();
        let cancelled = AtomicBool::new(false);
        let running = || !cancelled.load(Ordering::Relaxed);
        thread::scope(|task| {
            let show = task.spawn(|| {
                offer.exchange_while(show, None, None, &running, |_, _| {
                    assert!(cancelled.load(Ordering::Relaxed));
                    Ok(())
                })
            });
            let join = task.spawn(|| {
                Join::new(Code::parse(RIGHT).unwrap()).exchange_while(join, &running, |_, _| {
                    cancelled.store(true, Ordering::Relaxed);
                    Ok(|| panic!("cancellation must not undo a completed save"))
                })
            });
            for from in WIRE_ORDER {
                relay.forward(from, |_| {});
            }
            show.join().unwrap().unwrap();
            join.join().unwrap().unwrap();
        });
        assert_eq!(offer.status(), Status::Done("Pine".into()));
    }

    #[test]
    fn expiry_between_spake_and_ready_sends_only_the_invalid_status() {
        let now = Instant::now();
        let elapsed = std::sync::Arc::new(AtomicU64::new(0));
        let clock = elapsed.clone();
        let offer = Offer::from_code(Code::parse(RIGHT).unwrap(), move || {
            now + Duration::from_secs(clock.load(Ordering::Relaxed))
        })
        .unwrap();
        let (show, join, relay) = links(offer.session, NAMES, true);
        let relay = relay.unwrap();
        thread::scope(|task| {
            let show = task.spawn(|| offer.exchange(show, None, None, |_, _| panic!("expired")));
            let join = task.spawn(|| {
                Join::new(Code::parse(RIGHT).unwrap())
                    .exchange(join, |_, _| -> Result<fn()> { panic!("expired") })
            });
            for from in WIRE_ORDER.into_iter().take(2) {
                relay.forward(from, |_| {});
            }
            elapsed.store(LIFETIME.as_secs(), Ordering::Relaxed);
            for from in WIRE_ORDER.into_iter().skip(2).take(3) {
                relay.forward(from, |_| {});
            }
            assert_eq!(relay.forward(Role::Shows, |_| {}), [INVALID]);
            assert!(relay.receive(Role::Shows).is_err());
            assert_eq!(show.join().unwrap(), Err(Failed::NoLongerValid));
            assert_eq!(join.join().unwrap(), Err(Failed::NoLongerValid));
        });
    }

    #[test]
    fn changed_and_replayed_settings_frames_never_reach_the_store() {
        let mut recorded = Vec::new();
        for run in 0..3 {
            let offer = offer();
            let (show, join, relay) = links(offer.session, NAMES, true);
            let relay = relay.unwrap();
            thread::scope(|task| {
                let show = task.spawn(|| offer.exchange(show, None, None, |_, _| Ok(())));
                let join = task.spawn(|| {
                    Join::new(Code::parse(RIGHT).unwrap()).exchange(join, |_, _| {
                        assert_eq!(run, 0);
                        Ok(|| {})
                    })
                });
                for (index, from) in WIRE_ORDER.into_iter().enumerate() {
                    let sent = relay.forward(from, |frame| {
                        if index == 5 && run == 1 {
                            frame[0] ^= 1;
                        } else if index == 5 && run == 2 {
                            frame.clone_from(&recorded);
                        }
                    });
                    if index == 5 {
                        if run == 0 {
                            recorded = sent;
                        } else {
                            break;
                        }
                    }
                }
                drop(relay);
                assert_eq!(show.join().unwrap().is_ok(), run == 0);
                assert_eq!(join.join().unwrap().is_ok(), run == 0);
            });
        }
    }

    #[test]
    fn garbage_before_spake_does_not_spend_a_try() {
        let offer = offer();
        let (show, join, _) = links(offer.session, NAMES, false);
        join.send(b"garbage").unwrap();
        assert_eq!(
            offer.exchange(show, None, None, |_, _| Ok(())),
            Err(Failed::ConnectionLost)
        );
        assert_eq!(offer.state().remaining, TRIES);
    }

    #[test]
    fn debug_and_errors_omit_the_code_and_key() {
        let offer = offer();
        let join = Join::new(Code::parse(RIGHT).unwrap());
        let settings = Settings {
            clipboard_key: [123; 32],
            tv_host: None,
            tv_name: None,
            hub: None,
            name: "Cedar".into(),
        };
        assert_eq!(
            format!("{:?}{offer:?}{join:?}{settings:?}", offer.code()),
            ""
        );
        assert_eq!(
            Code::parse("001247oops").unwrap_err().to_string(),
            "Enter six digits"
        );
        let (show, link, _) = links(offer.session, NAMES, false);
        thread::scope(|task| {
            let show =
                task.spawn(|| offer.exchange(show, None, None, |_, _| panic!("save failed")));
            let err = Join::new(Code::parse(RIGHT).unwrap())
                .exchange(link, |_, _| -> Result<fn()> {
                    Err(anyhow!("private error {RIGHT}"))
                })
                .unwrap_err();
            assert_eq!(err.to_string(), "Could not save pairing settings");
            assert_eq!(show.join().unwrap(), Err(Failed::ConnectionLost));
        });
    }
}
