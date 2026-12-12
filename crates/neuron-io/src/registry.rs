//! The IORegistry, where macOS describes each device: the device a HID service or interface belongs
//! to, and where it is plugged in. Two identical devices have the same vendor and product ids, but
//! not the same `LocationID`, which tells the USB port and hubs between the Mac and the device.

use std::ffi::{CStr, c_char, c_void};
use std::ptr;

use core_foundation::base::{CFType, CFTypeRef, TCFType};
use core_foundation::number::CFNumber;
use core_foundation::string::{CFString, CFStringRef};

/// What the IORegistry says of one of its entries.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Entry {
    pub vendor: Option<u16>,
    pub product: Option<u16>,
    /// Where the device is plugged in: the same for each of its interfaces and services, and again
    /// when it is plugged back into the same port.
    pub location: Option<u32>,
}

/// The entry whose registry id is `id`, as the event tap names the HID service behind an event, or
/// `None` when it is gone. A property the entry lacks is taken from the first of its parents that
/// has it: the interface's device.
pub(crate) fn entry(id: u64) -> Option<Entry> {
    // SAFETY: plain IOKit calls; the matching dictionary is consumed by IOServiceGetMatchingService
    // and the service is released once read.
    unsafe {
        let matching = IORegistryEntryIDMatching(id);
        if matching.is_null() {
            return None;
        }
        let service = IOServiceGetMatchingService(0, matching);
        if service == 0 {
            return None;
        }
        let entry = Entry {
            vendor: number_property(service, "VendorID").and_then(|n| u16::try_from(n).ok()),
            product: number_property(service, "ProductID").and_then(|n| u16::try_from(n).ok()),
            location: number_property(service, "LocationID").and_then(|n| u32::try_from(n).ok()),
        };
        IOObjectRelease(service);
        Some(entry)
    }
}

/// Where the device hidapi lists at `path` is plugged in. hidapi names each device by its registry
/// id on macOS (`DevSrvsID:4294976105`).
pub(crate) fn location(path: &CStr) -> Option<u32> {
    let id = path.to_str().ok()?.strip_prefix("DevSrvsID:")?.parse().ok()?;
    entry(id)?.location
}

type IoObject = u32;

#[link(name = "IOKit", kind = "framework")]
unsafe extern "C" {
    fn IORegistryEntryIDMatching(entry_id: u64) -> *mut c_void;
    fn IOServiceGetMatchingService(main_port: u32, matching: *mut c_void) -> IoObject;
    fn IORegistryEntrySearchCFProperty(
        entry: IoObject,
        plane: *const c_char,
        key: CFStringRef,
        allocator: *const c_void,
        options: u32,
    ) -> CFTypeRef;
    fn IOObjectRelease(object: IoObject) -> i32;
}

/// A numeric property of `service` or of the first of its ancestors that has it.
///
/// # Safety
/// `service` must be a valid IOKit object.
unsafe fn number_property(service: IoObject, name: &str) -> Option<i64> {
    const ITERATE_RECURSIVELY: u32 = 1;
    const ITERATE_PARENTS: u32 = 2;
    let key = CFString::new(name);
    // SAFETY: valid object, NUL-terminated plane name, live CFString key.
    let value = unsafe {
        IORegistryEntrySearchCFProperty(
            service,
            c"IOService".as_ptr(),
            key.as_concrete_TypeRef(),
            ptr::null(),
            ITERATE_RECURSIVELY | ITERATE_PARENTS,
        )
    };
    if value.is_null() {
        return None;
    }
    // SAFETY: the search returns a retained object that we now own.
    let value = unsafe { CFType::wrap_under_create_rule(value) };
    value.downcast::<CFNumber>()?.to_i64()
}
