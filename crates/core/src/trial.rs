//! Tries an HDMI input with a fallback owned by the service.

use crate::tv::{Pairing, Tv};
use anyhow::{Context, Result, ensure};
use std::sync::{Arc, mpsc};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

const TRIAL_TIME: Duration = Duration::from_secs(8);
const SETTLE_TIME: Duration = Duration::from_secs(3);
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// Interprets the foreground app from `Tv::on_screen`. Other apps and standby
/// leave the input for the user to choose.
pub fn hdmi_input(app: &str) -> Option<u8> {
    match app {
        "com.webos.app.hdmi1" => Some(1),
        "com.webos.app.hdmi2" => Some(2),
        "com.webos.app.hdmi3" => Some(3),
        "com.webos.app.hdmi4" => Some(4),
        _ => None,
    }
}

/// The commands a trial needs on one connection.
pub trait TrialTv: Send {
    /// Returns the foreground app ID, or an empty string when the TV is off.
    fn on_screen(&mut self) -> Result<String>;
    fn switch_input(&mut self, hdmi: u8) -> Result<()>;
    fn launch(&mut self, app: &str) -> Result<()>;
}

impl TrialTv for Tv {
    fn on_screen(&mut self) -> Result<String> {
        Tv::on_screen(self)
    }

    fn switch_input(&mut self, hdmi: u8) -> Result<()> {
        Tv::switch_input(self, hdmi)
    }

    fn launch(&mut self, app: &str) -> Result<()> {
        Tv::launch(self, app)
    }
}

type Connect = dyn Fn() -> Result<Box<dyn TrialTv>> + Send + Sync;

/// Keep one of these per TV in the service so closing the window cannot
/// interrupt the countdown.
pub struct Trial {
    connect: Arc<Connect>,
    duration: Duration,
    active: Option<Active>,
}

struct Active {
    deadline: Instant,
    decision: Option<mpsc::Sender<Decision>>,
    worker: JoinHandle<Result<bool>>,
}

enum Decision {
    Confirm(Instant),
    Replace(Attempt),
}

struct Attempt {
    hdmi: u8,
    ready: mpsc::Sender<Instant>,
    decision: mpsc::Receiver<Decision>,
}

impl Trial {
    /// Uses an existing pairing so trying an input needs no pairing prompt.
    pub fn for_tv(host: String, pairing: Pairing) -> Self {
        Self::new(move || {
            Ok(Box::new(
                Tv::connect(&host, Some(&pairing), Duration::ZERO)?.0,
            ))
        })
    }

    /// Opens a connection when needed, including after a lost connection.
    pub fn new(connect: impl Fn() -> Result<Box<dyn TrialTv>> + Send + Sync + 'static) -> Self {
        Self {
            connect: Arc::new(connect),
            duration: TRIAL_TIME,
            active: None,
        }
    }

    /// Replaces a running trial without restoring in between. Starts the countdown
    /// once the tried input is reported or the picture has had time to settle.
    pub fn start(&mut self, hdmi: u8) -> Result<()> {
        ensure!((1..=4).contains(&hdmi), "choose an HDMI input from 1 to 4");
        loop {
            let (send, decision) = mpsc::channel();
            let (ready, started) = mpsc::channel();
            let attempt = Attempt {
                hdmi,
                ready,
                decision,
            };
            let previous = self.active.take();
            let replacing = previous.is_some();
            let worker = if let Some(previous) = previous {
                if let Some(send) = previous
                    .decision
                    .filter(|_| Instant::now() < previous.deadline)
                {
                    let _ = send.send(Decision::Replace(attempt));
                    previous.worker
                } else {
                    join(previous.worker)?;
                    continue;
                }
            } else {
                let duration = self.duration;
                let connect = self.connect.clone();
                thread::Builder::new()
                    .name("hubclip-hdmi-trial".into())
                    .spawn(move || run_trial(&*connect, duration, attempt))
                    .context("starting the HDMI trial thread")?
            };

            if let Ok(deadline) = started.recv() {
                self.active = Some(Active {
                    deadline,
                    decision: Some(send),
                    worker,
                });
                return Ok(());
            }
            // The old worker may have reached its deadline while we sent the replacement.
            join(worker)?;
            ensure!(replacing, "the HDMI trial ended before it started");
        }
    }

    /// Rounds up so zero means there is no time left to confirm.
    pub fn seconds_left(&self) -> u64 {
        let Some(active) = self
            .active
            .as_ref()
            .filter(|active| active.decision.is_some())
        else {
            return 0;
        };
        let left = active.deadline.saturating_duration_since(Instant::now());
        left.as_secs() + u64::from(left.subsec_nanos() != 0)
    }

    /// Keeps the tried input if the countdown is still running.
    pub fn confirm(&mut self) -> Result<bool> {
        let Some(active) = self.active.as_mut() else {
            return Ok(false);
        };
        let Some(decision) = active.decision.take() else {
            return Ok(false);
        };
        // Use the time the service received the decision so a delayed worker
        // does not reject a confirmation it already had before the deadline.
        let _ = decision.send(Decision::Confirm(Instant::now()));
        join(self.active.take().unwrap().worker)
    }

    /// Ends the countdown and asks the worker to restore without waiting for
    /// the TV. The next start waits for restoration and reports any error.
    pub fn cancel(&mut self) {
        if let Some(active) = &mut self.active {
            drop(active.decision.take());
        }
    }

    /// A new wizard trial must wait until the previous picture is restored.
    pub(crate) fn restore(&mut self) -> Result<()> {
        self.cancel();
        if let Some(active) = self.active.take() {
            join(active.worker)?;
        }
        Ok(())
    }
}

impl Drop for Trial {
    fn drop(&mut self) {
        self.cancel();
    }
}

fn join(worker: JoinHandle<Result<bool>>) -> Result<bool> {
    worker
        .join()
        .map_err(|_| anyhow::anyhow!("the HDMI trial thread stopped unexpectedly"))?
}

struct Picture {
    before: String,
    tried: String,
    seen: bool,
}

fn run_trial(connect: &Connect, duration: Duration, mut attempt: Attempt) -> Result<bool> {
    let mut tv = connect().context("connecting to the TV for an HDMI trial")?;
    let app = tv.on_screen().context("checking what the TV is showing")?;
    ensure!(
        !app.is_empty(),
        "the TV is in standby; turn it on to try an input"
    );
    let mut picture = Picture {
        before: app.clone(),
        tried: app,
        seen: true,
    };

    loop {
        try_input(&mut tv, connect, &mut picture, attempt.hdmi)?;
        let deadline = Instant::now() + duration;
        let _ = attempt.ready.send(deadline);
        let left = deadline.saturating_duration_since(Instant::now());
        match attempt.decision.recv_timeout(left) {
            Ok(Decision::Confirm(at)) if at < deadline => return Ok(true),
            Ok(Decision::Replace(next)) => {
                let app = tv.on_screen().or_else(|_| {
                    tv = connect()
                        .context("reconnecting to check the picture before the next trial")?;
                    tv.on_screen()
                });
                let app = match app {
                    Ok(app) => app,
                    Err(error) => {
                        restore(&mut *tv, connect, &picture)?;
                        return Err(error).context("checking what the TV is showing");
                    }
                };
                if app == picture.tried {
                    picture.seen = true;
                } else if picture.seen {
                    // Only a report after the tried picture was seen can replace the baseline.
                    ensure!(
                        !app.is_empty(),
                        "the TV is in standby; turn it on to try an input"
                    );
                    picture.before = app.clone();
                    picture.tried = app;
                }
                attempt = next;
            }
            _ => {
                restore(&mut *tv, connect, &picture)?;
                return Ok(false);
            }
        }
    }
}

fn try_input(
    tv: &mut Box<dyn TrialTv>,
    connect: &Connect,
    picture: &mut Picture,
    hdmi: u8,
) -> Result<()> {
    let tried = format!("com.webos.app.hdmi{hdmi}");
    let switched = picture.tried != tried;
    if !switched && picture.seen {
        return Ok(());
    }
    picture.tried = tried;
    picture.seen = false;
    let result = (if switched {
        tv.switch_input(hdmi)
    } else {
        Ok(())
    })
    .and_then(|()| {
        let deadline = Instant::now() + SETTLE_TIME;
        wait_for_picture(&mut **tv, &picture.tried, deadline).or_else(|_| {
            *tv = connect().context("reconnecting to check the tried HDMI input")?;
            wait_for_picture(&mut **tv, &picture.tried, deadline)
        })
    });
    match result {
        Ok(seen) => {
            picture.seen = seen;
            Ok(())
        }
        Err(error) => {
            // The TV may have switched before the reply was lost.
            restore(&mut **tv, connect, picture).with_context(|| {
                format!("the HDMI switch failed ({error:#}) and the picture could not be restored")
            })?;
            Err(error).context("trying the HDMI input")
        }
    }
}

fn wait_for_picture(tv: &mut dyn TrialTv, app: &str, deadline: Instant) -> Result<bool> {
    while Instant::now() < deadline {
        if tv.on_screen()? == app {
            return Ok(true);
        }
        let left = deadline.saturating_duration_since(Instant::now());
        thread::sleep(left.min(POLL_INTERVAL));
    }
    Ok(false)
}

fn restore(tv: &mut dyn TrialTv, connect: &Connect, picture: &Picture) -> Result<()> {
    if picture.seen && picture.before == picture.tried {
        return Ok(());
    }
    let mut returning = false;
    let first = restore_picture(tv, picture, &mut returning);
    let restored = match first {
        Ok(true) => true,
        Ok(false) => restore_picture(tv, picture, &mut returning)?,
        Err(_) => {
            let mut fresh = connect().context("reconnecting to the TV to restore the picture")?;
            // A lost reply may mean the picture is on its way back. If we never
            // saw the tried input, a report of the original may still be stale.
            (returning
                && picture.seen
                && wait_for_picture(&mut *fresh, &picture.before, Instant::now() + SETTLE_TIME)
                    .context("checking whether the picture was restored")?)
                || restore_picture(&mut *fresh, picture, &mut returning)?
        }
    };
    ensure!(restored, "the TV did not report the restored picture");
    Ok(())
}

fn restore_picture(tv: &mut dyn TrialTv, picture: &Picture, returning: &mut bool) -> Result<bool> {
    // Until the tried input has been seen, any other report may be stale.
    if !*returning && picture.seen && tv.on_screen()? != picture.tried {
        return Ok(true);
    }
    *returning = true;
    match hdmi_input(&picture.before) {
        Some(hdmi) => tv.switch_input(hdmi)?,
        None => tv.launch(&picture.before)?,
    }
    wait_for_picture(tv, &picture.before, Instant::now() + SETTLE_TIME)
}

#[cfg(test)]
mod tests;
