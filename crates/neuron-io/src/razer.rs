use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::ffi::CString;
use std::fmt;
use std::thread;
use std::time::Duration;

use hidapi::{HidApi, HidDevice};
use neuron_devices::razer::report::{Command, REPORT_LEN, Reply, Status, TRANSACTION_ID, commands};

/// Lighting only uses the known USB control interface. Never probe another path.
pub(crate) fn lighting_interface(api: &HidApi, pid: u16, port: u32) -> Option<HidDevice> {
    use hidapi::BusType;
    use neuron_devices::razer::{VENDOR_ID, control_interface};
    let mut paths = api
        .device_list()
        .filter(|d| {
            (d.vendor_id(), d.product_id()) == (VENDOR_ID, pid)
                && matches!(d.bus_type(), BusType::Usb)
                && Some(d.interface_number()) == control_interface(pid)
                && location(d.path()) == Some(port)
        })
        .map(|d| d.path());
    let path = paths.next()?;
    // hidapi may list several collections for the same interface.
    if paths.any(|other| other != path) {
        return None;
    }
    api.open_path(path).ok()
}

pub(crate) fn lighting_replies(
    device: &HidDevice,
    report: [u8; REPORT_LEN],
) -> Option<impl Iterator<Item = [u8; REPORT_LEN]> + '_> {
    // Send once. Pending or delayed responses only trigger another GET.
    let mut out = [0; REPORT_LEN + 1];
    out[1..].copy_from_slice(&report);
    device.send_feature_report(&out).ok()?;
    Some(std::iter::from_fn(move || {
        std::thread::sleep(Duration::from_millis(12));
        let mut buf = [0; REPORT_LEN + 1];
        let n = device.get_feature_report(&mut buf).ok()?;
        if n != buf.len() || buf[0] != 0 {
            return None;
        }
        buf[1..].try_into().ok()
    }))
}

#[derive(Debug)]
pub enum Error {
    Hid(hidapi::HidError),
    /// None of the device's HID interfaces answered the Razer protocol.
    NoControlInterface,
    /// The device kept answering "timeout": a wireless mouse asleep or out of reach.
    Asleep,
    NoReply,
    Status(Status),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Hid(e) => write!(f, "HID: {e}"),
            Error::NoControlInterface => f.write_str("no Razer control interface"),
            Error::Asleep => f.write_str("device asleep (move it to wake it up)"),
            Error::NoReply => f.write_str("no reply"),
            Error::Status(s) => write!(f, "device answered {s:?}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<hidapi::HidError> for Error {
    fn from(e: hidapi::HidError) -> Self {
        Error::Hid(e)
    }
}

thread_local! {
    /// The interface that answered for each device Neuron does not know, by vendor and product
    /// id, asked first the next time. Kept by number, which stays the same when the device
    /// reconnects; the device thread is the only one that opens devices.
    static CONTROL_INTERFACES: RefCell<HashMap<(u16, u16), i32>> = RefCell::default();
}

/// Where the device hidapi lists at `path` is plugged in (`units::address`).
#[cfg(target_os = "macos")]
pub(crate) use crate::registry::location;

#[cfg(not(target_os = "macos"))]
pub(crate) fn location(_path: &std::ffi::CStr) -> Option<u32> {
    None
}

/// Whether an interface with these collections (usage page, usage) is one whose feature reports
/// time out, 5 s each on macOS: a keyboard's, or a vendor-defined one. Asked last.
fn slow(collections: &[(u16, u16)]) -> bool {
    collections.iter().any(|&collection| collection == (0x01, 0x06) || collection.0 >= 0xFF00)
}

/// The control channel of one Razer device.
pub struct RazerControl {
    device: HidDevice,
    transaction_id: u8,
}

impl RazerControl {
    /// Finds the control interface by asking the HID interfaces of the device for its firmware
    /// version, the one known to answer first, and takes the first one that replies, even with
    /// "timeout" (a sleeping mouse). Other interfaces echo the request back, but one may now and
    /// then hand over a reply meant for the control interface: hence the known interfaces.
    /// Only the device plugged in at `location` (`units::address`), when given: another one of the
    /// same model may be plugged in elsewhere. Returns the firmware version when it was read.
    pub fn open(
        api: &HidApi,
        vendor_id: u16,
        product_id: u16,
        location: Option<u32>,
    ) -> Result<(RazerControl, Option<(u8, u8)>), Error> {
        // Over Bluetooth, no interface answers: asking each would only take time.
        if vendor_id != neuron_devices::razer::VENDOR_ID {
            return Err(Error::NoControlInterface);
        }
        // hidapi lists one entry per top-level collection: gather them by interface.
        let mut interfaces: BTreeMap<CString, (i32, Vec<(u16, u16)>)> = BTreeMap::new();
        let device = |d: &&hidapi::DeviceInfo| {
            d.vendor_id() == vendor_id
                && d.product_id() == product_id
                && location.is_none_or(|location| self::location(d.path()) == Some(location))
        };
        for d in api.device_list().filter(device) {
            let (_, collections) = interfaces.entry(d.path().to_owned()).or_insert((d.interface_number(), Vec::new()));
            collections.push((d.usage_page(), d.usage()));
        }
        let known = neuron_devices::razer::control_interface(product_id)
            .or_else(|| CONTROL_INTERFACES.with_borrow(|known| known.get(&(vendor_id, product_id)).copied()));
        let mut interfaces: Vec<_> = interfaces.into_iter().collect();
        interfaces.sort_by_key(|(_, (number, collections))| (Some(*number) != known, slow(collections)));
        // Preserve the known interface's failure if no alternative answers. Otherwise a
        // macOS access denial looks exactly like a device with no control interface.
        let mut failure = Error::NoControlInterface;
        for (path, (number, _)) in interfaces {
            let device = match api.open_path(&path) {
                Ok(device) => device,
                Err(error) => {
                    if Some(number) == known {
                        failure = Error::Hid(error);
                    }
                    continue;
                }
            };
            let control = RazerControl { device, transaction_id: TRANSACTION_ID };
            let firmware = match control.call(&commands::firmware(), 0) {
                Ok(reply) => Some(neuron_devices::razer::report::decode::firmware(&reply)),
                Err(Error::Asleep) => None,
                Err(error) => {
                    if Some(number) == known {
                        failure = error;
                    }
                    continue;
                }
            };
            // hidapi gives -1 when it cannot tell the interface number: nothing to remember then.
            if number >= 0 {
                CONTROL_INTERFACES.with_borrow_mut(|known| known.insert((vendor_id, product_id), number));
            }
            return Ok((control, firmware));
        }
        Err(failure)
    }

    /// Sends one command and waits for its reply. While the device answers "timeout" (asleep),
    /// the command is resent up to `wake_attempts` more times.
    pub fn call(&self, command: &Command, wake_attempts: u32) -> Result<Reply, Error> {
        let mut out = [0u8; REPORT_LEN + 1]; // byte 0 = report id 0, then the 90-byte report
        out[1..].copy_from_slice(&command.to_report(self.transaction_id));
        let mut asleep = false;
        for attempt in 0..=wake_attempts {
            if attempt > 0 {
                thread::sleep(Duration::from_millis(150));
            }
            self.device.send_feature_report(&out)?;
            asleep = false;
            for _ in 0..20 {
                thread::sleep(Duration::from_millis(12));
                let mut buf = [0u8; REPORT_LEN + 1];
                let n = self.device.get_feature_report(&mut buf)?;
                if n < REPORT_LEN + 1 {
                    continue;
                }
                let Some(reply) = Reply::parse(&buf[1..]) else { continue };
                if !reply.answers(command) {
                    continue; // a late reply to an earlier command
                }
                match reply.status {
                    Status::New | Status::Busy => continue,
                    Status::Timeout => {
                        asleep = true;
                        break;
                    }
                    Status::Ok => return Ok(reply),
                    other => return Err(Error::Status(other)),
                }
            }
            if !asleep {
                return Err(Error::NoReply);
            }
        }
        Err(if asleep { Error::Asleep } else { Error::NoReply })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The collections of the Tartarus Pro's interfaces, as hidapi lists them on macOS
    /// (2026-12-07): the two keyboard ones time out, the mouse one answers.
    #[test]
    fn keyboard_interfaces_are_asked_last() {
        assert!(slow(&[(0x01, 0x06)]));
        assert!(slow(&[(0x01, 0x00), (0x01, 0x06), (0x01, 0x80), (0x0c, 0x01)]));
        assert!(!slow(&[(0x01, 0x01), (0x01, 0x02)]));
        assert!(slow(&[(0xff00, 0x00)]));
    }
}
