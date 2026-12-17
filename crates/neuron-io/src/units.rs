//! Which physical unit each connected device is.
//!
//! A device is connected by its connection, `vendor:product` in hex (`1532:00aa`): Neuron reads its
//! model from it. The same mouse has another connection on its cable, on its receiver and over
//! Bluetooth, and two identical mice on the same kind of connection share one: a Razer device over
//! USB is reached at its address, its connection and where it is plugged in (`1532:00ab@02144140`),
//! which events, `hidutil` and hidapi name it by. A Razer device gives its serial number on each
//! connection, which names the unit (`razer:PM2414H26300793`): profiles and settings name the unit,
//! so that a mouse keeps them whatever it is connected by, and each of two identical mice has its
//! own. A device whose serial number Neuron does not read keeps its connection for a name.

use std::collections::BTreeMap;

use neuron_devices::razer;
use serde::{Deserialize, Serialize};

use crate::scan::DeviceStatus;

/// The Mac's built-in keyboard can have no USB IDs at all. Never match it by zero IDs.
pub const BUILT_IN_KEYBOARD: &str = "apple:internal-keyboard";

/// Whether `id` names a connection, `vendor:product` in hex (`1532:00aa`), rather than a unit.
pub fn is_connection(id: &str) -> bool {
    id.split_once(':').is_some_and(|(vendor, product)| {
        [vendor, product].iter().all(|part| part.len() == 4 && part.chars().all(|c| c.is_ascii_hexdigit()))
    })
}

/// Whether two devices of `vendor` on the same connection are told apart by where they are plugged
/// in (`address`): Razer ones over USB, which Neuron reaches through hidapi. A Dygma keyboard is
/// reached by its serial port, and a Razer device over Bluetooth by its model, one at a time.
pub fn located(vendor: u16) -> bool {
    vendor == razer::VENDOR_ID
}

/// The address of the device on `connection` plugged in at `location`, the USB `LocationID` macOS
/// gives each port (`1532:00ab@02144140`), or its connection alone when unknown.
pub fn address(connection: &str, location: Option<u32>) -> String {
    match location {
        Some(location) => format!("{connection}@{location:08x}"),
        None => connection.to_string(),
    }
}

/// The address of a device with these ids, plugged in at `location`, as the scans and events name
/// it: with its location only for a device told apart by it (`located`).
pub fn address_of(vendor: u16, product: u16, location: Option<u32>) -> String {
    address(&format!("{vendor:04x}:{product:04x}"), location.filter(|_| located(vendor)))
}

/// The connection and the location `address` names, when it is an address or a connection.
pub fn split_address(address: &str) -> Option<(&str, Option<u32>)> {
    let (connection, location) = match address.split_once('@') {
        Some((connection, location)) => (connection, Some(u32::from_str_radix(location, 16).ok()?)),
        None => (address, None),
    };
    is_connection(connection).then_some((connection, location))
}

/// The connection of the device at `address`, which its model goes by.
pub fn connection(address: &str) -> &str {
    split_address(address).map_or(address, |(connection, _)| connection)
}

/// Whether `device`, an address or a connection, names the device at `address`: a connection
/// names each device on it.
pub fn names(device: &str, address: &str) -> bool {
    match (split_address(device), split_address(address)) {
        (Some((connection, None)), Some((on, _))) => connection.eq_ignore_ascii_case(on),
        _ => device.eq_ignore_ascii_case(address),
    }
}

/// Whether a device on `connection` gives the serial number that names its unit: a Razer one, on
/// its cable, its receiver or over Bluetooth.
pub fn gives_serial(connection: &str) -> bool {
    let vendor = connection.split_once(':').and_then(|(vendor, _)| u16::from_str_radix(vendor, 16).ok());
    vendor.is_some_and(|vendor| vendor == razer::VENDOR_ID || vendor == razer::BLUETOOTH_VENDOR_ID)
}

/// The unit of the Razer device whose serial number is `serial`, unless that is no serial number
/// (empty, zeros, or not letters and digits). In capitals, as Razer prints them and as the remote
/// API reads them, whatever case the device gives.
pub fn razer_unit(serial: &str) -> Option<String> {
    let valid =
        serial.len() >= 4 && serial.chars().all(|c| c.is_ascii_alphanumeric()) && serial.chars().any(|c| c != '0');
    valid.then(|| format!("razer:{}", serial.to_ascii_uppercase()))
}

/// Whether `status` was named by the serial number it gave, not taken for the unit last met on its
/// connection.
pub fn read_by_serial(status: &DeviceStatus) -> bool {
    status.serial.as_deref().and_then(razer_unit).is_some_and(|unit| unit == status.id)
}

/// A unit Neuron has met on a connection.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Met {
    pub unit: String,
    pub connection: String,
    /// Where it was plugged in, for a device told apart by it (`address`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub location: Option<u32>,
}

impl Met {
    pub fn address(&self) -> String {
        address(&self.connection, self.location)
    }
}

/// Where Neuron has met each unit, the latest first. Kept in `settings.json`: a wireless mouse
/// asleep gives no serial number, and its receiver is taken for the unit last met on it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Units(Vec<Met>);

impl Units {
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Notes that `unit` is on `connection` now, plugged in at `location`. Returns whether that is
    /// news: a unit seen again where it was last seen, at a place it was the last one at, changes
    /// nothing. Two identical mice on their receivers are each the last one met at its own place.
    pub fn met(&mut self, unit: &str, connection: &str, location: Option<u32>) -> bool {
        let last = self.0.iter().find(|met| met.unit == unit);
        if self.on(connection, location) == Some(unit)
            && last.is_some_and(|met| met.connection == connection && met.location == location)
        {
            return false;
        }
        self.0.retain(|met| !(met.unit == unit && met.connection == connection));
        let met = Met { unit: unit.to_string(), connection: connection.to_string(), location };
        self.0.insert(0, met);
        true
    }

    /// The unit last met on `connection` plugged in at `location`, else the one last met on
    /// `connection` anywhere, as a receiver plugged into another port.
    pub fn on(&self, connection: &str, location: Option<u32>) -> Option<&str> {
        let on = |met: &&Met| met.connection == connection;
        let at = (self.0.iter()).find(|met| on(met) && location.is_some() && met.location == location);
        at.or_else(|| self.0.iter().find(on)).map(|met| met.unit.as_str())
    }

    /// A serial read now or the last unit seen at this exact port. The fallback
    /// in `on` is useful for display but cannot identify a moved receiver.
    pub fn confirmed(&self, device: &DeviceStatus) -> bool {
        read_by_serial(device)
            || (device.location.is_some()
                && self
                    .iter()
                    .find(|m| m.connection == device.connection && m.location == device.location)
                    .is_some_and(|m| m.unit == device.id))
    }

    /// The connection `unit` was last seen on.
    pub fn connection_of(&self, unit: &str) -> Option<&str> {
        self.0.iter().find(|met| met.unit == unit).map(|met| met.connection.as_str())
    }

    /// The unit last met at each address and on each connection: the one events from there are
    /// taken for (`on`).
    pub fn by_address(&self) -> BTreeMap<String, String> {
        let mut units = BTreeMap::new();
        for met in self.0.iter().rev() {
            units.insert(met.connection.clone(), met.unit.clone());
            if met.location.is_some() {
                units.insert(met.address(), met.unit.clone());
            }
        }
        units
    }

    /// Each connection with the one unit Neuron ever met on it. What the configuration said of
    /// such a connection, before Neuron told units apart, was said of that unit; of a connection
    /// where it met two, it cannot tell.
    pub fn sole(&self) -> Vec<(&str, &str)> {
        let mut sole: BTreeMap<&str, Option<&str>> = BTreeMap::new();
        for met in &self.0 {
            sole.entry(&met.connection)
                .and_modify(|unit| {
                    if *unit != Some(met.unit.as_str()) {
                        *unit = None;
                    }
                })
                .or_insert(Some(&met.unit));
        }
        sole.into_iter().filter_map(|(connection, unit)| Some((connection, unit?))).collect()
    }

    pub fn iter(&self) -> impl Iterator<Item = &Met> {
        self.0.iter()
    }
}

/// Names each device of `statuses` by its unit (`DeviceStatus::id`): the one its serial number
/// names, else the one last met where it is, as for a wireless mouse asleep, else its
/// connection. Notes in `units` where each unit read is. A unit may come out on two connections:
/// `once_each` lists it once.
pub fn identify(statuses: Vec<DeviceStatus>, units: &mut Units) -> Vec<DeviceStatus> {
    let mut named: Vec<DeviceStatus> = Vec::with_capacity(statuses.len());
    for mut status in statuses {
        if is_connection(&status.connection) {
            if let Some(unit) = status.serial.as_deref().and_then(razer_unit) {
                units.met(&unit, &status.connection, status.location);
                status.id = unit;
            } else if let Some(unit) = units.on(&status.connection, status.location) {
                status.id = unit.to_string();
            } else {
                status.id = status.connection.clone();
            }
        }
        named.push(status);
    }
    named
}

/// `statuses` with each unit once, where it is: on a connection that gave its serial number rather
/// than one only taken for it, as a receiver whose mouse is asleep or away; then on its cable or
/// receiver rather than over Bluetooth, when a mouse is on both.
pub fn once_each(statuses: impl IntoIterator<Item = DeviceStatus>) -> Vec<DeviceStatus> {
    let rank = |status: &DeviceStatus| (read_by_serial(status), !status.bluetooth);
    let mut listed: Vec<DeviceStatus> = Vec::new();
    for status in statuses {
        match listed.iter_mut().find(|other| other.id == status.id) {
            Some(other) if rank(&status) > rank(other) => *other = status,
            Some(_) => {}
            None => listed.push(status),
        }
    }
    listed
}

#[cfg(test)]
mod tests {
    use super::*;

    fn status(connection: &str, serial: Option<&str>) -> DeviceStatus {
        DeviceStatus {
            id: connection.into(),
            connection: connection.into(),
            serial: serial.map(str::to_string),
            bluetooth: connection.starts_with("068e"),
            ..Default::default()
        }
    }

    #[test]
    fn a_mouse_is_named_by_its_serial_number_whatever_it_is_connected_by() {
        let mut units = Units::default();
        let read = identify(vec![status("1532:00aa", Some("PM2414H26300793"))], &mut units);
        assert_eq!(read[0].id, "razer:PM2414H26300793");
        assert_eq!(read[0].connection, "1532:00aa");
        let read = identify(vec![status("068e:00ac", Some("PM2414H26300793"))], &mut units);
        assert_eq!(read[0].id, "razer:PM2414H26300793");
        assert_eq!(units.connection_of("razer:PM2414H26300793"), Some("068e:00ac"));
        // On its cable and over Bluetooth at once, it is shown once, on its cable.
        let both = vec![status("068e:00ac", Some("PM2414H26300793")), status("1532:00aa", Some("PM2414H26300793"))];
        let read = once_each(identify(both, &mut units));
        assert_eq!(read.len(), 1);
        assert_eq!(read[0].connection, "1532:00aa");
    }

    #[test]
    fn a_mouse_is_listed_where_it_answers_not_on_a_receiver_taken_for_it() {
        let mut units = Units::default();
        identify(vec![status("1532:00ab", Some("PM2414H26300793"))], &mut units);
        // Over Bluetooth now, its receiver still plugged in: the receiver gives no serial number.
        let both = vec![status("068e:00ac", Some("PM2414H26300793")), status("1532:00ab", None)];
        let named = identify(both, &mut units);
        assert!(named.iter().all(|status| status.id == "razer:PM2414H26300793"));
        let listed = once_each(named);
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].connection, "068e:00ac");
    }

    #[test]
    fn a_mouse_asleep_is_the_one_last_met_on_its_receiver() {
        let mut units = Units::default();
        // Never read: its connection names it.
        assert_eq!(identify(vec![status("1532:00ab", None)], &mut units)[0].id, "1532:00ab");
        identify(vec![status("1532:00ab", Some("PM2524H29500804"))], &mut units);
        assert_eq!(identify(vec![status("1532:00ab", None)], &mut units)[0].id, "razer:PM2524H29500804");
        // Another mouse on the cable the first one used: the cable is the other one's now.
        identify(vec![status("1532:00aa", Some("PM2524H29500804"))], &mut units);
        identify(vec![status("1532:00aa", Some("PM2414H26300793"))], &mut units);
        assert_eq!(units.on("1532:00aa", None), Some("razer:PM2414H26300793"));
        assert_eq!(units.by_address()["1532:00aa"], "razer:PM2414H26300793");
        // The first one was last seen on the cable; its receiver is still taken for it.
        assert_eq!(units.on("1532:00ab", None), Some("razer:PM2524H29500804"));
        assert_eq!(units.by_address()["1532:00ab"], "razer:PM2524H29500804");
        assert_eq!(units.connection_of("razer:PM2524H29500804"), Some("1532:00aa"));
    }

    #[test]
    fn statuses_of_separate_scans_list_each_unit_once() {
        let mut units = Units::default();
        let cable = identify(vec![status("1532:00aa", Some("PM2414H26300793"))], &mut units);
        let bluetooth = identify(vec![status("068e:00ac", Some("PM2414H26300793"))], &mut units);
        let keypad = identify(vec![status("1532:0244", Some("PM2327F36300115"))], &mut units);
        let listed = once_each(bluetooth.into_iter().chain(cable).chain(keypad));
        let connections: Vec<&str> = listed.iter().map(|status| status.connection.as_str()).collect();
        assert_eq!(connections, ["1532:00aa", "1532:0244"]);
    }

    #[test]
    fn a_unit_seen_again_where_it_was_is_no_news() {
        let mut units = Units::default();
        assert!(units.met("razer:A1B2", "1532:00ab", None));
        assert!(units.met("razer:C3D4", "1532:00aa", None));
        assert!(!units.met("razer:A1B2", "1532:00ab", None));
        assert!(!units.met("razer:C3D4", "1532:00aa", None));
        assert!(units.met("razer:A1B2", "1532:00aa", None));
        assert_eq!(units.on("1532:00aa", None), Some("razer:A1B2"));
        assert!(units.met("razer:C3D4", "1532:00aa", None));
        assert!(!units.met("razer:C3D4", "1532:00aa", None));
        assert_eq!(units.iter().count(), 3);
        // The receiver only ever had one unit; the cable had both.
        assert_eq!(units.sole(), [("1532:00ab", "razer:A1B2")]);
    }

    fn at(connection: &str, location: u32, serial: Option<&str>) -> DeviceStatus {
        DeviceStatus { location: Some(location), ..status(connection, serial) }
    }

    #[test]
    fn two_identical_mice_on_their_receivers_are_each_their_own() {
        let mut units = Units::default();
        // Before Neuron told places apart, one of them was met on the receivers' connection.
        units.met("razer:PM2414H26300793", "1532:00ab", None);
        let both = vec![
            at("1532:00ab", 0x0214_4140, Some("PM2524H29500804")),
            at("1532:00ab", 0x0214_4300, Some("PM2414H26300793")),
        ];
        let listed = once_each(identify(both, &mut units));
        let ids: Vec<&str> = listed.iter().map(|status| status.id.as_str()).collect();
        assert_eq!(ids, ["razer:PM2524H29500804", "razer:PM2414H26300793"]);
        // Read again, they are no news.
        assert!(!units.met("razer:PM2524H29500804", "1532:00ab", Some(0x0214_4140)));
        assert!(!units.met("razer:PM2414H26300793", "1532:00ab", Some(0x0214_4300)));
        // Asleep, each receiver is taken for its own mouse.
        let asleep = vec![at("1532:00ab", 0x0214_4140, None), at("1532:00ab", 0x0214_4300, None)];
        let ids: Vec<String> = identify(asleep, &mut units).into_iter().map(|status| status.id).collect();
        assert_eq!(ids, ["razer:PM2524H29500804", "razer:PM2414H26300793"]);
        // Events name each by its address; a receiver plugged in elsewhere is taken for the mouse last
        // met on the connection.
        let by_address = units.by_address();
        assert_eq!(by_address["1532:00ab@02144140"], "razer:PM2524H29500804");
        assert_eq!(by_address["1532:00ab@02144300"], "razer:PM2414H26300793");
        assert_eq!(by_address["1532:00ab"], "razer:PM2414H26300793");
        // Two units were met on the receivers' connection: what the configuration says of it stays.
        assert!(units.sole().iter().all(|(connection, _)| *connection != "1532:00ab"));
    }

    #[test]
    fn an_address_names_a_device_where_it_is_plugged_in() {
        assert_eq!(address_of(0x1532, 0x00ab, Some(0x0214_4140)), "1532:00ab@02144140");
        // Neither a Dygma keyboard nor a device over Bluetooth is told apart by where it is.
        assert_eq!(address_of(0x35ef, 0x0012, Some(0x0114_0000)), "35ef:0012");
        assert_eq!(address_of(0x068e, 0x00ac, Some(0x1234)), "068e:00ac");
        assert_eq!(split_address("1532:00ab@02144140"), Some(("1532:00ab", Some(0x0214_4140))));
        assert_eq!(split_address("1532:00ab"), Some(("1532:00ab", None)));
        assert_eq!(split_address("razer:PM2414H26300793"), None);
        assert_eq!(split_address("1532:00ab@port"), None);
        assert_eq!(connection("1532:00ab@02144140"), "1532:00ab");
        assert!(names("1532:00ab", "1532:00ab@02144140") && names("1532:00ab@02144140", "1532:00ab@02144140"));
        assert!(!names("1532:00ab@02144300", "1532:00ab@02144140") && !names("1532:00aa", "1532:00ab@02144140"));
    }

    #[test]
    fn only_a_real_serial_number_names_a_unit() {
        assert_eq!(razer_unit("PM2414H26300793").as_deref(), Some("razer:PM2414H26300793"));
        assert_eq!(razer_unit("pm2414h26300793").as_deref(), Some("razer:PM2414H26300793"));
        assert_eq!(razer_unit(""), None);
        assert_eq!(razer_unit("000000000000"), None);
        assert_eq!(razer_unit("PM24 14"), None);
        assert!(is_connection("1532:00aa") && is_connection("068E:00AC"));
        assert!(gives_serial("1532:00aa") && gives_serial("068e:00ac") && !gives_serial("35ef:0012"));
        assert!(!is_connection("razer:PM2414H26300793") && !is_connection("service:1f"));
    }
}
