//! Detects an external save without opening either settings file.
use std::fs::{self, Metadata};
use std::io::ErrorKind;
use std::path::Path;
use std::time::SystemTime;

#[derive(PartialEq)]
pub(crate) enum Stamp {
    File(FileStamp, Option<Result<FileStamp, ErrorKind>>),
    Unavailable(ErrorKind),
}

impl Stamp {
    pub(crate) fn at(path: &Path) -> Self {
        match fs::symlink_metadata(path) {
            Ok(entry) => {
                let target = entry.is_symlink().then(|| {
                    fs::metadata(path)
                        .map(|metadata| FileStamp::of(&metadata))
                        .map_err(|error| error.kind())
                });
                Self::File(FileStamp::of(&entry), target)
            }
            Err(error) => Self::Unavailable(error.kind()),
        }
    }
}

#[derive(PartialEq)]
pub(crate) struct FileStamp {
    len: u64,
    modified: Option<SystemTime>,
    #[cfg(unix)]
    identity: (u64, u64),
    #[cfg(unix)]
    changed: (i64, i64),
    #[cfg(windows)]
    created: Option<SystemTime>,
}

impl FileStamp {
    fn of(metadata: &Metadata) -> Self {
        #[cfg(unix)]
        use std::os::unix::fs::MetadataExt;
        Self {
            len: metadata.len(),
            modified: metadata.modified().ok(),
            // A replacement can have the same length and modification time.
            #[cfg(unix)]
            identity: (metadata.dev(), metadata.ino()),
            // An in-place editor can preserve the modification time.
            #[cfg(unix)]
            changed: (metadata.ctime(), metadata.ctime_nsec()),
            #[cfg(windows)]
            created: metadata.created().ok(),
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::fs::{File, FileTimes};
    use std::os::unix::fs::symlink;

    #[test]
    fn a_link_picks_up_a_replaced_target_with_the_same_size_and_mtime() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("actual-config");
        let link = dir.path().join("config.toml");
        let replacement = dir.path().join("replacement");
        let mtime = SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1000);
        for (path, value) in [(&target, b"A"), (&replacement, b"B")] {
            fs::write(path, value).unwrap();
            File::open(path)
                .unwrap()
                .set_times(FileTimes::new().set_modified(mtime))
                .unwrap();
        }
        symlink(&target, &link).unwrap();
        let before = Stamp::at(&link);
        assert!(before == Stamp::at(&link));

        fs::rename(replacement, target).unwrap();
        assert!(before != Stamp::at(&link));
    }
}
