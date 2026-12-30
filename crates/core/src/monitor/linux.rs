//! Find external monitors in sysfs and open their DDC/CI connections.

use super::{Ddc, Identity, i2c::Connection, system::Error};
use anyhow::{Context, Result};
use i2c::{Address, ReadWrite};
use std::ffi::OsStr;
use std::path::Path;
use std::{fs, io};

pub const DRM_DIR: &str = "/sys/class/drm";
pub const DEVICE_DIR: &str = "/dev";
const EDID_BLOCK: usize = 128;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Bus {
    Known(u32),
    Findable(Vec<u32>),
    None,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListedMonitor {
    pub identity: Identity,
    pub connector: String,
    pub bus: Bus,
    edid: [u8; EDID_BLOCK],
}

pub(super) fn list() -> Result<Vec<ListedMonitor>> {
    list_monitors(Path::new(DRM_DIR))
}

pub(super) fn open(monitor: &ListedMonitor) -> Result<impl Ddc + use<>> {
    open_monitor(monitor, Path::new(DEVICE_DIR))
}

/// List connected external monitors in connector name order.
pub fn list_monitors(drm: &Path) -> Result<Vec<ListedMonitor>> {
    let entries = fs::read_dir(drm).context("could not list DRM connectors")?;
    let mut monitors: Vec<_> = entries.flatten().filter_map(read_connector).collect();
    monitors.sort_unstable_by(|a, b| a.connector.cmp(&b.connector));
    Ok(monitors)
}

fn read_connector(entry: fs::DirEntry) -> Option<ListedMonitor> {
    let connector = entry.file_name().into_string().ok()?;
    let (card, port) = connector.strip_prefix("card")?.split_once('-')?;
    let (kind, number) = port.rsplit_once('-')?;
    if card.parse::<u32>().is_err()
        || number.parse::<u32>().is_err()
        || kind.is_empty()
        || matches!(kind, "eDP" | "LVDS" | "DSI")
        || !entry.file_type().ok()?.is_symlink()
    {
        return None;
    }

    let path = entry.path();
    if fs::read_to_string(path.join("status")).ok()?.trim() != "connected" {
        return None;
    }
    let bytes = fs::read(path.join("edid")).ok()?;
    let identity = Identity::from_edid(&bytes).ok()?;
    let edid = *bytes.first_chunk()?;
    let bus = connector_bus(&path);
    Some(ListedMonitor {
        identity,
        connector,
        bus,
        edid,
    })
}

fn bus_number(name: &OsStr) -> Option<u32> {
    let number = name.to_str()?.strip_prefix("i2c-")?;
    if number.bytes().all(|byte| byte.is_ascii_digit()) {
        number.parse().ok()
    } else {
        None
    }
}

fn entries(path: &Path) -> impl Iterator<Item = fs::DirEntry> + use<> {
    fs::read_dir(path).into_iter().flatten().flatten()
}

fn connector_bus(path: &Path) -> Bus {
    let direct = entries(path).filter(|entry| entry.path().is_dir());
    let aux = entries(path)
        .filter(|entry| {
            entry
                .file_name()
                .to_string_lossy()
                .starts_with("drm_dp_aux")
        })
        .flat_map(|entry| entries(&entry.path()))
        .filter(|entry| entry.path().is_dir());
    let mut buses = direct
        .chain(aux)
        .filter_map(|entry| bus_number(&entry.file_name()));
    // DisplayPort's own bus can differ from the ddc link.
    let (first, second) = (buses.next(), buses.next());
    if let (Some(bus), None) = (first, second) {
        return Bus::Known(bus);
    }

    match fs::read_link(path.join("ddc")) {
        Ok(target) => target
            .file_name()
            .and_then(bus_number)
            .map_or(Bus::None, Bus::Known),
        Err(error) if first.is_none() && error.kind() == io::ErrorKind::NotFound => {
            card_buses(path)
        }
        Err(_) => Bus::None,
    }
}

fn card_buses(connector: &Path) -> Bus {
    // The connector links to the card, which links to the PCI display device.
    let pci = connector.join("device/device");
    if !fs::read_to_string(pci.join("class")).is_ok_and(|class| class.starts_with("0x03")) {
        return Bus::None;
    }
    let mut buses: Vec<_> = entries(&pci)
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
        .filter_map(|entry| bus_number(&entry.file_name()))
        .collect();
    if buses.is_empty() {
        return Bus::None;
    }
    buses.sort_unstable();
    buses.dedup();
    Bus::Findable(buses)
}

/// Open the listed bus, reading candidate EDIDs only when the bus is findable.
pub fn open_monitor(monitor: &ListedMonitor, devices: &Path) -> Result<impl Ddc + use<>> {
    open_with(monitor, |bus| {
        let path = devices.join(format!("i2c-{bus}"));
        Ok(ddc_i2c::from_i2c_device(&path)?.into_inner())
    })
}

fn open_with<I: Address<Error = io::Error> + ReadWrite>(
    monitor: &ListedMonitor,
    mut open: impl FnMut(u32) -> io::Result<I>,
) -> Result<Connection<I>> {
    let bus = match &monitor.bus {
        Bus::Known(bus) => *bus,
        Bus::Findable(buses) => find_bus(buses, &monitor.edid, &mut open)?,
        Bus::None => return Err(Error::NoBus.into()),
    };
    // Open a fresh handle so DDC starts without the EDID slave address.
    Ok(Connection::new(open(bus).map_err(open_error)?))
}

fn find_bus<I: Address<Error = io::Error> + ReadWrite>(
    candidates: &[u32],
    edid: &[u8; EDID_BLOCK],
    mut open: impl FnMut(u32) -> io::Result<I>,
) -> Result<u32, Error> {
    let mut found = None;
    let mut ambiguous = false;
    let mut refused = false;
    for &bus in candidates {
        match open(bus).and_then(|device| EdidReader(device).read()) {
            Ok(reply) if &reply == edid => ambiguous |= found.replace(bus).is_some(),
            Err(error) if error.kind() == io::ErrorKind::PermissionDenied => refused = true,
            _ => {}
        }
    }
    if ambiguous {
        return Err(Error::AmbiguousBus);
    }
    found.ok_or(if refused {
        Error::NoPermission
    } else {
        Error::NoBus
    })
}

struct EdidReader<I>(I);

impl<I: Address<Error = io::Error> + ReadWrite> EdidReader<I> {
    fn read(&mut self) -> io::Result<[u8; EDID_BLOCK]> {
        let mut block = [0; EDID_BLOCK];
        self.0.set_slave_address(0x50, false)?;
        self.0.i2c_write(&[0])?;
        if self.0.i2c_read(&mut block)? != block.len() {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "short EDID reply",
            ));
        }
        Ok(block)
    }
}

fn open_error(error: io::Error) -> anyhow::Error {
    let kind = error.kind();
    let error = anyhow::Error::new(error);
    match kind {
        io::ErrorKind::PermissionDenied => error.context(Error::NoPermission),
        io::ErrorKind::NotFound => error.context(Error::NoBus),
        _ => error.context("could not open the monitor's I2C bus"),
    }
}

#[cfg(test)]
#[path = "linux_tests.rs"]
mod tests;
