//! Keeps a learning pause alive over a link, with an expiry on the other end.
use super::Shared;
use crate::live::{Live, Pause};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

pub(super) const CAPABILITY: &[u8] = b"hubclip:pause-following:1";
const MAX_SECONDS: u8 = 60;
const RENEW: Duration = Duration::from_secs(10);

impl Shared {
    /// With the service's live settings attached, pauses button following
    /// here and asks a capable peer to pause while held. The request travels
    /// asynchronously over the clipboard link.
    /// Call outside the history lock, including when dropping the guard.
    pub fn pause_for_learning(self: &Arc<Self>) -> LearningPause {
        let local = self.live.as_ref().map(|live| live.pause());
        let _history = self.history();
        self.learning.fetch_add(1, Ordering::Relaxed);
        self.send();
        LearningPause {
            shared: self.clone(),
            _local: local,
        }
    }
}

/// Keeps both computers from following button presses while learning.
#[must_use = "keep the guard while learning the button"]
pub struct LearningPause {
    shared: Arc<Shared>,
    _local: Option<Pause>,
}

impl Drop for LearningPause {
    fn drop(&mut self) {
        // Use the sender's lock so a change just before it waits still wakes it.
        let _history = self.shared.history();
        self.shared.learning.fetch_sub(1, Ordering::Relaxed);
        self.shared.send();
    }
}

#[derive(Default)]
pub(super) struct Outgoing(Option<Instant>);

impl Outgoing {
    pub(super) fn update(&mut self, shared: &Shared, now: Instant) -> Option<u8> {
        if shared.learning.load(Ordering::Relaxed) != 0 {
            if self.0.is_none_or(|renew| now >= renew) {
                self.0 = Some(now + RENEW);
                return Some(MAX_SECONDS);
            }
        } else if self.0.take().is_some() {
            return Some(0);
        }
        None
    }

    pub(super) fn until_renewal(&self, now: Instant) -> Option<Duration> {
        self.0.map(|renew| renew.saturating_duration_since(now))
    }
}

pub(super) fn expires_at(seconds: u8) -> Option<Instant> {
    (seconds != 0).then(|| Instant::now() + Duration::from_secs(seconds.min(MAX_SECONDS).into()))
}

/// The receiver owns the channel. Closing it drops this link's guard, even
/// when the sender is still unwinding. The timer also runs during transfers.
pub(super) fn hold_remote(live: &Live, updates: Receiver<Option<Instant>>) {
    let mut pause = None;
    let mut deadline: Option<Instant> = None;
    loop {
        let next = match deadline {
            Some(until) if until <= Instant::now() => Ok(None),
            Some(until) => updates.recv_timeout(until.saturating_duration_since(Instant::now())),
            None => updates.recv().map_err(|_| RecvTimeoutError::Disconnected),
        };
        deadline = match next {
            Ok(Some(until)) if until > Instant::now() => {
                pause.get_or_insert_with(|| live.pause_new_presses());
                Some(until)
            }
            Ok(_) | Err(RecvTimeoutError::Timeout) => {
                pause = None;
                None
            }
            Err(RecvTimeoutError::Disconnected) => return,
        };
    }
}
