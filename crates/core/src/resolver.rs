//! Keeps the OS name lookup off the connection workers. It has no portable
//! cancel operation, so each module reuses one resolver across settings.
use crate::{address, stop::Stop};
use anyhow::{Result, bail, ensure};
use std::net::{IpAddr, Ipv4Addr};
use std::sync::mpsc::{self, SyncSender, TryRecvError, TrySendError};
use std::sync::{Arc, OnceLock};
use std::thread;
use std::time::Duration;

const POLL: Duration = Duration::from_millis(25);

struct Query {
    host: String,
    port: u16,
    answer: mpsc::Sender<Result<Vec<IpAddr>>>,
    wake: Arc<thread::Thread>,
}

#[derive(Default)]
pub(crate) struct Resolver(OnceLock<SyncSender<Query>>);

impl Resolver {
    pub(crate) fn resolve(&self, host: &str, port: u16, stop: &Stop) -> Result<Vec<IpAddr>> {
        ensure!(!stop.is_stopped(), "the settings changed");
        if let Ok(ip) = host.parse::<Ipv4Addr>() {
            return Ok(vec![ip.into()]);
        }
        let requests = self.0.get_or_init(|| serve(address::resolve));
        let (answer, reply) = mpsc::channel();
        let wake = stop.wake_thread();
        let mut query = Query {
            host: host.into(),
            port,
            answer,
            wake,
        };
        loop {
            ensure!(!stop.is_stopped(), "the settings changed");
            match requests.try_send(query) {
                Ok(()) => break,
                Err(TrySendError::Full(pending)) => query = pending,
                Err(TrySendError::Disconnected(_)) => bail!("the name resolver ended"),
            }
            stop.wait(POLL);
        }
        while !stop.is_stopped() {
            match reply.try_recv() {
                Ok(result) => return result,
                // Either a reply or a stop wakes us. The timeout also lets
                // us notice if the resolver thread panics and drops the reply.
                Err(TryRecvError::Empty) => thread::park_timeout(Duration::from_secs(1)),
                Err(TryRecvError::Disconnected) => bail!("the name resolver ended"),
            }
        }
        bail!("the settings changed")
    }
}

fn serve(lookup: impl Fn(&str, u16) -> Result<Vec<IpAddr>> + Send + 'static) -> SyncSender<Query> {
    // A cancelled worker leaves no queued lookup. The OS can finish its one
    // outstanding query, and the next worker can use an IP during that time.
    let (send, receive) = mpsc::sync_channel::<Query>(0);
    thread::spawn(move || {
        for query in receive {
            let _ = query.answer.send(lookup(&query.host, query.port));
            query.wake.unpark();
        }
    });
    send
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_slow_name_lookup_does_not_keep_the_old_worker_alive() {
        let (started, lookup_started) = mpsc::channel();
        let (answer, allow_answer) = mpsc::channel();
        let resolver = Resolver(OnceLock::from(serve(move |_, _| {
            started.send(()).unwrap();
            let _ = allow_answer.recv_timeout(Duration::from_secs(5));
            Ok(vec![[192, 0, 2, 8].into()])
        })));
        let cancel = Stop::default();
        let limit = Duration::from_secs(1);
        let (ended, worker_ended) = mpsc::channel();

        thread::scope(|scope| {
            scope.spawn(|| {
                assert!(resolver.resolve("peer.example", 47815, &cancel).is_err());
                ended.send(()).unwrap();
            });
            lookup_started.recv_timeout(limit).unwrap();
            cancel.stop();
            worker_ended.recv_timeout(limit).unwrap();
            assert_eq!(
                resolver
                    .resolve("192.0.2.9", 47815, &Stop::default())
                    .unwrap(),
                vec![IpAddr::from([192, 0, 2, 9])]
            );
            answer.send(()).unwrap();
        });
    }
}
