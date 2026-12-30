//! Discover active Windows monitors and open their DXVA2 connections.

use super::windows_paths::{Path, Target, choose_path, name, one_physical_monitor, unique_gdi};
use super::{Ddc, INPUT, Identity, MAX_CAPABILITIES, system::Error};
use anyhow::{Context, Result, ensure};
use std::io;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Devices::Display::*;
use windows_sys::Win32::Foundation::{
    ERROR_INSUFFICIENT_BUFFER, ERROR_SUCCESS, HANDLE, INVALID_HANDLE_VALUE, LPARAM, RECT,
};
use windows_sys::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO, MONITORINFOEXW,
};

mod edid;

#[derive(Clone, Debug)]
pub struct ListedMonitor {
    pub identity: Identity,
    pub connector: String,
    gdi: String,
    device: Vec<u16>,
}

pub(super) fn list() -> Result<Vec<ListedMonitor>> {
    Ok(paths()?
        .into_iter()
        .filter_map(|Path { gdi, target }| {
            let target = target?;
            let identity = target.identity(|device| edid::read(device).ok())?;
            let port = gdi.strip_prefix(r"\\.\").unwrap_or(&gdi);
            Some(ListedMonitor {
                identity,
                connector: format!("{port} ({})", u64::from(target.connector) + 1),
                gdi,
                device: target.device,
            })
        })
        .collect())
}

pub(super) fn open(monitor: &ListedMonitor) -> Result<impl Ddc + use<>> {
    choose_path(&paths()?, &monitor.gdi, &monitor.device)?;
    let gdi = gdi_monitors()?;
    let handle = unique_gdi(
        &monitor.gdi,
        gdi.iter().map(|(name, handle)| (name.as_str(), *handle)),
    )?;
    one_physical_monitor(physical_count(handle)?)?;

    let mut physical = PHYSICAL_MONITOR::default();
    // SAFETY: The count was one and the output buffer holds one full entry.
    let ok = unsafe { GetPhysicalMonitorsFromHMONITOR(handle, 1, &mut physical) };
    let connection = Connection(physical.hPhysicalMonitor);
    if ok == 0 {
        return Err(io::Error::last_os_error()).context("could not open the physical monitor");
    }
    ensure!(
        connection.valid(),
        "Windows returned an invalid physical monitor handle"
    );

    // Recheck the binding after opening in case the display layout changed.
    one_physical_monitor(physical_count(handle)?)?;
    choose_path(&paths()?, &monitor.gdi, &monitor.device)?;
    if Identity::from_edid(&edid::read(&monitor.device)?)? != monitor.identity {
        return Err(Error::Missing.into());
    }
    Ok(connection)
}

fn paths() -> Result<Vec<Path>> {
    active_paths()?
        .iter()
        .map(|path| {
            let source = path.sourceInfo;
            let mut source_name = DISPLAYCONFIG_SOURCE_DEVICE_NAME {
                header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
                    r#type: DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME,
                    size: size_of::<DISPLAYCONFIG_SOURCE_DEVICE_NAME>() as u32,
                    adapterId: source.adapterId,
                    id: source.id,
                },
                ..Default::default()
            };
            // SAFETY: The header starts a writable packet of the declared type and size.
            let status = unsafe { DisplayConfigGetDeviceInfo((&raw mut source_name).cast()) };
            status_result(status as u32).context("could not find the display's GDI name")?;
            let gdi = name(&source_name.viewGdiDeviceName)
                .context("Windows returned an invalid GDI name")?;
            Ok(Path {
                gdi,
                target: target(path),
            })
        })
        .collect()
}

fn target(path: &DISPLAYCONFIG_PATH_INFO) -> Option<Target> {
    let target = path.targetInfo;
    let mut target_name = DISPLAYCONFIG_TARGET_DEVICE_NAME {
        header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
            r#type: DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME,
            size: size_of::<DISPLAYCONFIG_TARGET_DEVICE_NAME>() as u32,
            adapterId: target.adapterId,
            id: target.id,
        },
        ..Default::default()
    };
    // SAFETY: The header starts a writable packet of the declared type and size.
    let status = unsafe { DisplayConfigGetDeviceInfo((&raw mut target_name).cast()) };
    (status == 0).then_some(())?;
    Target::external(
        target_name.outputTechnology,
        &target_name.monitorDevicePath,
        target_name.connectorInstance,
    )
}

fn active_paths() -> Result<Vec<DISPLAYCONFIG_PATH_INFO>> {
    for _ in 0..4 {
        let (mut paths, mut modes) = (0, 0);
        // SAFETY: Both counts are writable.
        let status =
            unsafe { GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut paths, &mut modes) };
        status_result(status).context("could not size the active display list")?;
        let mut path_buffer = vec![DISPLAYCONFIG_PATH_INFO::default(); paths as usize];
        let mut mode_buffer = vec![DISPLAYCONFIG_MODE_INFO::default(); modes as usize];
        // SAFETY: The arrays hold the stated counts. Active paths require a null topology pointer.
        let status = unsafe {
            QueryDisplayConfig(
                QDC_ONLY_ACTIVE_PATHS,
                &mut paths,
                path_buffer.as_mut_ptr(),
                &mut modes,
                mode_buffer.as_mut_ptr(),
                null_mut(),
            )
        };
        // A hotplug between the calls can add paths or modes.
        if status == ERROR_INSUFFICIENT_BUFFER {
            continue;
        }
        status_result(status).context("could not list active display paths")?;
        path_buffer.truncate(paths as usize);
        return Ok(path_buffer);
    }
    anyhow::bail!("the display layout kept changing while listing monitors")
}

fn gdi_monitors() -> Result<Vec<(String, HMONITOR)>> {
    let mut monitors: Result<Vec<(String, HMONITOR)>> = Ok(Vec::new());
    // SAFETY: Enumeration calls back synchronously on this thread, so monitors stays live.
    let ok = unsafe {
        EnumDisplayMonitors(
            null_mut(),
            null(),
            Some(collect_monitor),
            (&raw mut monitors) as LPARAM,
        )
    };
    let monitors = monitors?;
    if ok == 0 {
        return Err(io::Error::last_os_error()).context("could not enumerate GDI monitors");
    }
    Ok(monitors)
}

unsafe extern "system" fn collect_monitor(
    handle: HMONITOR,
    _: HDC,
    _: *mut RECT,
    data: LPARAM,
) -> i32 {
    // SAFETY: gdi_monitors passes a live, exclusive pointer to this result.
    let monitors = unsafe { &mut *(data as *mut Result<Vec<(String, HMONITOR)>>) };
    let mut info = MONITORINFOEXW {
        monitorInfo: MONITORINFO {
            cbSize: size_of::<MONITORINFOEXW>() as u32,
            ..Default::default()
        },
        ..Default::default()
    };
    // SAFETY: The base pointer starts a writable MONITORINFOEXW with its size set.
    let ok = unsafe { GetMonitorInfoW(handle, (&raw mut info).cast::<MONITORINFO>()) };
    if ok == 0 {
        *monitors = Err(io::Error::last_os_error()).context("could not read a GDI monitor");
        return 0;
    }
    let Some(name) = name(&info.szDevice) else {
        *monitors = Err(anyhow::anyhow!(
            "Windows returned an invalid GDI monitor name"
        ));
        return 0;
    };
    if let Ok(monitors) = monitors {
        monitors.push((name, handle));
    }
    1
}

fn physical_count(handle: HMONITOR) -> Result<u32> {
    let mut count = 0;
    // SAFETY: The handle came from GDI and the count is writable.
    if unsafe { GetNumberOfPhysicalMonitorsFromHMONITOR(handle, &mut count) } == 0 {
        return Err(io::Error::last_os_error()).context("could not count the physical monitors");
    }
    Ok(count)
}

fn status_result(status: u32) -> io::Result<()> {
    if status == ERROR_SUCCESS {
        Ok(())
    } else {
        Err(io::Error::from_raw_os_error(status as i32))
    }
}

struct Connection(HANDLE);

impl Connection {
    fn valid(&self) -> bool {
        !self.0.is_null() && self.0 != INVALID_HANDLE_VALUE
    }
}

impl Drop for Connection {
    fn drop(&mut self) {
        if self.valid() {
            // SAFETY: DXVA2 owns the allocation and gave us this handle to destroy.
            unsafe { DestroyPhysicalMonitor(self.0) };
        }
    }
}

impl Ddc for Connection {
    fn read_input(&mut self) -> Result<u16> {
        let mut value = 0;
        // SAFETY: The connection owns a live handle and value is writable.
        let ok = unsafe {
            GetVCPFeatureAndVCPFeatureReply(self.0, INPUT, null_mut(), &mut value, null_mut())
        };
        if ok == 0 {
            return Err(io::Error::last_os_error()).context(Error::NoAnswer);
        }
        Ok(value as u16)
    }

    fn write_input(&mut self, input: u8) -> Result<()> {
        // SAFETY: The connection owns a live handle and only sets input select.
        if unsafe { SetVCPFeature(self.0, INPUT, u32::from(input)) } == 0 {
            return Err(io::Error::last_os_error()).context(Error::NoAnswer);
        }
        Ok(())
    }

    fn capabilities(&mut self) -> Result<Vec<u8>> {
        let mut length = 0;
        // SAFETY: The connection owns a live handle and length is writable.
        if unsafe { GetCapabilitiesStringLength(self.0, &mut length) } == 0 {
            return Err(io::Error::last_os_error()).context(Error::NoAnswer);
        }
        ensure!(
            (1..=MAX_CAPABILITIES as u32).contains(&length),
            "invalid monitor capabilities length"
        );
        // DXVA2 includes the terminating null in the length.
        let mut bytes = vec![0; length as usize];
        // SAFETY: The buffer holds the stated number of bytes.
        let ok =
            unsafe { CapabilitiesRequestAndCapabilitiesReply(self.0, bytes.as_mut_ptr(), length) };
        if ok == 0 {
            return Err(io::Error::last_os_error()).context(Error::NoAnswer);
        }
        let end = bytes
            .iter()
            .position(|&byte| byte == 0)
            .context("monitor capabilities have no terminator")?;
        bytes.truncate(end);
        Ok(bytes)
    }
}
