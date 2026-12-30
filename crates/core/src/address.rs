//! Finds a computer or TV by name.
//!
//! Names on the local network sometimes fail to resolve for a few seconds, so
//! the last address is kept. Whoever connects checks what answers there: the
//! TV by its certificate, the other computer by the shared key.
use crate::{config, nearby, resolver::Resolver, stop::Stop};
use anyhow::{Context, Result, anyhow, ensure};
use socket2::{Domain, Protocol, Socket, Type};
use std::net::{IpAddr, SocketAddr, TcpStream, ToSocketAddrs};
use std::path::Path;
use std::time::{Duration, Instant};
use std::{fs, io};

/// Connects to `host`, over IPv4 only: the TV listens on nothing else.
pub fn connect(host: &str, port: u16, timeout: Duration) -> Result<TcpStream> {
    connect_in(&config::dir()?, host, port, timeout, None)
}

pub(crate) fn connect_in(
    dir: &Path,
    host: &str,
    port: u16,
    timeout: Duration,
    cancel: Option<(&Resolver, &Stop)>,
) -> Result<TcpStream> {
    let dir = dir.join("last-address");
    let resolve = |name: &str| match cancel {
        Some((resolver, stop)) => resolver.resolve(name, port, stop),
        None => resolve(name, port),
    };
    let (mut last, addresses) = match find(&dir, host, || resolve(host)) {
        Ok(found) => (Err(anyhow!("{host} has no address")), found),
        Err(error) => (Err(error), Vec::new()),
    };
    let stop = cancel.map(|(_, stop)| stop);
    // The second name is asked for only when the first leads nowhere.
    let other = || short_name(host).and_then(|name| resolve(name).ok());
    let others = std::iter::once_with(other).flatten().flatten();
    for ip in addresses.into_iter().chain(others) {
        let address = SocketAddr::new(ip, port);
        last = match stop {
            Some(stop) => connect_until(address, timeout, stop),
            None => TcpStream::connect_timeout(&address, timeout).map_err(Into::into),
        }
        .with_context(|| format!("connecting to {address}"));
        ensure!(
            stop.is_none_or(|stop| !stop.is_stopped()),
            "the settings changed"
        );
        if last.is_ok() {
            // Only what worked is worth keeping, and only when it changes.
            if fs::read_to_string(dir.join(host)).ok() != Some(ip.to_string()) {
                let _ = keep(&dir, host, ip);
            }
            break;
        }
    }
    last
}

fn keep(dir: &Path, host: &str, ip: IpAddr) -> Result<()> {
    config::private_dir(dir)?;
    config::write_private(&dir.join(host), ip.to_string().as_bytes())
}

/// What the router may call `host`. Windows often finds no `.local` name of a
/// device that answers only now and then, as LG TVs do.
fn short_name(host: &str) -> Option<&str> {
    host.strip_suffix(".local")
        .filter(|name| cfg!(windows) && !name.is_empty() && !name.contains('.'))
}

/// The file with the last address of `host`.
pub(crate) fn last_address(dir: &Path, host: &str) -> std::path::PathBuf {
    dir.join("last-address").join(host)
}

/// A wizard draft must not add anything to the address cache.
pub(crate) fn connect_uncached(
    host: &str,
    port: u16,
    timeout: Duration,
    resolver: &Resolver,
    stop: &Stop,
) -> Result<TcpStream> {
    let (mut last, addresses) = match resolver.resolve(host, port, stop) {
        Ok(found) => (Err(anyhow!("{host} has no address")), found),
        Err(error) => (Err(error), Vec::new()),
    };
    let other = || short_name(host).and_then(|name| resolver.resolve(name, port, stop).ok());
    let others = std::iter::once_with(other).flatten().flatten();
    for ip in addresses.into_iter().chain(others) {
        last = connect_until(SocketAddr::new(ip, port), timeout, stop);
        if last.is_ok() || stop.is_stopped() {
            break;
        }
    }
    last
}

/// Check for cancellation while the kernel is connecting, with the same
/// deadline as a regular connection.
fn connect_until(address: SocketAddr, timeout: Duration, stop: &Stop) -> Result<TcpStream> {
    ensure!(!stop.is_stopped(), "the settings changed");
    let socket = Socket::new(
        Domain::for_address(address),
        Type::STREAM,
        Some(Protocol::TCP),
    )?;
    socket.set_nonblocking(true)?;
    match socket.connect(&address.into()) {
        Ok(()) => {}
        Err(e) if connecting(&e) => {
            let since = Instant::now();
            loop {
                ensure!(!stop.is_stopped(), "the settings changed");
                let left = timeout.saturating_sub(since.elapsed());
                ensure!(!left.is_zero(), "the connection timed out");
                let ended = wait_until_ended(&socket, left.min(Duration::from_millis(25)))?;
                if let Some(e) = socket.take_error()? {
                    return Err(e.into());
                }
                if ended {
                    break;
                }
            }
        }
        Err(e) => return Err(e.into()),
    }
    socket.set_nonblocking(false)?;
    Ok(socket.into())
}

/// Waits until a connection attempt has ended, well or badly. Only the socket
/// becoming writable says so on every system: Windows gives the peer's address
/// while it is still connecting.
#[cfg(unix)]
fn wait_until_ended(socket: &Socket, wait: Duration) -> io::Result<bool> {
    use std::os::fd::AsRawFd;
    let mut poll = libc::pollfd {
        fd: socket.as_raw_fd(),
        events: libc::POLLOUT,
        revents: 0,
    };
    // SAFETY: `poll` is one valid entry, and the socket outlives the call.
    match unsafe { libc::poll(&mut poll, 1, milliseconds(wait)) } {
        -1 => {
            let error = io::Error::last_os_error();
            if error.kind() == io::ErrorKind::Interrupted {
                Ok(false)
            } else {
                Err(error)
            }
        }
        ready => Ok(ready != 0),
    }
}

#[cfg(windows)]
fn wait_until_ended(socket: &Socket, wait: Duration) -> io::Result<bool> {
    use std::os::windows::io::AsRawSocket;
    use windows_sys::Win32::Networking::WinSock::{
        POLLWRNORM, SOCKET_ERROR, WSAGetLastError, WSAPOLLFD, WSAPoll,
    };
    let mut poll = WSAPOLLFD {
        fd: socket.as_raw_socket() as _,
        events: POLLWRNORM,
        revents: 0,
    };
    // SAFETY: `poll` is one valid entry, and the socket outlives the call.
    match unsafe { WSAPoll(&mut poll, 1, milliseconds(wait)) } {
        SOCKET_ERROR => Err(io::Error::from_raw_os_error(unsafe { WSAGetLastError() })),
        ready => Ok(ready != 0),
    }
}

/// Rounded up, so that a short wait does not become a busy loop.
fn milliseconds(wait: Duration) -> i32 {
    wait.as_micros()
        .div_ceil(1000)
        .try_into()
        .unwrap_or(i32::MAX)
}

fn connecting(error: &io::Error) -> bool {
    #[cfg(unix)]
    if error.raw_os_error() == Some(libc::EINPROGRESS) {
        return true;
    }
    error.kind() == io::ErrorKind::WouldBlock
}

pub(crate) fn resolve(host: &str, port: u16) -> Result<Vec<IpAddr>> {
    // There the system could only ask the internet for a `.local` name.
    if nearby::linux_without_names()
        && let Some(name) = nearby::local_host(host)
        && let Some(found) = nearby::look_up(name)
    {
        return Ok(vec![found.into()]);
    }
    let found = (host, port)
        .to_socket_addrs()
        .with_context(|| format!("finding {host}"))?;
    Ok(found.map(|a| a.ip()).filter(IpAddr::is_ipv4).collect())
}

fn find(
    dir: &Path,
    host: &str,
    resolve: impl FnOnce() -> Result<Vec<IpAddr>>,
) -> Result<Vec<IpAddr>> {
    // It names a file below.
    ensure!(
        !host.contains(['/', '\\']) && !host.starts_with('.'),
        "{host} is not a name"
    );
    match resolve() {
        Ok(found) if !found.is_empty() => Ok(found),
        failed => match fs::read_to_string(dir.join(host)).map(|t| t.parse()) {
            Ok(Ok(ip)) => Ok(vec![ip]),
            _ => failed,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_windows_asks_for_the_name_without_local() {
        let expected = cfg!(windows).then_some("tv");
        assert_eq!(short_name("tv.local"), expected);
        for name in ["tv", ".local", "a.b.local", "192.0.2.4"] {
            assert_eq!(short_name(name), None);
        }
    }
    use anyhow::bail;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::thread;

    /// A listener whose queue is full answers nobody, so a connection to it
    /// stays halfway. Returns what must be kept for it to stay so.
    fn silent_address() -> Option<(SocketAddr, Socket, Vec<TcpStream>)> {
        let listener = Socket::new(Domain::IPV4, Type::STREAM, None).unwrap();
        listener
            .bind(&SocketAddr::from(([127, 0, 0, 1], 0)).into())
            .unwrap();
        listener.listen(1).unwrap();
        let address = listener.local_addr().unwrap().as_socket().unwrap();
        let mut waiting = Vec::new();
        for _ in 0..8 {
            match TcpStream::connect_timeout(&address, Duration::from_millis(300)) {
                Ok(stream) => waiting.push(stream),
                Err(e) if e.kind() == io::ErrorKind::TimedOut => {
                    return Some((address, listener, waiting));
                }
                // Windows refuses at once instead.
                Err(_) => return None,
            }
        }
        None
    }

    #[test]
    fn a_connection_that_nobody_answers_is_not_taken_for_an_open_one() {
        let Some((address, _listener, _waiting)) = silent_address() else {
            return;
        };
        let since = Instant::now();
        let limit = Duration::from_millis(200);
        let error = connect_until(address, limit, &Stop::default()).unwrap_err();
        assert_eq!(error.to_string(), "the connection timed out");
        assert!(since.elapsed() >= limit);
    }

    #[test]
    fn a_new_connection_can_be_used_at_once_and_a_refused_one_fails() {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let address = listener.local_addr().unwrap();
        let limit = Duration::from_secs(5);
        let mut ours = connect_until(address, limit, &Stop::default()).unwrap();
        let (mut theirs, _) = listener.accept().unwrap();
        ours.write_all(b"x").unwrap();
        theirs.read_exact(&mut [0]).unwrap();

        drop((listener, theirs, ours));
        let error = connect_until(address, limit, &Stop::default()).unwrap_err();
        assert_ne!(error.to_string(), "the connection timed out");
    }

    #[test]
    fn a_stop_ends_the_wait_for_an_answer() {
        let Some((address, _listener, _waiting)) = silent_address() else {
            return;
        };
        let stop = Stop::default();
        thread::scope(|scope| {
            scope.spawn(|| {
                thread::sleep(Duration::from_millis(100));
                stop.stop();
            });
            let since = Instant::now();
            assert!(connect_until(address, Duration::from_secs(10), &stop).is_err());
            assert!(since.elapsed() < Duration::from_secs(5));
        });
    }

    #[test]
    fn a_name_that_fails_falls_back_to_the_last_address() {
        let dir = std::env::temp_dir().join(format!("hubclip-address-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let (old, new): (IpAddr, IpAddr) = ([192, 0, 2, 1].into(), [192, 0, 2, 2].into());
        assert!(find(&dir, "tv.local", || bail!("no answer")).is_err());
        fs::write(dir.join("tv.local"), old.to_string()).unwrap();
        assert_eq!(
            find(&dir, "tv.local", || bail!("no answer")).unwrap(),
            [old]
        );
        assert_eq!(find(&dir, "tv.local", || Ok(vec![])).unwrap(), [old]);
        assert_eq!(find(&dir, "tv.local", || Ok(vec![new])).unwrap(), [new]);
        assert!(find(&dir, "../tv-pairing", || Ok(vec![new])).is_err());
        fs::remove_dir_all(&dir).unwrap();
    }
}
