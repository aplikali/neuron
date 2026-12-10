//! Caps Lock on macOS, which handles the key itself before any app, so an event tap can neither
//! take nor change it. For a device whose Caps Lock the profile gives an action, the input service
//! has the system remap that device's key to `CAPS_LOCK_STAND_IN` (`hidutil`'s `UserKeyMapping`, on
//! that device's services only, until it is unplugged), and the router reads it back as Caps Lock.
//! Where Caps Lock keeps its own role, Neuron locks capitals itself (`IOHIDSetModifierLockState`).
//! Checked on macOS 27 with the Tartarus Pro, with no administrator rights (2026-12-10).

use std::ffi::c_void;
use std::process::Command;

use neuron_core::DeviceId;

use super::router::CAPS_LOCK_STAND_IN;

/// The HID usage of Caps Lock, page 7 (keyboard) in the high bits, as `UserKeyMapping` names keys.
const CAPS_LOCK_USAGE: u64 = 0x7_0000_0039;

/// Remaps the Caps Lock of `device` (`1532:0244`) to `CAPS_LOCK_STAND_IN`, or puts it back. Any
/// other `UserKeyMapping` set on the device goes too. A device id that is no USB vendor and
/// product does nothing.
pub(crate) fn remap(device: &DeviceId, on: bool) -> Result<(), String> {
    let Some((vendor, product)) = device.0.split_once(':') else { return Ok(()) };
    let (Ok(vendor), Ok(product)) = (u16::from_str_radix(vendor, 16), u16::from_str_radix(product, 16)) else {
        return Ok(());
    };
    let matching = format!(r#"{{"VendorID":{vendor},"ProductID":{product}}}"#);
    let mapping = if on {
        let stand_in = 0x7_0000_0000 | u64::from(CAPS_LOCK_STAND_IN.usage());
        format!(
            r#"{{"UserKeyMapping":[{{"HIDKeyboardModifierMappingSrc":{CAPS_LOCK_USAGE},"HIDKeyboardModifierMappingDst":{stand_in}}}]}}"#
        )
    } else {
        r#"{"UserKeyMapping":[]}"#.to_string()
    };
    let output = Command::new("/usr/bin/hidutil")
        .args(["property", "--matching", &matching, "--set", &mapping])
        .output()
        .map_err(|e| format!("hidutil: {e}"))?;
    if !output.status.success() {
        return Err(format!("hidutil: {}", String::from_utf8_lossy(&output.stderr).trim()));
    }
    Ok(())
}

type IoObject = u32;

#[link(name = "IOKit", kind = "framework")]
unsafe extern "C" {
    fn IOServiceMatching(name: *const std::ffi::c_char) -> *mut c_void;
    fn IOServiceGetMatchingService(main_port: u32, matching: *mut c_void) -> IoObject;
    fn IOServiceOpen(service: IoObject, owning_task: u32, kind: u32, connect: *mut IoObject) -> i32;
    fn IOServiceClose(connect: IoObject) -> i32;
    fn IOObjectRelease(object: IoObject) -> i32;
    fn IOHIDGetModifierLockState(handle: IoObject, selector: i32, state: *mut bool) -> i32;
    fn IOHIDSetModifierLockState(handle: IoObject, selector: i32, state: bool) -> i32;
}

unsafe extern "C" {
    static mach_task_self_: u32;
}

/// `kIOHIDParamConnectType`, and `kIOHIDCapsLockState`.
const PARAM_CONNECT: u32 = 1;
const CAPS_LOCK_STATE: i32 = 1;

/// Locks capitals, or unlocks them, as a press of Caps Lock does.
pub(crate) fn toggle() {
    // SAFETY: plain IOKit calls on objects this function opens and releases.
    unsafe {
        let service = IOServiceGetMatchingService(0, IOServiceMatching(c"IOHIDSystem".as_ptr()));
        if service == 0 {
            return;
        }
        let mut connect = 0;
        let opened = IOServiceOpen(service, mach_task_self_, PARAM_CONNECT, &mut connect);
        IOObjectRelease(service);
        if opened != 0 {
            return;
        }
        let mut locked = false;
        if IOHIDGetModifierLockState(connect, CAPS_LOCK_STATE, &mut locked) == 0 {
            IOHIDSetModifierLockState(connect, CAPS_LOCK_STATE, !locked);
        }
        IOServiceClose(connect);
    }
}
