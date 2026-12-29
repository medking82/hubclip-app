//! Checks whether clipboard sync can use a name discovered by mDNS.
//!
//! A name nobody answers for now is still used: the other computer may answer
//! once it waits for calls, and until then the address of the pairing is kept
//! beside it. Without the name, a new address would end the link for good.

use std::io;
use std::net::{Ipv4Addr, SocketAddr, ToSocketAddrs};
use std::sync::{Mutex, mpsc};
use std::thread;
use std::time::{Duration, Instant};

const LOOKUP_WAIT: Duration = Duration::from_millis(100);

pub(super) struct SyncHost {
    ip: Ipv4Addr,
    host: Option<String>,
    /// Says that the name leads to another computer.
    lookup: Option<mpsc::Receiver<()>>,
    deadline: Instant,
}

impl SyncHost {
    pub(super) fn start(host: Option<String>, ip: Ipv4Addr) -> Self {
        Self::lookup_with(host, ip, system_addresses)
    }

    fn lookup_with(
        host: Option<String>,
        ip: Ipv4Addr,
        resolve: impl FnOnce(&str) -> io::Result<Vec<SocketAddr>> + Send + 'static,
    ) -> Self {
        let deadline = Instant::now() + LOOKUP_WAIT;
        let lookup = host.clone().and_then(|host| {
            let (send, receive) = mpsc::channel();
            // The system resolver has no portable deadline. Let it run alongside
            // the exchange and accept only answers that arrive within our budget.
            thread::Builder::new()
                .spawn(move || {
                    let elsewhere = resolve(&host).is_ok_and(|found| {
                        !found.is_empty() && found.iter().all(|addr| addr.ip() != ip)
                    });
                    if elsewhere && Instant::now() < deadline {
                        let _ = send.send(());
                    }
                })
                .ok()?;
            Some(receive)
        });
        Self {
            ip,
            host,
            lookup,
            deadline,
        }
    }

    pub(super) fn ip(&self) -> Ipv4Addr {
        self.ip
    }

    pub(super) fn name(&self) -> String {
        let elsewhere = self.lookup.as_ref().is_some_and(|lookup| {
            let left = self.deadline.saturating_duration_since(Instant::now());
            lookup.recv_timeout(left).is_ok()
        });
        self.host
            .clone()
            .filter(|_| !elsewhere)
            .unwrap_or_else(|| self.ip.to_string())
    }
}

fn system_addresses(host: &str) -> io::Result<Vec<SocketAddr>> {
    // An unresponsive system resolver can leave at most one lookup running.
    static RESOLVING: Mutex<()> = Mutex::new(());
    let Ok(_resolving) = RESOLVING.try_lock() else {
        return Ok(Vec::new());
    };
    Ok((host, 0).to_socket_addrs()?.collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_local_name_is_kept_unless_it_leads_to_another_computer() {
        let ip = Ipv4Addr::new(192, 0, 2, 20);
        for (answer, expected) in [
            (Ok(vec![(ip, 0).into()]), "cedar.local"),
            (Ok(vec![([192, 0, 2, 21], 0).into()]), "192.0.2.20"),
            (Ok(vec![]), "cedar.local"),
            (Err(io::ErrorKind::NotFound.into()), "cedar.local"),
        ] {
            let host = SyncHost::lookup_with(Some("cedar.local".into()), ip, move |host| {
                assert_eq!(host, "cedar.local");
                answer
            });
            assert_eq!(host.name(), expected);
        }
    }

    #[test]
    fn a_hanging_system_resolver_is_not_waited_for() {
        let ip = Ipv4Addr::new(192, 0, 2, 20);
        let (release, blocked) = mpsc::channel();
        let (answer, result) = mpsc::channel();
        thread::spawn(move || {
            let host = SyncHost::lookup_with(Some("cedar.local".into()), ip, move |_| {
                blocked.recv().unwrap();
                Ok(vec![(ip, 0).into()])
            });
            let _ = answer.send(host.name());
        });
        let actual = result.recv_timeout(Duration::from_secs(1));
        let _ = release.send(());
        assert_eq!(actual.unwrap(), "cedar.local");
    }
}
