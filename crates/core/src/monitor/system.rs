//! The system monitor list and its DDC connections.

use super::{Ddc, Found, Identity, find_identity};
use anyhow::Result;
use std::fmt;

#[cfg(target_os = "linux")]
use super::linux as backend;
#[cfg(target_os = "macos")]
use super::macos as backend;
#[cfg(target_os = "windows")]
use super::windows as backend;
#[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
#[path = "unavailable.rs"]
mod backend;

pub use backend::ListedMonitor;

pub(crate) const SUPPORTED: bool = cfg!(any(
    target_os = "linux",
    target_os = "windows",
    all(target_os = "macos", target_arch = "aarch64")
));

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    NoPermission,
    NoBus,
    AmbiguousBus,
    NoAnswer,
    Missing,
    Ambiguous,
    AmbiguousPath,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::NoPermission => "permission denied opening the monitor's I2C bus",
            Self::NoBus => "the monitor's I2C bus is unavailable",
            Self::AmbiguousBus => "more than one I2C bus has the monitor's EDID",
            Self::NoAnswer => "the monitor did not give a valid DDC/CI reply",
            Self::Missing => "the monitor was not found",
            Self::Ambiguous => "more than one monitor has this identity",
            Self::AmbiguousPath => "the display path does not identify one physical monitor",
        })
    }
}

impl std::error::Error for Error {}

/// List the external monitors with a readable identity and their port names.
pub fn list() -> Result<Vec<ListedMonitor>> {
    backend::list()
}

/// Open a connection to a monitor from the list.
pub fn open(monitor: &ListedMonitor) -> Result<impl Ddc + use<>> {
    backend::open(monitor)
}

pub(crate) fn select<'a>(
    listed: &'a [ListedMonitor],
    id: &Identity,
) -> Result<&'a ListedMonitor, Error> {
    match find_identity(id, listed.iter().map(|monitor| &monitor.identity)) {
        Found::One(index) => Ok(&listed[index]),
        Found::Missing => Err(Error::Missing),
        Found::Ambiguous => Err(Error::Ambiguous),
    }
}

pub(crate) fn open_for_setup(id: &Identity, connector: &str) -> Result<impl Ddc + use<>> {
    let listed = list()?;
    let monitor = select(&listed, id)?;
    #[cfg(target_os = "linux")]
    if matches!(&monitor.bus, backend::Bus::Known(_)
        if listed.iter().any(|other| other.connector != monitor.connector && other.bus == monitor.bus))
    {
        return Err(Error::Ambiguous.into());
    }
    if monitor.connector != connector {
        return Err(Error::Missing.into());
    }
    let connection = open(monitor);
    #[cfg(target_os = "linux")]
    let connection = connection.map_err(|error| {
        // The permission step also loads the missing module.
        if error.downcast_ref::<Error>() == Some(&Error::NoBus)
            && monitor.bus != backend::Bus::None
            && !std::path::Path::new("/sys/class/i2c-dev").exists()
        {
            return error.context(Error::NoPermission);
        }
        error
    });
    connection
}
