//! Open an external display through its own Apple silicon AV service.

use super::i2c::{Connection, check_address, split_packet};
use super::macos_ddc::{chip_address, external, port_name};
use super::{
    Ddc, Identity,
    system::{Error, SUPPORTED},
};
use anyhow::{Context, Result, ensure};
use core_foundation::base::{CFAllocatorRef, CFType, CFTypeRef, TCFType, kCFAllocatorDefault};
use core_foundation::data::{CFData, CFDataRef};
use core_foundation::string::{CFString, CFStringCreateWithCString, kCFStringEncodingUTF8};
use i2c::{Address, Master, ReadWrite};
use io_kit_sys::keys::kIOServicePlane;
use io_kit_sys::ret::{IOReturn, kIOReturnSuccess};
use io_kit_sys::types::{io_object_t, io_service_t};
use io_kit_sys::{
    IOIteratorIsValid, IOIteratorNext, IOObjectRelease, IORegistryEntryCreateCFProperty,
    IORegistryEntryGetParentEntry, IORegistryEntryGetRegistryEntryID, IOServiceGetMatchingServices,
    IOServiceMatching, kIOMasterPortDefault,
};
use std::ffi::{CStr, c_void};
use std::io;
use std::mem::transmute;
use std::ptr::{NonNull, null};
use std::sync::LazyLock;

pub struct ListedMonitor {
    pub identity: Identity,
    pub connector: String,
    proxy: Object,
}

pub(super) fn list() -> Result<Vec<ListedMonitor>> {
    let Some(api) = IOAV.as_ref() else {
        return Ok(Vec::new());
    };
    // SAFETY: The class name is a static C string.
    let matching = unsafe { IOServiceMatching(c"DCPAVServiceProxy".as_ptr()) };
    ensure!(!matching.is_null(), "could not create the display search");
    let mut iter = 0;
    // SAFETY: IOKit consumes the matching dictionary even on failure.
    let status = unsafe { IOServiceGetMatchingServices(kIOMasterPortDefault, matching, &mut iter) };
    let iter = Object::new(iter);
    ensure!(
        status == kIOReturnSuccess,
        "could not list displays (IOKit {status:#x})"
    );
    let Some(iter) = iter else {
        return Ok(Vec::new());
    };

    let mut monitors = Vec::new();
    // SAFETY: The iterator stays live and each returned entry belongs to us.
    while let Some(proxy) = Object::new(unsafe { IOIteratorNext(iter.0) }) {
        let mut id = 0;
        // SAFETY: The proxy is live and id is writable.
        if unsafe { IORegistryEntryGetRegistryEntryID(proxy.0, &mut id) } != kIOReturnSuccess {
            continue;
        }
        if let Ok((_, identity)) = api.identify(&proxy) {
            monitors.push(ListedMonitor {
                identity,
                connector: port_name(id),
                proxy,
            });
        }
    }
    // A partial list could make two identical monitors look like one.
    // SAFETY: The iterator is still ours.
    ensure!(
        unsafe { IOIteratorIsValid(iter.0) } != 0,
        "the display list changed during the search"
    );
    Ok(monitors)
}

pub(super) fn open(monitor: &ListedMonitor) -> Result<impl Ddc + use<>> {
    let api = IOAV.as_ref().context(Error::NoBus)?;
    let (service, identity) = api.identify(&monitor.proxy)?;
    if identity != monitor.identity {
        return Err(Error::Missing.into());
    }
    let class = monitor
        .proxy
        .parent()
        .and_then(|parent| parent.string(c"EPICProviderClass"));
    Ok(Connection::new(Device {
        api,
        service,
        chip: chip_address(class.as_deref()),
    }))
}

// IOKit gives us one reference for each iterator, entry and parent.
struct Object(io_object_t);

impl Object {
    fn new(handle: io_object_t) -> Option<Self> {
        (handle != 0).then(|| Self(handle))
    }

    fn parent(&self) -> Option<Self> {
        let mut parent = 0;
        // SAFETY: This entry is live and the output holds one registry handle.
        let status = unsafe { IORegistryEntryGetParentEntry(self.0, kIOServicePlane, &mut parent) };
        Self::new(parent).filter(|_| status == kIOReturnSuccess)
    }

    fn string(&self, key: &CStr) -> Option<String> {
        // SAFETY: The name is terminated. Check for null before wrapping the owned key.
        let key = unsafe {
            CFStringCreateWithCString(kCFAllocatorDefault, key.as_ptr(), kCFStringEncodingUTF8)
        };
        if key.is_null() {
            return None;
        }
        let key = unsafe { CFString::wrap_under_create_rule(key) };
        // SAFETY: Both inputs stay live and Create gives us ownership of the property.
        let property = unsafe {
            owned(IORegistryEntryCreateCFProperty(
                self.0,
                key.as_concrete_TypeRef(),
                kCFAllocatorDefault,
                0,
            ))
        }?;
        Some(property.downcast_into::<CFString>()?.to_string())
    }
}

impl Drop for Object {
    fn drop(&mut self) {
        // SAFETY: This is the only owner of this reference.
        let status = unsafe { IOObjectRelease(self.0) };
        if status != kIOReturnSuccess {
            crate::log!("could not release a display registry object (IOKit {status:#x})");
        }
    }
}

// SAFETY: Pass only the result of a Core Foundation Create or Copy operation.
unsafe fn owned(raw: CFTypeRef) -> Option<CFType> {
    (!raw.is_null()).then(|| unsafe { CFType::wrap_under_create_rule(raw) })
}

// Signatures: ddc-macos 0.2.2 (MIT, arm.rs), m1ddc (MIT, i2c.h) and
// zhuowei's IOAVService_Private.h for CopyEDID.
type Create = unsafe extern "C" fn(CFAllocatorRef, io_service_t) -> CFTypeRef;
type CopyEdid = unsafe extern "C" fn(CFTypeRef, *mut CFDataRef) -> IOReturn;
type Transfer = unsafe extern "C" fn(CFTypeRef, u32, u32, *mut c_void, u32) -> IOReturn;

struct AvFunctions {
    create: Create,
    copy_edid: CopyEdid,
    read: Transfer,
    write: Transfer,
}

static IOAV: LazyLock<Option<AvFunctions>> = LazyLock::new(|| {
    type Symbol = NonNull<c_void>;

    if !SUPPORTED {
        return None;
    }
    // ddc-macos and m1ddc link CoreDisplay for these calls; IOKit is loaded anyway.
    // Load it too, so that the search finds them in either. A failure only leaves IOKit.
    // SAFETY: The path is terminated. The framework is never unloaded.
    unsafe {
        libc::dlopen(
            c"/System/Library/Frameworks/CoreDisplay.framework/CoreDisplay".as_ptr(),
            libc::RTLD_LAZY | libc::RTLD_GLOBAL,
        )
    };
    fn symbol(name: &CStr) -> Option<Symbol> {
        // SAFETY: The symbol name is terminated and the frameworks stay loaded.
        NonNull::new(unsafe { libc::dlsym(libc::RTLD_DEFAULT, name.as_ptr()) })
    }
    // SAFETY: Each non-null address is paired with its C signature above.
    Some(unsafe {
        AvFunctions {
            create: transmute::<Symbol, Create>(symbol(c"IOAVServiceCreateWithService")?),
            copy_edid: transmute::<Symbol, CopyEdid>(symbol(c"IOAVServiceCopyEDID")?),
            read: transmute::<Symbol, Transfer>(symbol(c"IOAVServiceReadI2C")?),
            write: transmute::<Symbol, Transfer>(symbol(c"IOAVServiceWriteI2C")?),
        }
    })
});

impl AvFunctions {
    fn identify(&self, proxy: &Object) -> Result<(CFType, Identity)> {
        if !external(proxy.string(c"Location").as_deref()) {
            return Err(Error::Missing.into());
        }
        // SAFETY: The proxy is a retained DCPAVServiceProxy. Create returns an owned service.
        let service =
            unsafe { owned((self.create)(kCFAllocatorDefault, proxy.0)) }.context(Error::NoBus)?;
        let mut edid = null();
        // SAFETY: Copy writes one owned CFData reference for this service.
        let status = unsafe { (self.copy_edid)(service.as_CFTypeRef(), &mut edid) };
        // Take ownership before checking the status in case an error also returned data.
        let data = unsafe { owned(edid.cast()) };
        ensure!(
            status == kIOReturnSuccess,
            "could not read the display EDID (IOKit {status:#x})"
        );
        let data = data
            .and_then(CFType::downcast_into::<CFData>)
            .context("missing display EDID")?;
        Ok((service, Identity::from_edid(data.bytes())?))
    }
}

struct Device {
    api: &'static AvFunctions,
    service: CFType,
    chip: u32,
}

impl Device {
    fn transfer(&self, call: Transfer, offset: u32, data: &mut [u8]) -> io::Result<()> {
        let len = u32::try_from(data.len()).map_err(|_| io::Error::other("I2C buffer too long"))?;
        if len == 0 {
            return Err(io::Error::other("empty I2C buffer"));
        }
        // SAFETY: The service owns its reference and the buffer is writable for len bytes.
        let status = unsafe {
            call(
                self.service.as_CFTypeRef(),
                self.chip,
                offset,
                data.as_mut_ptr().cast(),
                len,
            )
        };
        if status != kIOReturnSuccess {
            return Err(io::Error::other(format!(
                "monitor I2C transfer failed (IOKit {status:#x})"
            )));
        }
        Ok(())
    }
}

impl Master for Device {
    type Error = io::Error;
}

impl Address for Device {
    fn set_slave_address(&mut self, addr: u16, tenbit: bool) -> io::Result<()> {
        check_address(addr, tenbit)
    }
}

impl ReadWrite for Device {
    fn i2c_write(&mut self, packet: &[u8]) -> io::Result<()> {
        let (offset, data) = split_packet(packet)?;
        // Some declarations take a mutable pointer even for writes.
        self.transfer(self.api.write, u32::from(offset), &mut data.to_vec())
    }

    fn i2c_read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        self.transfer(self.api.read, 0, buffer)?;
        Ok(buffer.len())
    }
}
