//! What was copied, newest first. Kept on disk, readable only by this user.
//!
//! Each platform watches its own clipboard and adds what it finds here. It must
//! not add anything a password manager marks as private.
use crate::config::{private_dir, write_private as write};
use crate::links;
use crate::login::Login;
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

const MAX_TEXT: usize = 1 << 20;
pub const MAX_IMAGE: usize = 64 << 20;
/// How far the clocks of the two computers may differ, in milliseconds.
const SKEW: u64 = 1000;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Content {
    Text(String),
    /// A PNG in the file `History::image` names.
    Image {
        width: u32,
        height: u32,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    /// From the content, so the same thing has the same id on every computer.
    pub id: String,
    pub content: Content,
    /// The computer it was copied on.
    pub source: String,
    /// Milliseconds since 1970.
    pub copied: u64,
    pub pinned: bool,
    /// It came from the other computer, so it need not go back there.
    #[serde(default)]
    pub received: bool,
}

/// When the history was last cleared, so that nothing from before returns.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
struct Cleared {
    /// Milliseconds since 1970.
    time: u64,
    /// What `Progress` holds now, from versions that knew one computer.
    #[serde(skip_serializing)]
    owed: Option<u64>,
    /// The clock was ahead when clearing, and right again by this time. Copies
    /// from then on are new, although `time` is later.
    since: Option<u64>,
}

/// How far one of the other computers is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
struct Progress {
    /// It has everything copied here up to this time.
    synced: u64,
    /// It still has to forget what it has up to this time.
    owed: Option<u64>,
}

pub struct History {
    dir: PathBuf,
    cleared: Cleared,
    /// How often this was cleared since it was opened.
    clears: u64,
    links: HashMap<links::Id, Progress>,
    /// For the link there was before each had its own progress.
    before: Option<Progress>,
    /// What was on the clipboard before this is not known.
    opened: u64,
    limit: usize,
    entries: Vec<Entry>,
}

impl History {
    /// Keeps `limit` entries besides the pinned ones.
    pub fn open(dir: &Path, limit: usize) -> Result<Self> {
        private_dir(dir)?;
        let index = dir.join("history.json");
        let entries = match fs::read(&index) {
            Ok(b) => serde_json::from_slice(&b)
                .with_context(|| format!("{} is damaged", index.display()))?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
            Err(e) => return Err(e.into()),
        };
        let cleared: Cleared = fs::read(dir.join("cleared"))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        let links = fs::read(dir.join("links"))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok());
        let before = links.is_none().then(|| Progress {
            synced: fs::read_to_string(dir.join("synced"))
                .ok()
                .and_then(|t| t.trim().parse().ok())
                .unwrap_or(0),
            owed: cleared.owed,
        });
        let mut history = History {
            dir: dir.into(),
            cleared,
            clears: 0,
            links: links.unwrap_or_default(),
            before,
            opened: now()?,
            limit,
            entries,
        };
        history.set_limit(limit)?;
        Ok(history)
    }

    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    pub fn image(&self, id: &str) -> PathBuf {
        self.dir.join(format!("{id}.png"))
    }

    /// False if there is nothing worth keeping, or it is too large.
    pub fn add_text(&mut self, text: &str, source: &str) -> Result<bool> {
        if text.trim().is_empty() || text.len() > MAX_TEXT {
            return Ok(false);
        }
        self.add(
            id(b"text", text.as_bytes()),
            Content::Text(text.into()),
            source,
        )?;
        Ok(true)
    }

    pub fn add_image(&mut self, png: &[u8], source: &str) -> Result<bool> {
        if png.len() > MAX_IMAGE {
            return Ok(false);
        }
        let (id, content) = self.keep_image(png)?;
        self.add(id, content, source)?;
        Ok(true)
    }

    fn keep_image(&self, png: &[u8]) -> Result<(String, Content)> {
        let (width, height) = png_size(png)?;
        let id = id(b"image", png);
        let file = self.image(&id);
        if !file.exists() {
            write(&file, png)?;
        }
        Ok((id, Content::Image { width, height }))
    }

    fn add(&mut self, id: String, content: Content, source: &str) -> Result<()> {
        // Copying the same thing again moves it to the top.
        let at = self.entries.iter().position(|e| e.id == id);
        let pinned = at.is_some_and(|i| self.entries.remove(i).pinned);
        let now = now()?;
        // Always later than the one before, even if the clock was set back.
        let newest = self.entries.first().map_or(0, |e| e.copied);
        let cleared = self.cleared.since.unwrap_or(self.cleared.time);
        let copied = now.max(newest.max(cleared).saturating_add(1));
        self.entries.insert(
            0,
            Entry {
                id,
                content,
                source: source.into(),
                copied,
                pinned,
                received: false,
            },
        );
        self.save()
    }

    /// Adds what the other computer copied. Returns it if it belongs on the
    /// clipboard: nothing here is newer, known or not.
    pub fn receive(
        &mut self,
        content: &[u8],
        image: bool,
        source: String,
        copied: u64,
    ) -> Result<Option<Entry>> {
        if copied <= self.cleared.time {
            // A clock that was ahead when clearing must not block copies until
            // it is that late. Others dated later than now are still from
            // before, by a clock that was ahead too.
            let now = now()?;
            let Some(since) = self.cleared.since else {
                if self.cleared.time > now {
                    self.set_cleared(Cleared {
                        since: Some(now),
                        ..self.cleared
                    })?;
                }
                return Ok(None);
            };
            if copied <= since || copied > now + SKEW {
                return Ok(None);
            }
        }
        let (id, content) = if image {
            self.keep_image(content)?
        } else {
            let text = std::str::from_utf8(content)?;
            (id(b"text", content), Content::Text(text.into()))
        };
        let mut pinned = false;
        if let Some(i) = self.entries.iter().position(|e| e.id == id) {
            if self.entries[i].copied >= copied {
                return Ok(None);
            }
            pinned = self.entries.remove(i).pinned;
        }
        let at = self.entries.partition_point(|e| e.copied > copied);
        let entry = Entry {
            id,
            content,
            source,
            copied,
            pinned,
            received: true,
        };
        self.entries.insert(at, entry.clone());
        self.save()?;
        Ok((at == 0 && copied > self.opened).then_some(entry))
    }

    /// The oldest entry copied here after `time`.
    pub fn next_after(&self, time: u64) -> Option<&Entry> {
        let newer = self.entries.iter().take_while(|e| e.copied > time);
        newer.filter(|e| !e.received).last()
    }

    /// Forgets about links that are no more. The first one here takes over
    /// what was known when there could be only one.
    pub(crate) fn set_links(&mut self, links: &[links::Id]) -> Result<()> {
        let Some(first) = links.first() else {
            return Ok(());
        };
        let mut next = self.links.clone();
        if let Some(before) = self.before {
            next.insert(first.clone(), before);
        }
        next.retain(|id, _| links.contains(id));
        for id in links {
            next.entry(id.clone()).or_default();
        }
        self.save_links(next)?;
        self.before = None;
        Ok(())
    }

    fn progress(&self, link: &str) -> Progress {
        self.links.get(link).copied().unwrap_or_default()
    }

    fn set_progress(&mut self, link: &str, progress: Progress) -> Result<()> {
        let mut next = self.links.clone();
        next.insert(link.into(), progress);
        self.save_links(next)
    }

    fn save_links(&mut self, links: HashMap<links::Id, Progress>) -> Result<()> {
        if links != self.links || self.before.is_some() {
            write(&self.dir.join("links"), &serde_json::to_vec(&links)?)?;
            self.links = links;
        }
        Ok(())
    }

    /// The computer at `link` has everything copied here up to this time.
    pub(crate) fn synced(&self, link: &str) -> u64 {
        self.progress(link).synced
    }

    pub(crate) fn set_synced(&mut self, link: &str, time: u64) -> Result<()> {
        let last = self.progress(link);
        let synced = last.synced.max(time);
        self.set_progress(link, Progress { synced, ..last })
    }

    pub fn set_pinned(&mut self, id: &str, pinned: bool) -> Result<()> {
        if let Some(e) = self.entries.iter_mut().find(|e| e.id == id) {
            e.pinned = pinned;
        }
        self.save()
    }

    pub fn remove(&mut self, id: &str) -> Result<()> {
        self.retain(|e| e.id != id)
    }

    /// Forgets everything that is not pinned, and takes nothing copied before
    /// now from other computers. Those at `links` are to forget it as well.
    pub(crate) fn clear(&mut self, links: &[links::Id]) -> Result<()> {
        let newest = self.entries.first().map_or(0, |e| e.copied);
        self.forget_until(now()?.max(newest))?;
        if !links.is_empty() {
            self.set_links(links)?;
            let mut next = self.links.clone();
            for progress in next.values_mut() {
                progress.owed = Some(self.cleared.time);
            }
            self.save_links(next)?;
        }
        self.retain(|e| e.pinned)?;
        self.sweep()
    }

    /// Forgets what was here when the other computer was cleared at `time`,
    /// apart from what is pinned here. False if something newer was copied.
    pub fn clear_until(&mut self, time: u64) -> Result<bool> {
        self.forget_until(time)?;
        self.retain(|e| e.pinned || e.copied > time)?;
        self.sweep()?;
        Ok(self.entries.iter().all(|e| e.copied <= time))
    }

    /// Changes with each clearing. What was read from the clipboard under
    /// another number is from before and must not be added.
    pub fn clears(&self) -> u64 {
        self.clears
    }

    /// Takes nothing copied up to `time` from the other computer any more.
    fn forget_until(&mut self, time: u64) -> Result<()> {
        self.clears += 1;
        let last = self.cleared;
        let (time, since) = if time >= last.time {
            (time, None)
        } else {
            (last.time, last.since.map(|since| since.max(time)))
        };
        self.set_cleared(Cleared {
            time,
            since,
            ..last
        })
    }

    /// Clears once after each login, if `wanted`. The first login it sees only
    /// counts from then on, so an update does not take the history away.
    pub fn logged_in(&mut self, login: &Login, wanted: bool) -> Result<bool> {
        let file = self.dir.join("login");
        let last = fs::read(&file)
            .ok()
            .and_then(|b| serde_json::from_slice::<Login>(&b).ok());
        let new = last.as_ref().is_some_and(|last| login.is_after(last));
        if new
            && wanted
            && let Err(e) = self.clear(&[])
        {
            // A picture some program holds goes the next time.
            ensure!(self.entries.iter().all(|e| e.pinned), e);
            crate::log!("clipboard: {e:#}");
        }
        if new || last.is_none() || last.is_some_and(|last| last.session.is_none()) {
            write(&file, &serde_json::to_vec(login)?)?;
        }
        Ok(new && wanted)
    }

    /// The time up to which the computer at `link` still has to forget.
    pub(crate) fn owed(&self, link: &str) -> Option<u64> {
        self.progress(link).owed
    }

    /// The computer at `link` has forgotten everything up to `time`.
    pub(crate) fn settle(&mut self, link: &str, time: u64) -> Result<()> {
        let last = self.progress(link);
        if last.owed.is_some_and(|owed| owed <= time) {
            self.set_progress(link, Progress { owed: None, ..last })?;
        }
        Ok(())
    }

    fn set_cleared(&mut self, cleared: Cleared) -> Result<()> {
        if cleared != self.cleared {
            write(&self.dir.join("cleared"), &serde_json::to_vec(&cleared)?)?;
            self.cleared = cleared;
        }
        Ok(())
    }

    /// Deletes pictures no entry names, such as after a crash.
    fn sweep(&self) -> Result<()> {
        for file in fs::read_dir(&self.dir)? {
            let path = file?.path();
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            let known = || self.entries.iter().any(|e| self.image(&e.id) == path);
            let unfinished = name.starts_with(".tmp");
            if unfinished || path.extension().is_some_and(|e| e == "png") && !known() {
                match fs::remove_file(&path) {
                    Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                        return Err(e).context("a picture could not be deleted");
                    }
                    _ => {}
                }
            }
        }
        Ok(())
    }

    pub fn set_limit(&mut self, limit: usize) -> Result<()> {
        self.limit = limit;
        self.save()
    }

    fn save(&mut self) -> Result<()> {
        let mut left = self.limit;
        self.retain(|e| {
            if !e.pinned {
                if left == 0 {
                    return false;
                }
                left -= 1;
            }
            true
        })
    }

    /// Writes the list before deleting images, so it never names a missing one.
    fn retain(&mut self, mut keep: impl FnMut(&Entry) -> bool) -> Result<()> {
        let (kept, gone): (Vec<_>, Vec<_>) = self.entries.drain(..).partition(|e| keep(e));
        self.entries = kept;
        write(
            &self.dir.join("history.json"),
            &serde_json::to_vec(&self.entries)?,
        )?;
        for e in gone {
            if matches!(e.content, Content::Image { .. }) {
                let _ = fs::remove_file(self.image(&e.id));
            }
        }
        Ok(())
    }
}

fn id(kind: &[u8], content: &[u8]) -> String {
    let digest = Sha256::new()
        .chain_update(kind)
        .chain_update([0])
        .chain_update(content)
        .finalize();
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

fn png_size(png: &[u8]) -> Result<(u32, u32)> {
    ensure!(
        png.len() > 24 && png.starts_with(b"\x89PNG\r\n\x1a\n") && &png[12..16] == b"IHDR",
        "not a PNG image"
    );
    let number = |at: usize| u32::from_be_bytes(png[at..at + 4].try_into().unwrap());
    Ok((number(16), number(20)))
}

fn now() -> Result<u64> {
    Ok(SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis() as u64)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("hubclip-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        d
    }

    fn png(width: u32) -> Vec<u8> {
        let mut b = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
        b.extend(width.to_be_bytes());
        b.extend(7u32.to_be_bytes());
        b.push(8);
        b
    }

    fn texts(h: &History) -> Vec<&str> {
        h.entries()
            .iter()
            .map(|e| match &e.content {
                Content::Text(t) => t.as_str(),
                Content::Image { .. } => "(image)",
            })
            .collect()
    }

    #[test]
    fn keeps_order_pins_and_limit_across_restarts() {
        let d = dir("order");
        let mut h = History::open(&d, 2).unwrap();
        h.add_text("a", "Mac").unwrap();
        let a = h.entries()[0].id.clone();
        h.set_pinned(&a, true).unwrap();
        for t in ["b", "c", "b", "d"] {
            assert!(h.add_text(t, "PC").unwrap());
        }
        assert!(!h.add_text(" \n", "PC").unwrap());
        assert_eq!(texts(&h), ["d", "b", "a"]);
        // Copied again, it moves up and stays pinned.
        h.add_text("a", "Mac").unwrap();

        let mut h = History::open(&d, 2).unwrap();
        assert_eq!(texts(&h), ["a", "d", "b"]);
        assert!(h.entries()[0].pinned);
        h.clear(&[]).unwrap();
        assert_eq!(texts(&h), ["a"]);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = |p: &Path| fs::metadata(p).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode(&d), 0o700);
            assert_eq!(mode(&d.join("history.json")), 0o600);
        }
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn image_files_go_with_their_entries() {
        let d = dir("image");
        let mut h = History::open(&d, 1).unwrap();
        assert!(h.add_image(b"not a png", "PC").is_err());
        h.add_image(&png(640), "PC").unwrap();
        let first = h.image(&h.entries()[0].id);
        assert_eq!(
            h.entries()[0].content,
            Content::Image {
                width: 640,
                height: 7
            }
        );
        assert!(first.exists());
        h.add_image(&png(641), "PC").unwrap();
        assert!(!first.exists());
        assert_eq!(h.entries().len(), 1);
        fs::remove_dir_all(d).unwrap();
    }

    fn received(h: &mut History, text: &str, copied: u64) {
        h.receive(text.as_bytes(), false, "Mac".into(), copied)
            .unwrap();
    }

    #[test]
    fn nothing_from_before_clearing_returns() {
        let d = dir("cleared");
        let mut h = History::open(&d, 9).unwrap();
        h.add_text("pinned", "PC").unwrap();
        let id = h.entries()[0].id.clone();
        h.set_pinned(&id, true).unwrap();
        h.add_image(&png(640), "PC").unwrap();
        h.add_text("secret", "PC").unwrap();
        let before = h.entries()[0].copied;
        let stray = h.image("left-by-a-crash");
        fs::write(&stray, b"picture").unwrap();
        h.clear(&[]).unwrap();
        assert_eq!(texts(&h), ["pinned"]);
        assert!(!stray.exists());
        assert!(
            fs::read_dir(&d).unwrap().all(|f| f
                .unwrap()
                .path()
                .extension()
                .is_none_or(|e| e != "png"))
        );

        // The other computer still had it, or had copied it while apart.
        let mut h = History::open(&d, 9).unwrap();
        received(&mut h, "secret", before);
        assert_eq!(texts(&h), ["pinned"]);
        h.add_text("later", "PC").unwrap();
        let later = h.entries()[0].copied;
        received(&mut h, "from the Mac", later + 1);
        assert_eq!(texts(&h), ["from the Mac", "later", "pinned"]);
        assert!(h.links.is_empty());
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn each_linked_computer_has_its_own_progress() {
        let d = dir("links");
        let ids = |names: &[&str]| names.iter().map(|n| n.to_string()).collect::<Vec<_>>();
        let mut h = History::open(&d, 9).unwrap();
        h.add_text("old", "PC").unwrap();
        // As versions that knew one computer left it.
        write(&d.join("synced"), b"77").unwrap();
        write(&d.join("cleared"), b"{\"time\":5,\"owed\":5}").unwrap();
        let mut h = History::open(&d, 9).unwrap();
        h.set_links(&ids(&["ubuntu"])).unwrap();
        assert_eq!((h.synced("ubuntu"), h.owed("ubuntu")), (77, Some(5)));
        h.settle("ubuntu", 5).unwrap();

        h.set_links(&ids(&["windows", "ubuntu"])).unwrap();
        assert_eq!((h.synced("windows"), h.owed("windows")), (0, None));
        h.set_synced("windows", 99).unwrap();
        assert_eq!(h.synced("ubuntu"), 77);

        // The one that is off forgets when it is back, even after a restart.
        h.clear(&ids(&["windows", "ubuntu"])).unwrap();
        let time = h.owed("windows").unwrap();
        h.settle("windows", time).unwrap();
        let mut h = History::open(&d, 9).unwrap();
        assert_eq!((h.owed("windows"), h.owed("ubuntu")), (None, Some(time)));
        assert_eq!((h.synced("windows"), h.synced("ubuntu")), (99, 77));

        h.set_links(&ids(&["windows"])).unwrap();
        assert_eq!(h.owed("ubuntu"), None);
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn a_clock_that_was_ahead_does_not_block_copies_for_long() {
        let d = dir("ahead");
        let mut h = History::open(&d, 9).unwrap();
        let hour = 3_600_000;
        let now = now().unwrap();
        h.clear_until(now + hour).unwrap();
        received(&mut h, "first", now);
        // Copied before, on a computer whose clock was ahead as well.
        for minutes in [1, 30, 60] {
            received(&mut h, "secret", now + minutes * 60_000);
        }
        assert!(texts(&h).is_empty());
        let later = || {
            std::thread::sleep(std::time::Duration::from_millis(5));
            super::now().unwrap()
        };
        received(&mut h, "kept", later());
        h.add_text("own", "PC").unwrap();
        assert!(h.entries()[0].copied < now + hour);
        assert_eq!(texts(&h), ["own", "kept"]);
        // It holds after a restart and for the next clearing.
        let mut h = History::open(&d, 9).unwrap();
        let before = later();
        later();
        h.clear(&[]).unwrap();
        received(&mut h, "secret", before);
        received(&mut h, "secret", now + hour);
        received(&mut h, "new", later());
        assert_eq!(texts(&h), ["new"]);
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn only_a_new_login_clears() {
        let login = |boot: &str, session: Option<&str>| Login {
            boot: boot.into(),
            session: session.map(Into::into),
        };
        let d = dir("login");
        // What each start of HubClip finds and leaves.
        let start = |login: &Login, wanted| {
            let mut h = History::open(&d, 9).unwrap();
            let cleared = h.logged_in(login, wanted).unwrap();
            assert_eq!(h.entries().is_empty(), cleared);
            h.add_text("copied", "PC").unwrap();
            cleared
        };
        History::open(&d, 9)
            .unwrap()
            .add_text("from 0.3.2", "PC")
            .unwrap();
        // The update that brings this, and later ones, are no login.
        assert!(!start(&login("a", None), true));
        assert!(!start(&login("a", Some("1")), true));
        assert!(!start(&login("a", Some("1")), true));
        assert!(!start(&login("a", None), true));
        // Logged out and in, then restarted.
        assert!(start(&login("a", Some("2")), true));
        assert!(start(&login("b", Some("2")), true));
        assert!(!start(&login("b", Some("2")), true));
        // Switched off, and on again later in the same login.
        assert!(!start(&login("c", Some("1")), false));
        assert!(!start(&login("c", Some("1")), true));
        assert!(start(&login("d", None), true));
        fs::remove_dir_all(d).unwrap();
    }
}
