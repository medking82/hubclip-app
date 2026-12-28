//! What was copied, newest first. Kept on disk, readable only by this user.
//!
//! Each platform watches its own clipboard and adds what it finds here. It must
//! not add anything a password manager marks as private.
use crate::config::{private_dir, write_private as write};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

const MAX_TEXT: usize = 1 << 20;
pub const MAX_IMAGE: usize = 64 << 20;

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

pub struct History {
    dir: PathBuf,
    /// The other computer has everything copied here up to this time.
    synced: u64,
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
        let synced = fs::read_to_string(dir.join("synced"))
            .ok()
            .and_then(|t| t.trim().parse().ok());
        let mut history = History {
            dir: dir.into(),
            synced: synced.unwrap_or(0),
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
        let copied = self.entries.first().map_or(now, |e| now.max(e.copied + 1));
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

    pub fn synced(&self) -> u64 {
        self.synced
    }

    pub fn set_synced(&mut self, time: u64) -> Result<()> {
        self.synced = self.synced.max(time);
        write(&self.dir.join("synced"), self.synced.to_string().as_bytes())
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

    /// Forgets everything that is not pinned.
    pub fn clear(&mut self) -> Result<()> {
        self.retain(|e| e.pinned)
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
        h.clear().unwrap();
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
}
