use std::ffi::CString;
use std::fmt;
use std::thread;
use std::time::Duration;

use hidapi::{HidApi, HidDevice};
use neuron_devices::razer::report::{Command, REPORT_LEN, Reply, Status, TRANSACTION_ID, commands};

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

/// The control channel of one Razer device.
pub struct RazerControl {
    device: HidDevice,
    transaction_id: u8,
}

impl RazerControl {
    /// Finds the control interface by asking each HID interface of the device for its firmware
    /// version: only the control interface answers with a valid reply to that command (even a
    /// sleeping mouse answers "timeout" there). Returns the firmware version when it was read.
    pub fn open(api: &HidApi, vendor_id: u16, product_id: u16) -> Result<(RazerControl, Option<(u8, u8)>), Error> {
        let mut paths: Vec<CString> = api
            .device_list()
            .filter(|d| d.vendor_id() == vendor_id && d.product_id() == product_id)
            .map(|d| d.path().to_owned())
            .collect();
        paths.dedup();
        for path in paths {
            let Ok(device) = api.open_path(&path) else { continue };
            let control = RazerControl { device, transaction_id: TRANSACTION_ID };
            match control.call(&commands::firmware(), 0) {
                Ok(reply) => return Ok((control, Some(neuron_devices::razer::report::decode::firmware(&reply)))),
                Err(Error::Asleep) => return Ok((control, None)),
                Err(_) => continue,
            }
        }
        Err(Error::NoControlInterface)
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
