//! The IORegistry, where macOS describes each device: the device a HID service or interface belongs
//! to, and where it is plugged in. Two identical devices have the same vendor and product ids, but
//! not the same `LocationID`, which tells the USB port and hubs between the Mac and the device.

use std::ffi::{CStr, c_char, c_void};
use std::ptr;

use core_foundation::base::{CFType, CFTypeRef, TCFType};
use core_foundation::boolean::CFBoolean;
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
    pub primary_keyboard: bool,
    pub built_in_keyboard: bool,
    pub french_keyboard: bool,
}

/// The entry whose registry id is `id`, as the event tap names the HID service behind an event, or
/// `None` when it is gone. Vendor, product and location can come from the parent device.
/// Built-in keyboard metadata must come from the entry itself.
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
        // The keyboard HID device and the service that emits key events have separate
        // registry IDs. Require the keyboard metadata on the entry itself in both cases.
        let direct = |name| property(service, name, 0);
        let page = direct("PrimaryUsagePage").and_then(number);
        let usage = direct("PrimaryUsage").and_then(number);
        let primary_keyboard = (page, usage) == (Some(1), Some(6));
        let built_in_keyboard = primary_keyboard
            && direct("Built-In").and_then(|v| v.downcast::<CFBoolean>()).is_some_and(bool::from)
            && keyboard_usage(
                page,
                usage,
                direct("Transport").and_then(|v| v.downcast::<CFString>()).map(|s| s.to_string()).as_deref(),
            );
        // The language can be on the keyboard event driver below the FIFO HID device.
        // Never consult a sibling or infer the physical layout from the current input source.
        let french_keyboard = built_in_keyboard
            && property(service, "KeyboardLanguage", ITERATE_RECURSIVELY)
                .and_then(|v| v.downcast::<CFString>())
                .is_some_and(|s| s == "French");
        let entry = Entry {
            primary_keyboard,
            built_in_keyboard,
            french_keyboard,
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
    at_path(path)?.location
}

pub(crate) fn at_path(path: &CStr) -> Option<Entry> {
    let id = path.to_str().ok()?.strip_prefix("DevSrvsID:")?.parse().ok()?;
    entry(id)
}

type IoObject = u32;
const ITERATE_RECURSIVELY: u32 = 1;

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
    const ITERATE_PARENTS: u32 = 2;
    // SAFETY: the caller holds the service.
    unsafe { property(service, name, ITERATE_RECURSIVELY | ITERATE_PARENTS) }.and_then(number)
}

fn number(value: CFType) -> Option<i64> {
    value.downcast::<CFNumber>()?.to_i64()
}

/// # Safety
/// `service` must be a valid IOKit object.
unsafe fn property(service: IoObject, name: &str, options: u32) -> Option<CFType> {
    let key = CFString::new(name);
    // SAFETY: valid object, NUL-terminated plane name, live CFString key.
    let value = unsafe {
        IORegistryEntrySearchCFProperty(service, c"IOService".as_ptr(), key.as_concrete_TypeRef(), ptr::null(), options)
    };
    if value.is_null() {
        return None;
    }
    // SAFETY: the search returns a retained object that we now own.
    Some(unsafe { CFType::wrap_under_create_rule(value) })
}

fn keyboard_usage(page: Option<i64>, usage: Option<i64>, transport: Option<&str>) -> bool {
    matches!((page, usage, transport), (Some(1), Some(6), Some("FIFO" | "SPI")))
}

impl Entry {
    pub fn address(self) -> Option<String> {
        if self.built_in_keyboard {
            return Some(crate::units::BUILT_IN_KEYBOARD.to_owned());
        }
        Some(crate::units::address_of(self.vendor?, self.product?, self.location))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::units::BUILT_IN_KEYBOARD;

    #[test]
    fn built_in_keyboard_is_independent_of_usb_ids() {
        let device = Entry { built_in_keyboard: true, ..Entry::default() };
        let service = Entry { vendor: Some(0), product: Some(0), ..device };
        for entry in [device, service] {
            assert_eq!(entry.address().as_deref(), Some(BUILT_IN_KEYBOARD));
            assert_ne!(Entry { built_in_keyboard: false, ..entry }.address().as_deref(), Some(BUILT_IN_KEYBOARD));
        }
        assert_eq!(Entry::default().address(), None);
        assert!(keyboard_usage(Some(1), Some(6), Some("FIFO")));
        assert!(keyboard_usage(Some(1), Some(6), Some("SPI")));
        assert!(!keyboard_usage(Some(1), Some(2), Some("FIFO")));
        assert!(!keyboard_usage(Some(12), Some(6), Some("FIFO")));
        assert!(!keyboard_usage(Some(1), Some(6), None));
        assert!(!keyboard_usage(Some(1), Some(6), Some("Virtual")));
    }
}
