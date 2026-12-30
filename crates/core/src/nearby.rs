//! Finds the other wizard and picks a TCP connection in whichever direction works.

use crate::discover::visible_name_char;
use crate::nearby_host::SyncHost;
use crate::pairing::{Failed, random};
use crate::socket_io::{self, TransferError};
use anyhow::{Result, anyhow, bail, ensure};
use mdns_sd::{
    HostnameResolutionEvent, IfKind, IfPredicate, Receiver, ResolvedService, ScopedIp,
    ServiceDaemon, ServiceEvent, ServiceInfo,
};
use serde::{Deserialize, Serialize};
use std::io::{self, Read, Write};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{OnceLock, mpsc};
use std::thread;
use std::time::{Duration, Instant};

pub const SERVICE: &str = "_hubclip._tcp.local.";
/// Not `SERVICE`: a wizard must not take a linked computer for one that pairs.
const LINK_SERVICE: &str = "_hubclip-link._tcp.local.";
/// The one after the clipboard's own, which may be in use while pairing.
const PORT: u16 = crate::sync::PORT + 1;
pub(crate) const VERSION: &str = "1";
pub(crate) const TIMEOUT: Duration = Duration::from_secs(5);
pub(crate) const MAX_FRAME: usize = 4096;
pub(crate) const POLL: Duration = Duration::from_millis(25);
const DIAL: Duration = Duration::from_millis(300);
/// For a name, in milliseconds.
const LOOK_UP: u64 = 1500;
const SLOTS_PER_DIRECTION: usize = 2;
const MAX_TARGETS: usize = 32;
const SELECTED: &[u8] = &[1];

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    Shows,
    Joins,
}

impl Role {
    fn as_str(self) -> &'static str {
        match self {
            Self::Shows => "shows",
            Self::Joins => "joins",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Peer {
    pub name: String,
    pub connector: Role,
    /// Only the side that connected needs an address for clipboard sync.
    pub sync_host: Option<String>,
    /// Where that name was when they paired, for when it cannot be found.
    pub sync_address: Option<Ipv4Addr>,
}

#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Hello {
    version: String,
    role: Role,
    name: String,
    session: [u8; 16],
}

impl Hello {
    fn new(role: Role, name: &str, session: [u8; 16]) -> Result<Self> {
        ensure!(valid_name(name), "Invalid computer name");
        Ok(Self {
            version: VERSION.into(),
            role,
            name: name.into(),
            session,
        })
    }

    fn accepts(&self, other: &Self, excluded: &[[u8; 16]]) -> bool {
        other.version == VERSION
            && self.role != other.role
            && self.session != other.session
            && !excluded.contains(&other.session)
            && valid_name(&other.name)
    }
}

fn valid_name(name: &str) -> bool {
    !name.trim().is_empty() && name.len() <= 120 && name.chars().all(visible_name_char)
}

fn lan(ip: IpAddr) -> bool {
    matches!(ip, IpAddr::V4(ip) if ip.is_private() || ip.is_link_local())
}

fn eligible(ip: IpAddr) -> bool {
    lan(ip) || (cfg!(test) && matches!(ip, IpAddr::V4(ip) if ip.is_loopback()))
}

pub(crate) fn local_host(host: &str) -> Option<&str> {
    let name = host.strip_suffix('.').unwrap_or(host);
    let (label, domain) = name.rsplit_once('.')?;
    if !domain.eq_ignore_ascii_case("local") {
        return None;
    }
    (label.len() <= 63
        && label.starts_with(|c: char| c.is_ascii_alphanumeric())
        && label.ends_with(|c: char| c.is_ascii_alphanumeric())
        && label
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'-'))
    .then_some(name)
}

/// Whether this is Linux without Avahi, as servers are. Nobody there finds or
/// answers for `.local` names.
pub(crate) fn linux_without_names() -> bool {
    cfg!(target_os = "linux") && !Path::new("/run/avahi-daemon/socket").exists()
}

/// Asks the local network for a `.local` name.
pub(crate) fn look_up(host: &str) -> Option<Ipv4Addr> {
    let daemon = ServiceDaemon::new().ok()?;
    let found = daemon
        .disable_interface(IfKind::IPv6)
        .and_then(|()| daemon.resolve_hostname(&format!("{host}."), Some(LOOK_UP)))
        .ok()
        .and_then(|events| {
            events.iter().find_map(|event| match event {
                HostnameResolutionEvent::AddressesFound(_, found) => {
                    found.iter().find_map(|ip| match ip {
                        ScopedIp::V4(ip) => Some(*ip.addr()).filter(|ip| eligible((*ip).into())),
                        _ => None,
                    })
                }
                _ => None,
            })
        });
    let _ = daemon.shutdown();
    found
}

/// Answers for this computer's name on the local network until it is dropped.
/// The other computer keeps that name, and Windows does not answer for it.
pub(crate) struct HostName {
    daemon: ServiceDaemon,
    fullname: String,
}

impl HostName {
    pub(crate) fn answer(host: &str, port: u16) -> Result<Self> {
        let host = local_host(host).ok_or_else(|| anyhow!("Expected a .local hostname"))?;
        let label = host.split('.').next().unwrap_or(host);
        let mut service = ServiceInfo::new(
            LINK_SERVICE,
            label,
            &format!("{host}."),
            "",
            port,
            &[("version", VERSION)][..],
        )
        .map_err(|_| anyhow!("Could not describe this computer's name"))?
        .enable_addr_auto();
        // The name is the computer's own. Probing could end in another one,
        // which the other computer does not know.
        service.set_requires_probe(false);
        service.set_interfaces(vec![IfKind::Predicate(IfPredicate::new(|iface| {
            lan(iface.ip())
        }))]);
        let fullname = service.get_fullname().to_owned();
        let daemon = ServiceDaemon::new()
            .map_err(|_| anyhow!("Could not answer for this computer's name"))?;
        let name = Self { daemon, fullname };
        name.daemon
            .disable_interface(IfKind::IPv6)
            .and_then(|()| name.daemon.register(service))
            .map_err(|_| anyhow!("Could not answer for this computer's name"))?;
        Ok(name)
    }
}

impl Drop for HostName {
    fn drop(&mut self) {
        if let Ok(withdrawn) = self.daemon.unregister(&self.fullname) {
            let _ = withdrawn.recv_timeout(DIAL);
        }
        let _ = self.daemon.shutdown();
    }
}

/// Owns the listener and advertisement. Dropping it withdraws the service.
pub struct Nearby {
    endpoint: Endpoint,
    daemon: ServiceDaemon,
    events: Receiver<ServiceEvent>,
    fullname: String,
    targets: Vec<Target>,
}

impl Nearby {
    /// The hostname is this computer's name on the local network, ending in .local.
    pub fn advertise(role: Role, name: &str, host: &str) -> Result<Self> {
        let mut session = [0; 16];
        random(&mut session)?;
        Self::advertise_session(role, name, host, session)
    }

    pub(crate) fn advertise_session(
        role: Role,
        name: &str,
        host: &str,
        session: [u8; 16],
    ) -> Result<Self> {
        let hello = Hello::new(role, name, session)?;
        let host = local_host(host).ok_or_else(|| anyhow!("Expected a .local hostname"))?;
        // Any port does, as the other computer is told which. A fixed one can be
        // let through a firewall.
        let listener = TcpListener::bind((Ipv4Addr::UNSPECIFIED, PORT))
            .or_else(|_| TcpListener::bind((Ipv4Addr::UNSPECIFIED, 0)))?;
        let port = listener.local_addr()?.port();
        listener.set_nonblocking(true)?;
        let session: String = hello.session.iter().map(|n| format!("{n:02x}")).collect();
        let mut service = ServiceInfo::new(
            SERVICE,
            &session,
            &format!("{host}."),
            "",
            port,
            &[
                ("version", VERSION),
                ("role", role.as_str()),
                ("name", name),
                ("session", &session),
            ][..],
        )
        .map_err(|_| anyhow!("Could not describe the nearby pairing service"))?
        .enable_addr_auto();
        service.set_interfaces(vec![IfKind::Predicate(IfPredicate::new(|iface| {
            lan(iface.ip())
        }))]);
        let daemon =
            ServiceDaemon::new().map_err(|_| anyhow!("Could not start nearby discovery"))?;
        let fullname = service.get_fullname().to_owned();
        let events = match daemon.disable_interface(IfKind::IPv6).and_then(|()| {
            let events = daemon.browse(SERVICE)?;
            daemon.register(service)?;
            Ok(events)
        }) {
            Ok(events) => events,
            Err(_) => {
                let _ = daemon.shutdown();
                bail!("Could not advertise nearby pairing");
            }
        };
        Ok(Self {
            endpoint: Endpoint { hello, listener },
            daemon,
            events,
            fullname,
            targets: Vec::new(),
        })
    }

    /// Listens and connects together. An offer chooses one completed hello,
    /// so the two computers agree on the socket even when both can connect.
    pub fn find(
        &mut self,
        timeout: Duration,
        excluded: &[[u8; 16]],
        cancelled: impl Fn() -> bool,
    ) -> Result<Option<Connection>> {
        let events = &self.events;
        let targets = &mut self.targets;
        self.endpoint.find(
            timeout,
            excluded,
            cancelled,
            |own, now, excluded| {
                // Work in batches so multicast traffic cannot starve the listener.
                for event in events.try_iter().take(MAX_TARGETS) {
                    match event {
                        ServiceEvent::ServiceRemoved(_, fullname) => {
                            targets.retain(|target| target.fullname != fullname);
                        }
                        ServiceEvent::ServiceResolved(info) => {
                            targets.retain(|target| target.fullname != info.get_fullname());
                            let capacity = MAX_TARGETS - targets.len();
                            targets.extend(resolved(&info, own).take(capacity));
                        }
                        _ => {}
                    }
                }
                let at = targets
                    .iter()
                    .position(|t| t.next <= now && !excluded.contains(&t.hello.session))?;
                let mut target = targets.remove(at);
                target.next = now + DIAL;
                targets.push(target.clone());
                Some(target)
            },
            || self.endpoint.listener.accept(),
            TcpStream::connect_timeout,
        )
    }
}

impl Drop for Nearby {
    fn drop(&mut self) {
        let _ = self.daemon.stop_browse(SERVICE);
        if let Ok(withdrawn) = self.daemon.unregister(&self.fullname) {
            let _ = withdrawn.recv_timeout(DIAL);
        }
        let _ = self.daemon.shutdown();
    }
}

#[derive(Clone)]
struct Target {
    fullname: String,
    host: Option<String>,
    address: SocketAddr,
    hello: Hello,
    next: Instant,
}

fn resolved<'a>(info: &'a ResolvedService, own: &Hello) -> impl Iterator<Item = Target> + 'a {
    let hello = dns_hello(info).filter(|hello| own.accepts(hello, &[]));
    info.get_addresses().iter().filter_map(move |ip| {
        let hello = hello.as_ref()?;
        let ScopedIp::V4(ip) = ip else {
            return None;
        };
        let port = info.get_port();
        let address = SocketAddr::from((*ip.addr(), port));
        if !lan(address.ip()) || matches!(port, 0 | 3000 | 3001) {
            return None;
        }
        Some(Target {
            fullname: info.get_fullname().into(),
            host: local_host(info.get_hostname()).map(str::to_owned),
            address,
            hello: hello.clone(),
            next: Instant::now(),
        })
    })
}

fn dns_hello(info: &ResolvedService) -> Option<Hello> {
    let role = match info.get_property_val_str("role")? {
        "shows" => Role::Shows,
        "joins" => Role::Joins,
        _ => return None,
    };
    let id = info.get_property_val_str("session")?.as_bytes();
    if id.len() != 32 || !id.iter().all(u8::is_ascii_hexdigit) {
        return None;
    }
    let mut session = [0; 16];
    for (byte, hex) in session.iter_mut().zip(id.as_chunks::<2>().0) {
        *byte = u8::from_str_radix(std::str::from_utf8(hex).ok()?, 16).ok()?;
    }
    Some(Hello {
        version: info.get_property_val_str("version")?.into(),
        name: info.get_property_val_str("name")?.into(),
        role,
        session,
    })
}

struct Endpoint {
    hello: Hello,
    listener: TcpListener,
}

impl Endpoint {
    fn find(
        &self,
        timeout: Duration,
        excluded: &[[u8; 16]],
        cancelled: impl Fn() -> bool,
        mut targets: impl FnMut(&Hello, Instant, &[[u8; 16]]) -> Option<Target>,
        mut accept: impl FnMut() -> io::Result<(TcpStream, SocketAddr)>,
        dial: impl Fn(&SocketAddr, Duration) -> io::Result<TcpStream> + Sync,
    ) -> Result<Option<Connection>> {
        let deadline = Instant::now() + timeout;
        let stop = AtomicBool::new(false);
        let selected = AtomicBool::new(false);
        let (send, receive) = mpsc::channel();
        thread::scope(|scope| {
            let mut workers: Vec<(bool, thread::ScopedJoinHandle<'_, ()>)> = Vec::new();
            let found = (|| {
                let mut listen_error: Option<io::Error> = None;
                loop {
                    if cancelled() {
                        return Ok(None);
                    }
                    if let Ok(link) = receive.try_recv() {
                        return Ok(Some(link));
                    }
                    let now = Instant::now();
                    if now >= deadline {
                        return match listen_error {
                            Some(e) => Err(anyhow!(e).context("Could not listen for pairing")),
                            None => Ok(None),
                        };
                    }
                    let mut i = 0;
                    while i < workers.len() {
                        if workers[i].1.is_finished() {
                            let _ = workers.swap_remove(i).1.join();
                        } else {
                            i += 1;
                        }
                    }
                    for outgoing in [false, true] {
                        if workers
                            .iter()
                            .filter(|(direction, _)| *direction == outgoing)
                            .count()
                            >= SLOTS_PER_DIRECTION
                        {
                            continue;
                        }
                        let incoming = if outgoing {
                            None
                        } else {
                            match accept() {
                                Ok((stream, addr)) => {
                                    listen_error = None;
                                    if !eligible(addr.ip()) {
                                        continue;
                                    }
                                    Some(stream)
                                }
                                Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                                    listen_error = None;
                                    continue;
                                }
                                Err(e) => {
                                    if !matches!(
                                        e.kind(),
                                        io::ErrorKind::ConnectionAborted
                                            | io::ErrorKind::ConnectionReset
                                            | io::ErrorKind::Interrupted
                                    ) {
                                        listen_error = Some(e);
                                    }
                                    continue;
                                }
                            }
                        };
                        let target = if outgoing {
                            let Some(target) = targets(&self.hello, now, excluded) else {
                                continue;
                            };
                            Some(target)
                        } else {
                            None
                        };
                        let (send, stop, selected, dial) = (&send, &stop, &selected, &dial);
                        let worker = thread::Builder::new()
                            .spawn_scoped(scope, move || {
                                let stream = match (&target, incoming) {
                                    (Some(t), _) => dial(&t.address, DIAL.min(deadline - now)).ok(),
                                    (None, incoming) => incoming,
                                };
                                // A silent peer should not occupy a slot for
                                // the entire first search.
                                let hello_deadline = deadline.min(Instant::now() + TIMEOUT);
                                if let Some(stream) = stream
                                    && let Ok(link) = self.hello_on(
                                        stream,
                                        target,
                                        excluded,
                                        hello_deadline,
                                        stop,
                                        selected,
                                    )
                                {
                                    let _ = send.send(link);
                                }
                            })
                            .map_err(|_| anyhow!("Could not start a pairing connection"))?;
                        workers.push((outgoing, worker));
                    }
                    match receive
                        .recv_timeout(POLL.min(deadline.saturating_duration_since(Instant::now())))
                    {
                        Ok(link) => return Ok(Some(link)),
                        Err(mpsc::RecvTimeoutError::Timeout) => {}
                        Err(mpsc::RecvTimeoutError::Disconnected) => {
                            bail!("Nearby discovery stopped")
                        }
                    }
                }
            })();
            stop.store(true, Ordering::Relaxed);
            found
        })
    }

    fn hello_on(
        &self,
        stream: TcpStream,
        target: Option<Target>,
        excluded: &[[u8; 16]],
        deadline: Instant,
        stop: &AtomicBool,
        selected: &AtomicBool,
    ) -> Result<Connection> {
        stream.set_nonblocking(false)?;
        stream.set_nodelay(true)?;
        let SocketAddr::V4(address) = stream.peer_addr()? else {
            bail!("Pairing requires an IPv4 address");
        };
        ensure!(
            eligible((*address.ip()).into()),
            "Pairing requires a local address"
        );
        let own_frame = serde_json::to_vec(&self.hello)?;
        let wire = Wire(stream);
        let running = || !stop.load(Ordering::Relaxed);
        wire.send(&own_frame, deadline, running)?;
        let remote_frame = wire.receive(deadline, running)?;
        let remote: Hello =
            serde_json::from_slice(&remote_frame).map_err(|_| anyhow!("Invalid pairing hello"))?;
        ensure!(
            self.hello.accepts(&remote, excluded),
            "Unexpected pairing hello"
        );
        if let Some(target) = &target {
            ensure!(
                target.hello == remote && target.address == address.into(),
                "Pairing hello changed"
            );
        }

        // Giving the offer the final say prevents opposite decisions when
        // each side sees its outgoing connection complete first.
        if self.hello.role == Role::Shows {
            ensure!(
                !selected.swap(true, Ordering::AcqRel),
                "Another connection was selected"
            );
            if let Err(error) = wire.send(SELECTED, deadline, running) {
                selected.store(false, Ordering::Release);
                return Err(error);
            }
        } else {
            ensure!(
                wire.receive(deadline, running)? == SELECTED,
                "Connection was not selected"
            );
            ensure!(
                !selected.swap(true, Ordering::AcqRel),
                "Another connection was selected"
            );
        }

        let connector = if target.is_some() {
            self.hello.role
        } else {
            remote.role
        };
        let sync_host = target.map(|t| SyncHost::start(t.host, *address.ip()));
        Ok(Connection {
            wire,
            own: self.hello.clone(),
            remote,
            own_frame,
            remote_frame,
            connector,
            sync_host,
            peer: OnceLock::new(),
        })
    }
}

/// The chosen socket after both hellos. Pairing binds the exact hello bytes.
pub struct Connection {
    wire: Wire,
    own: Hello,
    remote: Hello,
    own_frame: Vec<u8>,
    remote_frame: Vec<u8>,
    connector: Role,
    sync_host: Option<SyncHost>,
    peer: OnceLock<Peer>,
}

impl Connection {
    pub fn peer(&self) -> &Peer {
        self.peer.get_or_init(|| Peer {
            name: self.remote.name.clone(),
            connector: self.connector,
            sync_host: self.sync_host.as_ref().map(SyncHost::name),
            sync_address: self.sync_host.as_ref().map(SyncHost::ip),
        })
    }

    pub(crate) fn into_peer(self) -> Peer {
        self.peer().clone()
    }

    pub(crate) fn role(&self) -> Role {
        self.own.role
    }

    pub(crate) fn own_name(&self) -> &str {
        &self.own.name
    }

    /// The peer’s advertised session ID, for excluding offers already tried.
    pub fn session_id(&self) -> [u8; 16] {
        self.remote.session
    }

    pub(crate) fn names(&self) -> (&str, &str) {
        match self.role() {
            Role::Joins => (&self.own.name, &self.remote.name),
            Role::Shows => (&self.remote.name, &self.own.name),
        }
    }

    pub(crate) fn transcript(&self) -> [&[u8]; 4] {
        let (joins, shows) = match self.role() {
            Role::Joins => (&self.own_frame, &self.remote_frame),
            Role::Shows => (&self.remote_frame, &self.own_frame),
        };
        [joins, shows, self.connector.as_str().as_bytes(), SELECTED]
    }

    pub(crate) fn send(&self, frame: &[u8]) -> Result<()> {
        self.send_while(frame, &|| true)
    }

    pub(crate) fn receive(&self) -> Result<Vec<u8>> {
        self.receive_while(&|| true)
    }

    pub(crate) fn send_while(&self, frame: &[u8], running: &impl Fn() -> bool) -> Result<()> {
        self.wire.send(frame, Instant::now() + TIMEOUT, running)
    }

    pub(crate) fn receive_while(&self, running: &impl Fn() -> bool) -> Result<Vec<u8>> {
        self.wire.receive(Instant::now() + TIMEOUT, running)
    }
}

struct Wire(TcpStream);

impl Wire {
    fn send(&self, frame: &[u8], deadline: Instant, running: impl Fn() -> bool) -> Result<()> {
        ensure!(
            !frame.is_empty() && frame.len() <= MAX_FRAME,
            "Invalid pairing frame size"
        );
        let mut bytes = Vec::with_capacity(2 + frame.len());
        bytes.extend_from_slice(&(frame.len() as u16).to_be_bytes());
        bytes.extend_from_slice(frame);
        transfer(bytes.len(), deadline, &running, |offset, wait| {
            self.0.set_write_timeout(Some(wait))?;
            (&self.0).write(&bytes[offset..])
        })
    }

    fn receive(&self, deadline: Instant, running: impl Fn() -> bool) -> Result<Vec<u8>> {
        let read = |bytes: &mut [u8]| {
            transfer(bytes.len(), deadline, &running, |offset, wait| {
                self.0.set_read_timeout(Some(wait))?;
                (&self.0).read(&mut bytes[offset..])
            })
        };
        let mut header = [0; 2];
        read(&mut header)?;
        let size = usize::from(u16::from_be_bytes(header));
        ensure!(
            (1..=MAX_FRAME).contains(&size),
            "Invalid pairing frame size"
        );
        let mut frame = vec![0; size];
        read(&mut frame)?;
        Ok(frame)
    }
}

fn transfer(
    len: usize,
    deadline: Instant,
    running: &impl Fn() -> bool,
    step: impl FnMut(usize, Duration) -> io::Result<usize>,
) -> Result<()> {
    socket_io::transfer(len, deadline, None, POLL, running, step).map_err(|error| match error {
        TransferError::Stopped => Failed::Cancelled.into(),
        TransferError::TimedOut => anyhow!("Pairing connection timed out"),
        TransferError::Closed => anyhow!("The pairing connection closed"),
        TransferError::Socket(_) => anyhow!("The pairing connection was lost"),
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::pairing::{Join, Offer};

    fn endpoint(role: Role, name: &str) -> Endpoint {
        let listener = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0)).unwrap();
        listener.set_nonblocking(true).unwrap();
        let mut session = [0; 16];
        random(&mut session).unwrap();
        Endpoint {
            hello: Hello::new(role, name, session).unwrap(),
            listener,
        }
    }

    fn dial_to(nearby: &Endpoint, there: &Endpoint, blocked: bool) -> Connection {
        let mut target = Some(Target {
            fullname: String::new(),
            host: None,
            address: there.listener.local_addr().unwrap(),
            hello: there.hello.clone(),
            next: Instant::now(),
        });
        nearby
            .find(
                TIMEOUT,
                &[],
                || false,
                |_, _, _| target.take(),
                || nearby.listener.accept(),
                |address, timeout| {
                    if blocked {
                        Err(io::ErrorKind::TimedOut.into())
                    } else {
                        TcpStream::connect_timeout(address, timeout)
                    }
                },
            )
            .unwrap()
            .unwrap()
    }

    #[test]
    fn either_direction_can_connect_when_the_other_is_blocked() {
        for connector in [Role::Shows, Role::Joins] {
            let shows = endpoint(Role::Shows, "Cedar");
            let joins = endpoint(Role::Joins, "Pine");
            let (show_link, join_link) = thread::scope(|task| {
                let show = task.spawn(|| dial_to(&shows, &joins, connector != Role::Shows));
                let join = dial_to(&joins, &shows, connector != Role::Joins);
                (show.join().unwrap(), join)
            });
            assert_eq!(show_link.peer().connector, connector);
            assert_eq!(join_link.peer().connector, connector);
            match connector {
                Role::Shows => {
                    assert_eq!(
                        show_link.peer().sync_host,
                        Some(Ipv4Addr::LOCALHOST.to_string())
                    );
                    assert_eq!(join_link.peer().sync_host, None);
                }
                Role::Joins => {
                    assert_eq!(show_link.peer().sync_host, None);
                    assert_eq!(
                        join_link.peer().sync_host,
                        Some(std::net::Ipv4Addr::LOCALHOST.to_string())
                    );
                }
            }
            let offer = Offer::new().unwrap();
            let digits = std::str::from_utf8(offer.code().digits()).unwrap();
            let mut join = Join::new(crate::pairing::Code::parse(digits).unwrap());
            thread::scope(|task| {
                let show = task.spawn(|| offer.exchange(show_link, None, None, |_, _| Ok(())));
                let peer = join.exchange(join_link, |_, _| Ok(|| {})).unwrap();
                assert_eq!(peer.connector, connector);
                assert_eq!(show.join().unwrap().unwrap().connector, connector);
            });
        }
    }

    #[test]
    fn a_peer_that_resets_before_accept_does_not_end_discovery() {
        let shows = endpoint(Role::Shows, "Cedar");
        let joins = endpoint(Role::Joins, "Pine");
        let reset = TcpStream::connect(shows.listener.local_addr().unwrap()).unwrap();
        socket2::SockRef::from(&reset)
            .set_linger(Some(Duration::ZERO))
            .unwrap();
        drop(reset);

        thread::scope(|task| {
            let join = task.spawn(|| dial_to(&joins, &shows, false));
            // A queued reset can appear as a failed accept or a dead socket,
            // depending on the OS. Cover the failed accept in either case.
            let mut errors = [
                io::ErrorKind::ConnectionAborted,
                io::ErrorKind::ConnectionReset,
                io::ErrorKind::Interrupted,
                io::ErrorKind::Other,
            ]
            .into_iter();
            let found = shows
                .find(
                    TIMEOUT,
                    &[],
                    || false,
                    |_, _, _| None,
                    || match errors.next() {
                        Some(error) => Err(error.into()),
                        None => shows.listener.accept(),
                    },
                    TcpStream::connect_timeout,
                )
                .unwrap()
                .unwrap();
            assert_eq!(found.peer().name, "Pine");
            assert_eq!(join.join().unwrap().peer().name, "Cedar");
        });
    }

    /// Needs a home network, so it is run by hand.
    #[test]
    #[ignore = "sends to the local network"]
    fn answers_for_its_name_until_it_is_dropped() {
        let host = "hubclip-name-test.local";
        let asks = || {
            let daemon = ServiceDaemon::new().unwrap();
            let answers = daemon
                .resolve_hostname(&format!("{host}."), Some(3000))
                .unwrap();
            let found = answers
                .iter()
                .any(|e| matches!(e, mdns_sd::HostnameResolutionEvent::AddressesFound(..)));
            let _ = daemon.shutdown();
            found
        };
        let name = HostName::answer(host, 47815).unwrap();
        assert!(asks());
        drop(name);
        // The farewell is sent twice, and names the address once more.
        thread::sleep(Duration::from_secs(2));
        assert!(!asks());
    }

    #[test]
    fn an_invisible_character_is_refused_in_a_computer_name() {
        let own = Hello::new(Role::Shows, "Cedar", [1; 16]).unwrap();
        let mut peer = Hello::new(Role::Joins, "Pine", [2; 16]).unwrap();
        for mark in ['\u{202e}', '\u{200f}', '\u{200b}', '\u{2060}', '\u{feff}'] {
            peer.name = format!("P{mark}ine");
            assert!(Hello::new(Role::Joins, &peer.name, [2; 16]).is_err());
            assert!(!own.accepts(&peer, &[]));
        }
    }

    #[test]
    fn either_role_can_cancel_while_waiting_for_the_first_peer() {
        for role in [Role::Shows, Role::Joins] {
            let endpoint = endpoint(role, "Cedar");
            let cancelled = AtomicBool::new(false);
            let (waiting, started) = mpsc::channel();
            let (finished, result) = mpsc::channel();
            thread::scope(|task| {
                task.spawn(|| {
                    let answer = endpoint.find(
                        Duration::from_secs(15),
                        &[],
                        || cancelled.load(Ordering::Relaxed),
                        |_, _, _| None,
                        || {
                            let _ = waiting.send(());
                            endpoint.listener.accept()
                        },
                        TcpStream::connect_timeout,
                    );
                    finished.send(answer.unwrap().is_none()).unwrap();
                });
                started.recv_timeout(TIMEOUT).unwrap();
                cancelled.store(true, Ordering::Relaxed);
                assert!(result.recv_timeout(Duration::from_secs(1)).unwrap());
            });
        }
    }

    #[test]
    fn simultaneous_hellos_choose_the_same_socket() {
        for _ in 0..5 {
            let shows = endpoint(Role::Shows, "Cedar");
            let joins = endpoint(Role::Joins, "Pine");
            thread::scope(|task| {
                let show = task.spawn(|| dial_to(&shows, &joins, false));
                let join = dial_to(&joins, &shows, false);
                let show = show.join().unwrap();
                assert_eq!(show.peer().connector, join.peer().connector);
                show.send(b"one").unwrap();
                assert_eq!(join.receive().unwrap(), b"one");
            });
        }
    }

    #[test]
    fn only_private_and_link_local_addresses_are_used() {
        for ip in [
            "192.0.2.1",
            "2001:db8::1",
            "::ffff:192.0.2.1",
            "::1",
            "ff02::1",
        ] {
            assert!(!lan(ip.parse().unwrap()));
        }
        for ip in ["169.254.0.1", "172.16.0.1"] {
            assert!(lan(ip.parse().unwrap()));
        }
        for ip in ["fc00::1", "fe80::1", "::ffff:172.16.0.1"] {
            assert!(!lan(ip.parse().unwrap()));
        }
    }

    #[test]
    #[ignore = "uses mDNS multicast on a LAN"]
    fn mdns_advertises_finds_and_withdraws_an_offer() {
        let mut shows =
            Nearby::advertise(Role::Shows, "Cedar", "cedar-pairing-test.local").unwrap();
        let mut joins = Nearby::advertise(Role::Joins, "Pine", "pine-pairing-test.local").unwrap();
        let fullname = shows.fullname.clone();
        thread::scope(|task| {
            let show = task.spawn(|| shows.find(TIMEOUT, &[], || false).unwrap().unwrap());
            let join = joins.find(TIMEOUT, &[], || false).unwrap().unwrap();
            let show = show.join().unwrap();
            assert_eq!(show.peer().connector, join.peer().connector);
        });
        drop(shows);
        let deadline = Instant::now() + TIMEOUT;
        loop {
            let event = joins.events.recv_deadline(deadline).unwrap();
            if matches!(event, ServiceEvent::ServiceRemoved(_, ref name) if name == &fullname) {
                break;
            }
        }
    }

    fn socket_pair() -> (TcpStream, TcpStream) {
        let loopback = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0)).unwrap();
        let first = TcpStream::connect(loopback.local_addr().unwrap()).unwrap();
        let (second, _) = loopback.accept().unwrap();
        first.set_nodelay(true).unwrap();
        second.set_nodelay(true).unwrap();
        (first, second)
    }

    fn connection(tcp: TcpStream, own: Hello, remote: Hello) -> Connection {
        let own_frame = serde_json::to_vec(&own).unwrap();
        let remote_frame = serde_json::to_vec(&remote).unwrap();
        Connection {
            wire: Wire(tcp),
            own,
            remote,
            own_frame,
            remote_frame,
            connector: Role::Joins,
            sync_host: None,
            peer: OnceLock::new(),
        }
    }

    pub(crate) fn links(
        session: [u8; 16],
        names_seen_by_joiner: (&str, &str),
        relay: bool,
    ) -> (Connection, Connection, Option<Relay>) {
        let (show, join_or_relay) = socket_pair();
        let (join, relay) = if relay {
            let (join, other) = socket_pair();
            (
                join,
                Some(Relay {
                    shows: Wire(join_or_relay),
                    joins: Wire(other),
                }),
            )
        } else {
            (join_or_relay, None)
        };
        let shows = Hello::new(Role::Shows, "Cedar", session).unwrap();
        let joins = Hello::new(Role::Joins, "Pine", [254; 16]).unwrap();
        let joiner_perspective = Hello {
            name: names_seen_by_joiner.0.into(),
            ..joins.clone()
        };
        let offer_perspective = Hello {
            name: names_seen_by_joiner.1.into(),
            ..shows.clone()
        };
        (
            connection(show, shows, joins),
            connection(join, joiner_perspective, offer_perspective),
            relay,
        )
    }

    pub(crate) struct Relay {
        shows: Wire,
        joins: Wire,
    }

    impl Relay {
        pub(crate) fn receive(&self, from: Role) -> Result<Vec<u8>> {
            self.wire(from).receive(Instant::now() + TIMEOUT, || true)
        }

        fn wire(&self, side: Role) -> &Wire {
            match side {
                Role::Shows => &self.shows,
                Role::Joins => &self.joins,
            }
        }

        pub(crate) fn forward(&self, from: Role, map: impl FnOnce(&mut Vec<u8>)) -> Vec<u8> {
            let to = if from == Role::Shows {
                Role::Joins
            } else {
                Role::Shows
            };
            let mut frame = self.receive(from).unwrap();
            map(&mut frame);
            self.wire(to)
                .send(&frame, Instant::now() + TIMEOUT, || true)
                .unwrap();
            frame
        }
    }
}
