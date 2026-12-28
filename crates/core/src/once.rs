//! Only one HubClip watches the hub and the clipboard on a computer.
//!
//! The claim is a lock on a file, which the system gives back when the program
//! ends in any way. So a crash or an update never leaves one behind.
use crate::config;
use anyhow::{Context, Result};
use std::fs::{File, TryLockError};
use std::path::Path;
use std::sync::Mutex;

static CLAIM: Mutex<Option<File>> = Mutex::new(None);

/// Claims this computer until the program ends. False if another copy has it.
pub fn claim() -> Result<bool> {
    let mut claim = CLAIM.lock().unwrap();
    if claim.is_none() {
        let dir = config::dir()?;
        config::private_dir(&dir)?;
        *claim = lock(&dir.join("running.lock"))?;
    }
    Ok(claim.is_some())
}

fn lock(path: &Path) -> Result<Option<File>> {
    // Never deleted: two copies could then each lock a file of their own.
    let file = File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(path)
        .with_context(|| format!("opening {}", path.display()))?;
    match file.try_lock() {
        Ok(()) => Ok(Some(file)),
        Err(TryLockError::WouldBlock) => Ok(None),
        Err(TryLockError::Error(e)) => {
            Err(e).with_context(|| format!("locking {}", path.display()))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_second_claim_waits_for_the_first_to_end() {
        let path = std::env::temp_dir().join(format!("hubclip-once-{}", std::process::id()));
        let first = lock(&path).unwrap();
        assert!(first.is_some());
        assert!(lock(&path).unwrap().is_none());
        drop(first);
        assert!(lock(&path).unwrap().is_some());
        std::fs::remove_file(&path).unwrap();
    }
}
