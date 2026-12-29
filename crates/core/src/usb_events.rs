//! Reads USB events without falling behind.
//!
//! One press of a hub's button makes the system send well over a hundred
//! messages, of which a handful are about USB devices. The USB library says
//! `Pending` for each of the others and wakes the task at once. Someone who
//! pauses at every `Pending` reads the last device seconds too late.
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::task::{Context, Poll, Wake, Waker};
use std::thread::{self, Thread};
use std::time::{Duration, Instant};

struct Bell {
    rung: AtomicBool,
    thread: Thread,
}

impl Wake for Bell {
    fn wake(self: Arc<Self>) {
        self.rung.store(true, SeqCst);
        self.thread.unpark();
    }
}

/// The next event, or None once there was nothing to read for `quiet`, or
/// when `cancelled`.
pub(crate) fn next<T>(
    mut poll: impl FnMut(&mut Context) -> Poll<T>,
    quiet: Duration,
    cancelled: impl Fn() -> bool,
) -> Option<T> {
    let bell = Arc::new(Bell {
        rung: AtomicBool::new(false),
        thread: thread::current(),
    });
    let waker = Waker::from(bell.clone());
    let mut context = Context::from_waker(&waker);
    while !cancelled() {
        if let Poll::Ready(event) = poll(&mut context) {
            return Some(event);
        }
        let end = Instant::now() + quiet;
        while !bell.rung.swap(false, SeqCst) {
            let left = end.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return None;
            }
            thread::park_timeout(left);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_about_other_things_do_not_delay_a_device() {
        let mut others = 300;
        let started = Instant::now();
        let event = next(
            |context| {
                if others == 0 {
                    return Poll::Ready("link");
                }
                others -= 1;
                context.waker().wake_by_ref();
                Poll::Pending
            },
            Duration::from_millis(30),
            || false,
        );
        assert_eq!(event, Some("link"));
        // Pausing at each of them would take 9 s.
        assert!(started.elapsed() < Duration::from_secs(1));
    }

    #[test]
    fn says_when_it_is_quiet_or_cancelled() {
        let quiet = Duration::from_millis(30);
        let started = Instant::now();
        assert_eq!(next(|_| Poll::<()>::Pending, quiet, || false), None);
        assert!(started.elapsed() >= quiet);
        assert_eq!(next(|_| Poll::Ready(()), quiet, || true), None);
    }
}
