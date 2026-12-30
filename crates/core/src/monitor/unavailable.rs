//! Placeholder for systems without a monitor backend yet.

use super::{Ddc, Error, Identity};
use anyhow::Result;

#[non_exhaustive]
pub struct ListedMonitor {
    pub identity: Identity,
    pub connector: String,
}

pub(super) fn list() -> Result<Vec<ListedMonitor>> {
    Ok(Vec::new())
}

pub(super) fn open(_: &ListedMonitor) -> Result<impl Ddc + use<>> {
    Err::<Unavailable, _>(Error::NoBus.into())
}

enum Unavailable {}

impl Ddc for Unavailable {
    fn read_input(&mut self) -> Result<u16> {
        match *self {}
    }

    fn write_input(&mut self, _: u8) -> Result<()> {
        match *self {}
    }

    fn capabilities(&mut self) -> Result<Vec<u8>> {
        match *self {}
    }
}
