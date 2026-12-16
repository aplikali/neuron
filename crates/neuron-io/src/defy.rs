use std::fmt;
use std::io::{Read, Write};
use std::time::{Duration, Instant};

use neuron_devices::defy;
use serialport::{SerialPort, SerialPortType};

#[derive(Debug)]
pub enum Error {
    Serial(serialport::Error),
    Io(std::io::Error),
    Forbidden(String),
    Timeout,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Serial(e) => write!(f, "serial: {e}"),
            Error::Io(e) => write!(f, "serial I/O: {e}"),
            Error::Forbidden(c) => write!(f, "refusing to send '{c}'"),
            Error::Timeout => f.write_str("no complete reply"),
        }
    }
}

impl std::error::Error for Error {}

/// Serial port of the connected Dygma keyboard with this product id (prefers `/dev/cu.*` on macOS).
pub fn find_port(product_id: u16) -> Option<String> {
    let ports = serialport::available_ports().ok()?;
    let mut dygma: Vec<String> = ports
        .into_iter()
        .filter(|p| {
            matches!(&p.port_type, SerialPortType::UsbPort(usb) if usb.vid == defy::VENDOR_ID && usb.pid == product_id)
        })
        .map(|p| p.port_name)
        .collect();
    dygma.sort_by_key(|name| !name.starts_with("/dev/cu."));
    dygma.into_iter().next()
}

/// Keep the same serial endpoint throughout a remote hold. macOS lists
/// both a dial-in and a call-out node for one USB port.
#[derive(PartialEq, Eq, Clone)]
pub(crate) struct Endpoint {
    path: String,
    serial: Option<String>,
}

impl Endpoint {
    #[cfg(test)]
    pub(crate) fn test_port(serial: &str) -> Self {
        Self { path: "test".into(), serial: Some(serial.into()) }
    }

    pub(crate) fn unique(product: u16) -> Result<Self, String> {
        let ports = serialport::available_ports().map_err(|e| e.to_string())?;
        let candidates = ports.into_iter().filter_map(|p| {
            let SerialPortType::UsbPort(usb) = p.port_type else { return None };
            (usb.vid == defy::VENDOR_ID && usb.pid == product)
                .then_some(Self { path: p.port_name, serial: usb.serial_number })
        });
        Self::select(candidates)
    }

    fn select(ports: impl Iterator<Item = Self>) -> Result<Self, String> {
        let mut endpoints = ports.filter(|p| !p.path.starts_with("/dev/tty."));
        let target = endpoints.next().ok_or("Port du Defy indisponible.")?;
        if endpoints.next().is_some() {
            return Err("Plusieurs Defy identiques sont connectés.".into());
        }
        Ok(target)
    }

    pub(crate) fn open(&self) -> Result<FocusPort, String> {
        FocusPort::open(&self.path).map_err(|e| e.to_string())
    }
}

pub struct FocusPort {
    port: Box<dyn SerialPort>,
}

impl FocusPort {
    pub fn open(path: &str) -> Result<FocusPort, Error> {
        let port = serialport::new(path, 115_200).timeout(Duration::from_millis(100)).open().map_err(Error::Serial)?;
        Ok(FocusPort { port })
    }

    /// Sends one Focus command and returns the reply body.
    pub fn request(&mut self, command: &str, args: &[&str]) -> Result<String, Error> {
        self.request_within(command, args, Duration::from_secs(3))
    }

    /// Sends one Focus command and waits up to `wait` for the reply body: longer for a command that
    /// writes to the keyboard's memory.
    pub fn request_within(&mut self, command: &str, args: &[&str], wait: Duration) -> Result<String, Error> {
        let line = defy::request(command, args).map_err(|e| Error::Forbidden(e.0))?;
        let _ = self.port.clear(serialport::ClearBuffer::Input);
        self.port.write_all(line.as_bytes()).map_err(Error::Io)?;

        let deadline = Instant::now() + wait;
        let mut buffer = String::new();
        let mut chunk = [0u8; 4096];
        while Instant::now() < deadline {
            match self.port.read(&mut chunk) {
                Ok(n) => buffer.push_str(&String::from_utf8_lossy(&chunk[..n])),
                Err(e) if e.kind() == std::io::ErrorKind::TimedOut => {}
                Err(e) => return Err(Error::Io(e)),
            }
            if let Some(body) = defy::complete_reply(&buffer) {
                return Ok(body);
            }
        }
        Err(Error::Timeout)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_serial_endpoint_with_its_mac_alias_but_no_ambiguous_pair() {
        let port = |path: &str, id: &str| Endpoint { path: path.into(), serial: Some(id.into()) };
        let a = port("/dev/cu.defy", "A");
        let alias = port("/dev/tty.defy", "A");
        let b = port("/dev/cu.other", "B");
        assert!(Endpoint::select([alias, a.clone()].into_iter()).unwrap() == a);
        assert!(Endpoint::select([a.clone(), b].into_iter()).is_err());
        assert!(Endpoint::select(std::iter::empty()).is_err());
        assert!(a != port("/dev/cu.defy", "B"));
    }
}
