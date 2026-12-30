//! Read the EDID of a display path from its read-only SetupAPI registry key.

use super::status_result;
use anyhow::{Context, Result};
use std::io;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Devices::DeviceAndDriverInstallation::{
    DICS_FLAG_GLOBAL, DIREG_DEV, HDEVINFO, SP_DEVICE_INTERFACE_DATA, SP_DEVINFO_DATA,
    SetupDiCreateDeviceInfoList, SetupDiDestroyDeviceInfoList, SetupDiGetDeviceInterfaceDetailW,
    SetupDiOpenDevRegKey, SetupDiOpenDeviceInterfaceW,
};
use windows_sys::Win32::Foundation::{ERROR_INSUFFICIENT_BUFFER, INVALID_HANDLE_VALUE};
use windows_sys::Win32::System::Registry::{
    HKEY, KEY_QUERY_VALUE, RRF_RT_REG_BINARY, RegCloseKey, RegGetValueW,
};

struct Devices(HDEVINFO);

impl Drop for Devices {
    fn drop(&mut self) {
        // SAFETY: SetupAPI gave this list to the caller to destroy.
        unsafe { SetupDiDestroyDeviceInfoList(self.0) };
    }
}

struct Key(HKEY);

impl Drop for Key {
    fn drop(&mut self) {
        // SAFETY: SetupDiOpenDevRegKey gives the caller a key to close.
        unsafe { RegCloseKey(self.0) };
    }
}

pub(super) fn read(path: &[u16]) -> Result<Vec<u8>> {
    anyhow::ensure!(
        path.last() == Some(&0),
        "display device path is not terminated"
    );
    // SAFETY: Null class and parent create an empty device information list.
    let handle = unsafe { SetupDiCreateDeviceInfoList(null(), null_mut()) };
    if handle == INVALID_HANDLE_VALUE as HDEVINFO {
        return Err(io::Error::last_os_error()).context("could not create the display device list");
    }
    let devices = Devices(handle);
    let mut interface = SP_DEVICE_INTERFACE_DATA {
        cbSize: size_of::<SP_DEVICE_INTERFACE_DATA>() as u32,
        ..Default::default()
    };
    // SAFETY: The path is null-terminated and the output structure has its size set.
    if unsafe { SetupDiOpenDeviceInterfaceW(devices.0, path.as_ptr(), 0, &mut interface) } == 0 {
        return Err(io::Error::last_os_error()).context("could not open the display device path");
    }

    let mut device = SP_DEVINFO_DATA {
        cbSize: size_of::<SP_DEVINFO_DATA>() as u32,
        ..Default::default()
    };
    let mut required = 0;
    // SetupAPI fills DeviceInfoData even when a null detail buffer gives INSUFFICIENT_BUFFER.
    // SAFETY: The interface belongs to this list and the output structure has its size set.
    let ok = unsafe {
        SetupDiGetDeviceInterfaceDetailW(
            devices.0,
            &interface,
            null_mut(),
            0,
            &mut required,
            &mut device,
        )
    };
    if ok == 0 {
        let error = io::Error::last_os_error();
        if error.raw_os_error() != Some(ERROR_INSUFFICIENT_BUFFER as i32) {
            return Err(error).context("could not find the display device for the path");
        }
    }
    // SAFETY: The device belongs to this list; the key is opened with query access only.
    let handle = unsafe {
        SetupDiOpenDevRegKey(
            devices.0,
            &device,
            DICS_FLAG_GLOBAL,
            0,
            DIREG_DEV,
            KEY_QUERY_VALUE,
        )
    };
    if handle == INVALID_HANDLE_VALUE {
        return Err(io::Error::last_os_error()).context("could not open the display's EDID key");
    }
    let key = Key(handle);

    // The base block has a one-byte extension count, so one read can hold every block.
    let mut bytes = vec![0; 128 * 256];
    let mut length = bytes.len() as u32;
    const EDID: [u16; 5] = [b'E' as u16, b'D' as u16, b'I' as u16, b'D' as u16, 0];
    // SAFETY: The value name is terminated and the byte buffer holds the stated length.
    let status = unsafe {
        RegGetValueW(
            key.0,
            null(),
            EDID.as_ptr(),
            RRF_RT_REG_BINARY,
            null_mut(),
            bytes.as_mut_ptr().cast(),
            &mut length,
        )
    };
    status_result(status).context("could not read the display's EDID")?;
    bytes.truncate(length as usize);
    Ok(bytes)
}
