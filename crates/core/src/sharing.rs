//! Runs clipboard sync for as long as the linked computers stay the same.
use crate::links::Link;
use crate::live::{Live, Snapshot};
use crate::sync::{self, Notice, Notify, Shared};
use crate::{nearby, resolver::Resolver, stop::Stop};
use anyhow::Context;
use std::net::{Ipv4Addr, SocketAddr};
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::Duration;

const RESTART: Duration = Duration::from_secs(5);

/// The one linked last comes first. None while sharing is off.
pub(crate) fn links(snapshot: &Snapshot) -> Vec<Link> {
    let config = &snapshot.config.clipboard;
    let Some(key) = snapshot.clipboard_key.filter(|_| config.sync) else {
        return Vec::new();
    };
    let last = Link {
        name: None,
        peer: config.peer.clone(),
        key,
    };
    let others = snapshot.others.iter().filter(|link| link.key != key);
    std::iter::once(last).chain(others.cloned()).collect()
}

/// Shares whenever the live settings link this computer to others. Whichever
/// of them runs is linked; usually that is one, and more than one can be.
/// `host` is this computer's `.local` name where the system itself does not
/// answer for it, as on Windows; it is then answered for here while another
/// computer may call.
pub fn run(
    live: &Live,
    dir: &Path,
    shared: &Arc<Shared>,
    notify: &Arc<dyn Notify>,
    host: Option<&str>,
    linked: impl Fn(Option<bool>) + Sync,
) {
    // One for each, so that a name nobody answers holds up no other.
    let resolvers: Vec<_> = (0..=crate::links::MOST)
        .map(|_| Resolver::default())
        .collect();
    live.run(&Stop::default(), links, |links, stop| {
        linked((!links.is_empty()).then_some(false));
        if links.is_empty() {
            return;
        }
        let ids: Vec<_> = links.iter().map(Link::id).collect();
        if let Err(e) = shared.history().set_links(&ids) {
            crate::log!("clipboard: {e:#}");
        }
        let count = Arc::new(Mutex::new(0));
        thread::scope(|scope| {
            let callers = links
                .iter()
                .filter_map(|link| Some((link, link.peer.as_ref()?)));
            for ((link, peer), resolver) in callers.zip(&resolvers) {
                let notify = counted(&count, notify);
                scope.spawn(move || {
                    sync::connect_live(shared, &link.key, peer, dir, (resolver, stop), &*notify);
                });
            }
            let waiting = links.iter().filter(|link| link.peer.is_none());
            let keys: Vec<_> = waiting.map(|link| link.key).collect();
            if keys.is_empty() {
                return;
            }
            crate::log!("clipboard: waiting for the other computer");
            let _name = host.and_then(|host| {
                nearby::HostName::answer(host, sync::port())
                    .inspect_err(|e| crate::log!("clipboard: {e:#}"))
                    .ok()
            });
            let address = SocketAddr::from((Ipv4Addr::UNSPECIFIED, sync::port()));
            listen(shared, &keys, address, &|| counted(&count, notify), stop);
        });
    });
}

/// Passes on `Unlinked` only when no computer is linked any more.
fn counted(count: &Arc<Mutex<usize>>, notify: &Arc<dyn Notify>) -> Arc<dyn Notify> {
    let (count, notify) = (count.clone(), notify.clone());
    let own = Mutex::new(false);
    Arc::new(move |notice| {
        // Held while telling, so that two do not overtake each other.
        let mut count = count.lock().unwrap_or_else(PoisonError::into_inner);
        let mut own = own.lock().unwrap_or_else(PoisonError::into_inner);
        match &notice {
            Notice::Linked => {
                *count += usize::from(!*own);
                *own = true;
            }
            Notice::Unlinked(why) => {
                *count -= usize::from(*own);
                *own = false;
                if *count > 0 {
                    // Usual for the system of a computer that runs its other one.
                    crate::log!("clipboard: another remembered computer is not running ({why})");
                    return;
                }
            }
            _ => {
                drop((own, count));
                return notify(notice);
            }
        }
        notify(notice);
    })
}

pub(crate) fn listen(
    shared: &Arc<Shared>,
    keys: &[[u8; 32]],
    address: SocketAddr,
    notify: &dyn Fn() -> Arc<dyn Notify>,
    stop: &Stop,
) {
    while !stop.is_stopped() {
        let result = sync::bind(address)
            .context("opening the port")
            .and_then(|listener| sync::listen(shared, keys, &listener, notify, stop));
        if stop.is_stopped() {
            return;
        }
        if let Err(e) = result {
            crate::log!("clipboard: {e:#}");
        }
        stop.wait(RESTART);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clipboard::{Content, History};
    use crate::config::Config;
    use std::sync::mpsc::{Receiver, channel};
    use std::time::Instant;

    const LIMIT: Duration = Duration::from_secs(10);

    fn computer(dir: &Path) -> Arc<Shared> {
        let live = Arc::new(Live::new(Config::default(), None));
        Shared::with_live(History::open(dir, 20).unwrap(), Some(live))
    }

    #[cfg_attr(target_os = "macos", allow(dead_code))]
    fn has(shared: &Shared, wanted: &[&str]) {
        let start = Instant::now();
        loop {
            let texts: Vec<_> = shared
                .history()
                .entries()
                .iter()
                .map(|e| match &e.content {
                    Content::Text(text) => text.clone(),
                    Content::Image { .. } => "image".into(),
                })
                .collect();
            if texts == wanted {
                return;
            }
            assert!(start.elapsed() < LIMIT, "{texts:?} is not {wanted:?}");
            thread::sleep(Duration::from_millis(10));
        }
    }

    #[cfg_attr(target_os = "macos", allow(dead_code))]
    fn told(notices: &Receiver<bool>, linked: bool) {
        while notices.recv_timeout(LIMIT).expect("nothing was told") != linked {}
    }

    /// One computer that starts either of two systems, and one that calls both.
    /// A Mac has only one local address, so it cannot play all three.
    #[cfg(not(target_os = "macos"))]
    #[test]
    fn whichever_system_runs_is_linked_and_told_what_it_missed() {
        let dir = tempfile::tempdir().unwrap();
        let path = |name: &str| dir.path().join(name);
        let (ubuntu_key, windows_key) = ([1; 32], [2; 32]);
        let mut config = Config::default();
        config.clipboard.peer = Some("127.0.0.2".into());
        let mac_live = Arc::new(Live::new(config, Some(windows_key)));
        let (_, mut snapshot) = mac_live.current();
        Arc::make_mut(&mut snapshot).others = vec![Link {
            name: None,
            peer: Some("127.0.0.3".into()),
            key: ubuntu_key,
        }];
        mac_live.set(snapshot);
        let mac = Shared::with_live(
            History::open(&path("mac"), 20).unwrap(),
            Some(mac_live.clone()),
        );
        let (tx, notices) = channel();
        let notify: Arc<dyn Notify> = Arc::new(move |notice| {
            let _ = match notice {
                Notice::Linked => tx.send(true),
                Notice::Unlinked(_) => tx.send(false),
                _ => Ok(()),
            };
        });
        {
            let (live, mac, dir) = (mac_live.clone(), mac.clone(), path("settings"));
            thread::spawn(move || run(&live, &dir, &mac, &notify, None, |_| {}));
        }
        let start = |shared: &Arc<Shared>, address: [u8; 4], key: [u8; 32]| {
            let (stop, shared) = (Stop::default(), shared.clone());
            let ends = stop.clone();
            let running = thread::spawn(move || {
                let quiet: Arc<dyn Notify> = Arc::new(|_| {});
                listen(
                    &shared,
                    &[key],
                    (address, sync::port()).into(),
                    &|| quiet.clone(),
                    &ends,
                );
            });
            (stop, running)
        };
        let end = |(stop, running): (Stop, thread::JoinHandle<()>)| {
            stop.stop();
            running.join().unwrap();
        };

        let (ubuntu, windows) = (computer(&path("ubuntu")), computer(&path("windows")));
        let system = start(&ubuntu, [127, 0, 0, 3], ubuntu_key);
        told(&notices, true);
        mac.history().add_text("one", "Mac").unwrap();
        mac.send();
        has(&ubuntu, &["one"]);
        end(system);
        told(&notices, false);

        let system = start(&windows, [127, 0, 0, 2], windows_key);
        told(&notices, true);
        has(&windows, &["one"]);
        mac.clear().unwrap();
        has(&windows, &[]);
        mac.history().add_text("two", "Mac").unwrap();
        mac.send();
        has(&windows, &["two"]);
        // This one was off when the history was cleared.
        has(&ubuntu, &["one"]);
        end(system);
        told(&notices, false);

        let _system = start(&ubuntu, [127, 0, 0, 3], ubuntu_key);
        told(&notices, true);
        has(&ubuntu, &["two"]);
        ubuntu.history().add_text("three", "PC").unwrap();
        ubuntu.send();
        has(&mac, &["three", "two"]);
    }

    #[test]
    fn a_waiting_computer_takes_both_and_no_stranger() {
        let dir = tempfile::tempdir().unwrap();
        let (tx, notices) = channel();
        let notify: Arc<dyn Notify> = Arc::new(move |notice| {
            if matches!(notice, Notice::Linked) {
                let _ = tx.send(());
            }
        });
        let host = if cfg!(target_os = "macos") {
            "127.0.0.1"
        } else {
            "127.0.0.4"
        };
        let address = SocketAddr::new(host.parse().unwrap(), sync::port());
        let mac = computer(&dir.path().join("mac"));
        let stop = Stop::default();
        thread::scope(|scope| {
            scope.spawn(|| {
                listen(
                    &mac,
                    &[[1; 32], [2; 32]],
                    address,
                    &|| notify.clone(),
                    &stop,
                )
            });
            for (key, taken) in [(1, true), (2, true), (3, false)] {
                let other = computer(&dir.path().join(key.to_string()));
                let ends = Stop::default();
                thread::scope(|scope| {
                    scope.spawn(|| {
                        let cancel = (&Resolver::default(), &ends);
                        let key = [key; 32];
                        sync::connect_live(&other, &key, host, dir.path(), cancel, &|_| {});
                    });
                    let wait = if taken { LIMIT } else { Duration::from_secs(2) };
                    let linked = notices.recv_timeout(wait).is_ok();
                    ends.stop();
                    assert_eq!(linked, taken, "key {key}");
                });
            }
            stop.stop();
        });
    }

    #[test]
    fn two_callers_stay_linked_side_by_side() {
        let dir = tempfile::tempdir().unwrap();
        let host = if cfg!(target_os = "macos") {
            "127.0.0.1"
        } else {
            "127.0.0.5"
        };
        // Beside the other test, which may hold the port on a Mac.
        let address = SocketAddr::new(host.parse().unwrap(), 0);
        let listener = sync::bind(address).unwrap();
        let address = listener.local_addr().unwrap();
        let mac = computer(&dir.path().join("mac"));
        let ended = Arc::new(Mutex::new(0));
        let notify: Arc<dyn Notify> = {
            let ended = ended.clone();
            Arc::new(move |notice| {
                *ended.lock().unwrap() += usize::from(matches!(notice, Notice::Unlinked(_)));
            })
        };
        let count = Arc::new(Mutex::new(0));
        let each = || counted(&count, &notify);
        let stop = Stop::default();
        let first_ends = stop.child();
        thread::scope(|scope| {
            scope.spawn(|| sync::listen(&mac, &[[1; 32], [2; 32]], &listener, &each, &stop));
            let others = [1, 2].map(|key: u8| {
                let other = computer(&dir.path().join(key.to_string()));
                let shared = other.clone();
                let stop = if key == 1 { &first_ends } else { &stop };
                scope.spawn(move || {
                    sync::connect_to(&shared, &[key; 32], address, stop);
                });
                other
            });
            mac.history().add_text("one", "Mac").unwrap();
            mac.send();
            others.iter().for_each(|other| has(other, &["one"]));
            thread::sleep(Duration::from_secs(1));
            mac.history().add_text("two", "Mac").unwrap();
            mac.send();
            others.iter().for_each(|other| has(other, &["two", "one"]));
            assert_eq!(*ended.lock().unwrap(), 0);
            // One goes, and this one still counts as linked.
            first_ends.stop();
            let start = Instant::now();
            while *count.lock().unwrap() != 1 {
                assert!(start.elapsed() < LIMIT);
                thread::sleep(Duration::from_millis(10));
            }
            mac.history().add_text("three", "Mac").unwrap();
            mac.send();
            has(&others[1], &["three", "two", "one"]);
            assert_eq!(*ended.lock().unwrap(), 0);
            stop.stop();
        });
    }
}
