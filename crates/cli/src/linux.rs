//! The clipboard on Linux.
//!
//! GNOME lets a background program watch the clipboard only through X11, which
//! it keeps in step with Wayland apps.
use anyhow::{Context, Result, ensure};
use hubclip_core::service::{Board, Copied, Keep};
use std::collections::{HashMap, VecDeque};
use std::io::{Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::net::UnixStream;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};
use x11rb::connection::Connection;
use x11rb::protocol::Event;
use x11rb::protocol::xfixes::{ConnectionExt as _, SelectionEventMask};
use x11rb::protocol::xproto::*;
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;
use x11rb::{CURRENT_TIME, NONE};

const ANSWER: Duration = Duration::from_secs(2);
const LIMIT: usize = hubclip_core::clipboard::MAX_IMAGE;
/// Larger content goes in steps of this size (the INCR part of ICCCM).
const STEP: usize = 200_000;

/// What to put there, or None to empty it.
type Job = Option<Copied>;

/// Puts things on the clipboard from another thread.
pub struct Setter {
    queue: Sender<Job>,
    wake: UnixStream,
}

impl Board for Setter {
    fn set(&self, content: Copied) -> Result<()> {
        self.offer(content)
    }

    fn offer(&self, content: Copied) -> Result<()> {
        self.enqueue(Some(content))
    }

    fn clear(&self) -> Result<()> {
        self.enqueue(None)
    }
}

impl Setter {
    fn enqueue(&self, job: Job) -> Result<()> {
        self.queue.send(job).ok().context("the desktop ended")?;
        let _ = (&self.wake).write(&[0]);
        Ok(())
    }
}

x11rb::atom_manager! {
    Atoms: AtomsCookie {
        CLIPBOARD, TARGETS, TIMESTAMP, INCR, UTF8_STRING, HUBCLIP,
        PNG: b"image/png",
        PLAIN: b"text/plain;charset=utf-8",
        FILES: b"text/uri-list",
        SECRET: b"x-kde-passwordManagerHint",
    }
}

pub struct Clipboard {
    x: RustConnection,
    window: Window,
    atoms: Atoms,
    queue: Receiver<Job>,
    /// Taken from the queue, but not done yet.
    waiting: VecDeque<Job>,
    wake: UnixStream,
    skips_private: Arc<AtomicBool>,
    /// Another program copied something that is not read yet.
    changed: bool,
    /// What this program has on the clipboard, and since when.
    offered: Option<(Copied, Timestamp)>,
    /// Content being handed over in steps, by window and property.
    transfers: HashMap<(Window, Atom), (Vec<u8>, usize, Atom)>,
}

impl Clipboard {
    /// `skips_private` leaves out what password managers mark as secret.
    pub fn open(skips_private: Arc<AtomicBool>) -> Result<(Self, Setter)> {
        let (x, screen) = x11rb::connect(None).context("connecting to the desktop")?;
        let window = x.generate_id()?;
        let events = CreateWindowAux::new().event_mask(EventMask::PROPERTY_CHANGE);
        let root = x.setup().roots[screen].root;
        x.create_window(
            0,
            window,
            root,
            0,
            0,
            1,
            1,
            0,
            WindowClass::INPUT_ONLY,
            0,
            &events,
        )?;
        let atoms = Atoms::new(&x)?.reply()?;
        x.xfixes_query_version(5, 0)?.reply()?;
        x.xfixes_select_selection_input(
            window,
            atoms.CLIPBOARD,
            SelectionEventMask::SET_SELECTION_OWNER,
        )?;
        x.sync()?;
        let (ours, theirs) = UnixStream::pair()?;
        ours.set_nonblocking(true)?;
        theirs.set_nonblocking(true)?;
        let (sender, queue) = mpsc::channel();
        let setter = Setter {
            queue: sender,
            wake: theirs,
        };
        let clipboard = Clipboard {
            x,
            window,
            atoms,
            queue,
            waiting: VecDeque::new(),
            wake: ours,
            skips_private,
            changed: false,
            offered: None,
            transfers: HashMap::new(),
        };
        Ok((clipboard, setter))
    }

    /// Calls `reading` before it reads what another program copied, and gives
    /// the result what it read. Ends with the desktop.
    pub fn run<'a>(mut self, reading: &dyn Fn() -> Keep<'a>) -> Result<()> {
        loop {
            self.x.flush()?;
            if let Some(event) = self.x.poll_for_event()? {
                self.handle(&event);
            } else if std::mem::take(&mut self.changed) {
                let keep = reading();
                self.waiting.extend(self.queue.try_iter());
                if let Some(clear) = self.waiting.iter().rposition(Option::is_none) {
                    // What is there now is to go, so it is not read.
                    self.waiting.drain(..clear);
                    continue;
                }
                match self.read() {
                    Ok(Some(content)) => keep(content),
                    Ok(None) => {}
                    Err(e) => hubclip_core::log!("clipboard: not read: {e:#}"),
                }
            } else if let Some(job) = self
                .waiting
                .pop_front()
                .or_else(|| self.queue.try_recv().ok())
            {
                // GNOME puts back what was there if the clipboard has no owner,
                // so emptying it means an empty text.
                let content = job.unwrap_or_else(|| Copied::Text(String::new()));
                if let Err(e) = self.offer(content) {
                    hubclip_core::log!("clipboard: not set: {e:#}");
                }
            } else {
                self.sleep(-1)?;
                while matches!(self.wake.read(&mut [0; 64]), Ok(1..)) {}
            }
        }
    }

    fn sleep(&self, milliseconds: i32) -> Result<()> {
        let wait = |fd| libc::pollfd {
            fd,
            events: libc::POLLIN,
            revents: 0,
        };
        let mut fds = [
            wait(self.x.stream().as_raw_fd()),
            wait(self.wake.as_raw_fd()),
        ];
        // SAFETY: `fds` outlives the call and its length is right.
        if unsafe { libc::poll(fds.as_mut_ptr(), fds.len() as _, milliseconds) } < 0 {
            let e = std::io::Error::last_os_error();
            ensure!(e.kind() == std::io::ErrorKind::Interrupted, e);
        }
        Ok(())
    }

    /// Answers other programs and notes when one of them copies something.
    fn handle(&mut self, event: &Event) {
        match event {
            Event::XfixesSelectionNotify(e) => {
                self.changed = e.owner != self.window && e.owner != NONE;
            }
            Event::SelectionClear(_) => self.offered = None,
            Event::SelectionRequest(e) => {
                // The asking program may be gone; that is its affair.
                let _ = self.answer(e);
            }
            Event::PropertyNotify(e) if e.state == Property::DELETE => {
                let _ = self.step(e.window, e.atom);
            }
            _ => {}
        }
    }

    fn read(&mut self) -> Result<Option<Copied>> {
        let a = self.atoms;
        let Some(list) = self.fetch(a.TARGETS)? else {
            return Ok(None);
        };
        let formats: Vec<Atom> = list
            .as_chunks::<4>()
            .0
            .iter()
            .map(|b| u32::from_ne_bytes(*b))
            .collect();
        // Copied files also offer their paths as text.
        if formats.contains(&a.FILES) {
            return Ok(None);
        }
        if self.skips_private.load(Ordering::Relaxed)
            && formats.contains(&a.SECRET)
            && self
                .fetch(a.SECRET)?
                .is_some_and(|v| v.starts_with(b"secret"))
        {
            return Ok(None);
        }
        for format in [a.UTF8_STRING, a.PLAIN] {
            if formats.contains(&format)
                && let Some(text) = self.fetch(format)?
                && !text.is_empty()
            {
                return Ok(Some(Copied::Text(String::from_utf8(text)?)));
            }
        }
        if formats.contains(&a.PNG) {
            return Ok(self.fetch(a.PNG)?.map(Copied::Png));
        }
        Ok(None)
    }

    fn fetch(&mut self, format: Atom) -> Result<Option<Vec<u8>>> {
        let (clipboard, property) = (self.atoms.CLIPBOARD, self.atoms.HUBCLIP);
        self.x.delete_property(self.window, property)?;
        self.x
            .convert_selection(self.window, clipboard, format, property, CURRENT_TIME)?;
        let ready = self.wait(|e| match e {
            Event::SelectionNotify(e) if e.target == format => Some(e.property != NONE),
            _ => None,
        })?;
        if !ready {
            return Ok(None);
        }
        let (kind, first) = self.take(property)?;
        if kind != self.atoms.INCR {
            return Ok(Some(first));
        }
        let mut whole = Vec::new();
        loop {
            self.wait(|e| match e {
                Event::PropertyNotify(e)
                    if e.atom == property && e.state == Property::NEW_VALUE =>
                {
                    Some(())
                }
                _ => None,
            })?;
            let (_, part) = self.take(property)?;
            if part.is_empty() {
                return Ok(Some(whole));
            }
            whole.extend(part);
            ensure!(whole.len() <= LIMIT, "too large");
        }
    }

    /// Reads a property and deletes it, which asks for the next step.
    fn take(&self, property: Atom) -> Result<(Atom, Vec<u8>)> {
        let r = self
            .x
            .get_property(
                true,
                self.window,
                property,
                AtomEnum::ANY,
                0,
                LIMIT as u32 / 4,
            )?
            .reply()?;
        Ok((r.type_, r.value))
    }

    fn wait<T>(&mut self, mut wanted: impl FnMut(&Event) -> Option<T>) -> Result<T> {
        let end = Instant::now() + ANSWER;
        loop {
            self.x.flush()?;
            while let Some(event) = self.x.poll_for_event()? {
                if let Some(found) = wanted(&event) {
                    return Ok(found);
                }
                self.handle(&event);
                // The newer copy is read next.
                ensure!(!self.changed, "it changed again");
            }
            let left = end.saturating_duration_since(Instant::now());
            ensure!(
                !left.is_zero(),
                "the program that copied it does not answer"
            );
            self.sleep(left.as_millis() as i32 + 1)?;
        }
    }

    fn offer(&mut self, content: Copied) -> Result<()> {
        // Owning the clipboard takes a real server time; an empty change to a
        // property of our own gives one.
        self.x.change_property8(
            PropMode::APPEND,
            self.window,
            self.atoms.TIMESTAMP,
            AtomEnum::STRING,
            &[],
        )?;
        let property = self.atoms.TIMESTAMP;
        let time = self.wait(|e| match e {
            Event::PropertyNotify(e) if e.atom == property => Some(e.time),
            _ => None,
        })?;
        self.x
            .set_selection_owner(self.window, self.atoms.CLIPBOARD, time)?;
        self.offered = Some((content, time));
        Ok(())
    }

    fn answer(&mut self, e: &SelectionRequestEvent) -> Result<()> {
        let a = self.atoms;
        // Old programs leave the property out.
        let property = if e.property == NONE {
            e.target
        } else {
            e.property
        };
        let mut given = true;
        match &self.offered {
            Some((content, time)) => {
                let (formats, bytes): (&[Atom], &[u8]) = match content {
                    Copied::Text(t) => (&[a.UTF8_STRING, a.PLAIN], t.as_bytes()),
                    Copied::Png(b) => (&[a.PNG], b),
                };
                if e.target == a.TARGETS {
                    let list = [&[a.TARGETS, a.TIMESTAMP], formats].concat();
                    self.x.change_property32(
                        PropMode::REPLACE,
                        e.requestor,
                        property,
                        AtomEnum::ATOM,
                        &list,
                    )?;
                } else if e.target == a.TIMESTAMP {
                    self.x.change_property32(
                        PropMode::REPLACE,
                        e.requestor,
                        property,
                        AtomEnum::INTEGER,
                        &[*time],
                    )?;
                } else if !formats.contains(&e.target) {
                    given = false;
                } else if bytes.len() <= STEP {
                    self.x.change_property8(
                        PropMode::REPLACE,
                        e.requestor,
                        property,
                        e.target,
                        bytes,
                    )?;
                } else {
                    let events =
                        ChangeWindowAttributesAux::new().event_mask(EventMask::PROPERTY_CHANGE);
                    if e.requestor != self.window {
                        self.x.change_window_attributes(e.requestor, &events)?;
                    }
                    self.x.change_property32(
                        PropMode::REPLACE,
                        e.requestor,
                        property,
                        a.INCR,
                        &[bytes.len() as u32],
                    )?;
                    self.transfers
                        .insert((e.requestor, property), (bytes.to_vec(), 0, e.target));
                }
            }
            None => given = false,
        }
        let reply = SelectionNotifyEvent {
            response_type: SELECTION_NOTIFY_EVENT,
            sequence: 0,
            time: e.time,
            requestor: e.requestor,
            selection: e.selection,
            target: e.target,
            property: if given { property } else { NONE },
        };
        self.x
            .send_event(false, e.requestor, EventMask::NO_EVENT, reply)?;
        Ok(())
    }

    /// The asking program took one step; gives the next, ending with an empty one.
    fn step(&mut self, window: Window, property: Atom) -> Result<()> {
        let Some((bytes, at, format)) = self.transfers.get_mut(&(window, property)) else {
            return Ok(());
        };
        let end = bytes.len().min(*at + STEP);
        self.x.change_property8(
            PropMode::REPLACE,
            window,
            property,
            *format,
            &bytes[*at..end],
        )?;
        if *at == bytes.len() {
            self.transfers.remove(&(window, property));
        } else {
            *at = end;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::thread;

    /// Needs an X server of its own, so it is not part of a normal run:
    /// `xvfb-run -a cargo test -p hubclip -- --ignored`
    #[test]
    #[ignore = "changes the clipboard of the desktop it runs on"]
    fn hands_content_to_another_program_whole() {
        let (a, set_a) = Clipboard::open(Arc::new(AtomicBool::new(true))).unwrap();
        let (b, set_b) = Clipboard::open(Arc::new(AtomicBool::new(true))).unwrap();
        let (tx, rx) = mpsc::channel();
        let from_a = tx.clone();
        thread::spawn(move || a.run(&|| Box::new(|c| from_a.send(("a", c)).unwrap())));
        // Clears between noticing a copy and reading it.
        let clearing = Arc::new(AtomicBool::new(false));
        let clears = clearing.clone();
        thread::spawn(move || {
            b.run(&|| {
                if clears.swap(false, Ordering::Relaxed) {
                    set_b.clear().unwrap();
                }
                Box::new(|c| tx.send(("b", c)).unwrap())
            })
        });
        let next = || rx.recv_timeout(Duration::from_secs(3)).unwrap();

        set_a.set(Copied::Text("会议 3 点".into())).unwrap();
        assert!(matches!(next(), ("b", Copied::Text(t)) if t == "会议 3 点"));
        // Large enough to go in steps, and an exact number of them.
        let png: Vec<u8> = (0..STEP * 5).map(|i| (i % 251) as u8).collect();
        set_a.set(Copied::Png(png.clone())).unwrap();
        assert!(matches!(next(), ("b", Copied::Png(p)) if p == png));
        // Emptied, it holds nothing to paste, and that is no copy either.
        set_a.set(Copied::Text("password".into())).unwrap();
        assert!(matches!(next(), ("b", Copied::Text(t)) if t == "password"));
        set_a.clear().unwrap();
        // Neither records what it put there itself.
        assert!(rx.recv_timeout(Duration::from_millis(300)).is_err());
        clearing.store(true, Ordering::Relaxed);
        set_a.set(Copied::Text("password".into())).unwrap();
        assert!(rx.recv_timeout(Duration::from_millis(300)).is_err());
        set_a.set(Copied::Text("later".into())).unwrap();
        assert!(matches!(next(), ("b", Copied::Text(t)) if t == "later"));
    }
}
