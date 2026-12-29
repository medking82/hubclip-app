//! Finds the hub among Windows' USB devices as early as Windows knows of them.
//!
//! The USB library lists a device once its driver runs. For the device that the
//! hub leaves behind that is seconds later than Windows has found it. Nothing
//! here opens a device or sends it anything.
#[cfg(windows)]
pub(crate) use system::{Watch, present};

/// Vendor, product and version.
#[cfg(windows)]
pub(crate) type Device = (u16, u16, u16);

/// A USB device as Windows names it, such as `USB\VID_05E3&PID_0610\5&2C&0&4`.
/// Its functions, which have an `MI_` part, are not devices of their own.
fn ids(instance: &str) -> Option<(u16, u16)> {
    let mut parts = instance.split('\\');
    if !parts.next()?.eq_ignore_ascii_case("USB") {
        return None;
    }
    let mut parts = parts.next()?.split('&');
    let id = |part: Option<&str>, name: &str| {
        let part = part?;
        let start = part.get(..4)?;
        start.eq_ignore_ascii_case(name).then_some(())?;
        u16::from_str_radix(part.get(4..)?, 16).ok()
    };
    let found = (id(parts.next(), "VID_")?, id(parts.next(), "PID_")?);
    parts.next().is_none().then_some(found)
}

/// The version in a hardware ID, such as `USB\VID_05E3&PID_0610&REV_6604`.
fn version(hardware: &str) -> Option<u16> {
    let part = hardware.split('&').find_map(|part| {
        let start = part.get(..4)?;
        start.eq_ignore_ascii_case("REV_").then(|| &part[4..])
    });
    u16::from_str_radix(part?, 16).ok()
}

/// A device counts from the moment Windows finds it until its driver ends.
/// Windows can keep the name of one that has gone while programs hold on to
/// it, but takes away its driver's interface at once.
#[derive(Default)]
struct Started(Vec<String>);

impl Started {
    /// `found` has each device that is listed and whether its driver runs.
    /// Returns for each whether it is there.
    fn there(&mut self, found: &[(String, bool)]) -> Vec<bool> {
        self.0
            .retain(|name| found.iter().any(|(listed, _)| listed == name));
        found
            .iter()
            .map(|(name, runs)| {
                let ran = self.0.contains(name);
                if *runs && !ran {
                    self.0.push(name.clone());
                }
                *runs || !ran
            })
            .collect()
    }
}

#[cfg(windows)]
mod system {
    use super::{Device, Started, ids, version};
    use anyhow::{Result, ensure};
    use std::ffi::c_void;
    use std::ptr::null_mut;
    use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
    use std::thread::{self, Thread};
    use windows_sys::Win32::Devices::DeviceAndDriverInstallation::*;
    use windows_sys::Win32::Devices::Properties::{
        DEVPKEY_Device_HardwareIds, DEVPROP_TYPE_STRING_LIST,
    };
    use windows_sys::Win32::Devices::Usb::{
        GUID_DEVINTERFACE_USB_DEVICE, GUID_DEVINTERFACE_USB_HUB,
    };

    struct News {
        changed: AtomicBool,
        thread: Thread,
    }

    /// Wakes the thread that made it whenever a USB device comes or goes.
    /// Unlike the USB library's watch this includes hubs and devices whose
    /// driver does not run yet.
    pub(crate) struct Watch {
        news: *mut News,
        registration: HCMNOTIFICATION,
        started: Started,
    }

    impl Watch {
        pub(crate) fn new() -> Result<Self> {
            let news = Box::into_raw(Box::new(News {
                changed: AtomicBool::new(false),
                thread: thread::current(),
            }));
            // SAFETY: all zeros are valid, and the union is not read for a
            // filter that takes all devices.
            let mut filter: CM_NOTIFY_FILTER = unsafe { std::mem::zeroed() };
            filter.cbSize = size_of::<CM_NOTIFY_FILTER>() as u32;
            filter.Flags = CM_NOTIFY_FILTER_FLAG_ALL_DEVICE_INSTANCES;
            filter.FilterType = CM_NOTIFY_FILTER_TYPE_DEVICEINSTANCE;
            let mut registration = null_mut();
            // SAFETY: `news` lives until the registration has ended.
            let result = unsafe {
                CM_Register_Notification(&filter, news.cast(), Some(changed), &mut registration)
            };
            if result != CR_SUCCESS {
                // SAFETY: nothing was registered, so this is the only user.
                drop(unsafe { Box::from_raw(news) });
            }
            ensure!(result == CR_SUCCESS, "watching USB devices: {result}");
            Ok(Self {
                news,
                registration,
                started: Started::default(),
            })
        }

        /// Whether a device has come or gone since the last call.
        pub(crate) fn changed(&self) -> bool {
            // SAFETY: `news` lives as long as `self`.
            unsafe { &*self.news }.changed.swap(false, SeqCst)
        }

        /// The vendor, product and version of the devices that are there.
        pub(crate) fn devices(&mut self, vendors: &[u16]) -> Result<Vec<Device>> {
            let found = list(vendors)?;
            let named: Vec<_> = found
                .iter()
                .map(|(name, _)| (name.clone(), runs(name)))
                .collect();
            let there = self.started.there(&named);
            Ok(found
                .into_iter()
                .zip(there)
                .filter_map(|((_, device), there)| there.then_some(device))
                .collect())
        }
    }

    impl Drop for Watch {
        fn drop(&mut self) {
            // SAFETY: ending the registration waits for running callbacks,
            // so afterwards nothing else uses `news`.
            unsafe {
                CM_Unregister_Notification(self.registration);
                drop(Box::from_raw(self.news));
            }
        }
    }

    unsafe extern "system" fn changed(
        _: HCMNOTIFICATION,
        context: *const c_void,
        _: CM_NOTIFY_ACTION,
        _: *const CM_NOTIFY_EVENT_DATA,
        _: u32,
    ) -> u32 {
        // SAFETY: `context` is the `News` of a registration that still runs.
        let news = unsafe { &*context.cast::<News>() };
        news.changed.store(true, SeqCst);
        news.thread.unpark();
        0
    }

    /// The devices that Windows lists now, with no memory of before.
    pub(crate) fn present(vendors: &[u16]) -> Result<Vec<Device>> {
        Ok(list(vendors)?.into_iter().map(|(_, d)| d).collect())
    }

    fn list(vendors: &[u16]) -> Result<Vec<(String, Device)>> {
        let flags = CM_GETIDLIST_FILTER_ENUMERATOR | CM_GETIDLIST_FILTER_PRESENT;
        let usb = wide("USB");
        let names = text_list(
            // SAFETY: the filter ends in zero and the size is one number.
            |len| unsafe { CM_Get_Device_ID_List_SizeW(len, usb.as_ptr(), flags) },
            // SAFETY: the buffer has the length that goes with it.
            |to, len| unsafe { CM_Get_Device_ID_ListW(usb.as_ptr(), to, len, flags) },
        )?;
        Ok(names
            .into_iter()
            .filter_map(|name| {
                let (vendor, product) = ids(&name)?;
                if !vendors.contains(&vendor) {
                    return None;
                }
                let version = hardware(&name).iter().find_map(|id| version(id));
                Some((name, (vendor, product, version.unwrap_or(0))))
            })
            .collect())
    }

    fn runs(name: &str) -> bool {
        let name = wide(name);
        [GUID_DEVINTERFACE_USB_DEVICE, GUID_DEVINTERFACE_USB_HUB]
            .iter()
            .any(|class| {
                let mut len = 0;
                // SAFETY: the name ends in zero and the size is one number.
                let result = unsafe {
                    CM_Get_Device_Interface_List_SizeW(
                        &mut len,
                        class,
                        name.as_ptr(),
                        CM_GET_DEVICE_INTERFACE_LIST_PRESENT,
                    )
                };
                // An empty list is one zero.
                result == CR_SUCCESS && len > 1
            })
    }

    fn hardware(name: &str) -> Vec<String> {
        let name = wide(name);
        let mut device = 0;
        let mut kind = 0;
        let mut buffer = [0u16; 512];
        let mut size = size_of_val(&buffer) as u32;
        // SAFETY: the name ends in zero, and the buffer has the given size.
        let result = unsafe {
            match CM_Locate_DevNodeW(&mut device, name.as_ptr(), CM_LOCATE_DEVNODE_NORMAL) {
                CR_SUCCESS => CM_Get_DevNode_PropertyW(
                    device,
                    &DEVPKEY_Device_HardwareIds,
                    &mut kind,
                    buffer.as_mut_ptr().cast(),
                    &mut size,
                    0,
                ),
                failed => failed,
            }
        };
        if result == CR_SUCCESS && kind == DEVPROP_TYPE_STRING_LIST {
            texts(&buffer[..size as usize / 2])
        } else {
            Vec::new()
        }
    }

    /// Reads a list whose length can grow between the two calls.
    fn text_list(
        size: impl Fn(&mut u32) -> CONFIGRET,
        read: impl Fn(*mut u16, u32) -> CONFIGRET,
    ) -> Result<Vec<String>> {
        let mut result = CR_BUFFER_SMALL;
        for _ in 0..5 {
            let mut len = 0;
            result = size(&mut len);
            if result != CR_SUCCESS {
                break;
            }
            let mut buffer = vec![0u16; len as usize];
            result = read(buffer.as_mut_ptr(), len);
            match result {
                CR_SUCCESS => return Ok(texts(&buffer)),
                CR_BUFFER_SMALL => {}
                _ => break,
            }
        }
        anyhow::bail!("listing USB devices: {result}")
    }

    fn texts(list: &[u16]) -> Vec<String> {
        list.split(|c| *c == 0)
            .filter(|text| !text.is_empty())
            .map(String::from_utf16_lossy)
            .collect()
    }

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain([0]).collect()
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use nusb::MaybeFuture;

        /// Every device with a driver is found here too, with the same
        /// version. Also shows how long each way of listing takes.
        #[test]
        fn finds_what_the_usb_library_finds() {
            let at = std::time::Instant::now();
            let known: Vec<_> = nusb::list_devices()
                .wait()
                .unwrap()
                .map(|d| (d.vendor_id(), d.product_id(), d.device_version()))
                .collect();
            let library = at.elapsed();
            let vendors: Vec<_> = known.iter().map(|d| d.0).collect();
            let mut watch = Watch::new().unwrap();
            let at = std::time::Instant::now();
            let found = watch.devices(&vendors).unwrap();
            println!(
                "{} devices: library {library:?}, here {:?}",
                known.len(),
                at.elapsed()
            );
            for device in &known {
                assert!(found.contains(device), "{device:04x?} not in {found:04x?}");
            }
            assert_eq!(present(&vendors).unwrap().len(), found.len());
            assert!(present(&[]).unwrap().is_empty());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_numbers_in_the_names() {
        for (name, expected) in [
            (r"USB\VID_05E3&PID_0610\5&2c2a&0&4", Some((0x05e3, 0x0610))),
            (r"usb\vid_05e3&pid_0627\0001", Some((0x05e3, 0x0627))),
            (r"USB\VID_1532&PID_00B7&MI_01\6&1&0&0001", None),
            (r"USB\ROOT_HUB30\4&1&0&0", None),
            (r"HID\VID_05E3&PID_0610\1", None),
            ("USB", None),
            ("", None),
        ] {
            assert_eq!(ids(name), expected, "{name}");
        }
        assert_eq!(version(r"USB\VID_05E3&PID_0610&REV_6604"), Some(0x6604));
        assert_eq!(version(r"USB\VID_05E3&PID_0610"), None);
    }

    #[test]
    fn a_device_counts_before_its_driver_and_not_after_it() {
        let mut started = Started::default();
        let mut there = |found: &[(&str, bool)]| {
            let found: Vec<_> = found.iter().map(|(n, r)| (n.to_string(), *r)).collect();
            started.there(&found)
        };
        assert_eq!(there(&[("hub", false)]), [true]);
        assert_eq!(there(&[("hub", true)]), [true]);
        // Gone, though a program still holds on to it.
        assert_eq!(there(&[("hub", false), ("link", false)]), [false, true]);
        assert_eq!(there(&[("link", true)]), [true]);
        // The name was free in between, so this one is new.
        assert_eq!(there(&[("hub", false), ("link", false)]), [true, false]);
    }
}
