//! Which physical unit each connected device is.
//!
//! A device is reached by its connection, `vendor:product` in hex (`1532:00aa`): Neuron reads its
//! model from it, and events, `hidutil` and hidapi name the device by it. The same mouse has another
//! connection on its cable, on its receiver and over Bluetooth, and two identical mice on the same
//! kind of connection share one. A Razer device gives its serial number on each of them, which names
//! the unit (`razer:PM2414H26300793`): profiles and settings name the unit, so that a mouse keeps
//! them whatever it is connected by, and each of two identical mice has its own. A device whose
//! serial number Neuron does not read keeps its connection for a name.

use std::collections::BTreeMap;

use neuron_devices::razer;
use serde::{Deserialize, Serialize};

use crate::scan::DeviceStatus;

/// Whether `id` names a connection, `vendor:product` in hex (`1532:00aa`), rather than a unit.
pub fn is_connection(id: &str) -> bool {
    id.split_once(':').is_some_and(|(vendor, product)| {
        [vendor, product].iter().all(|part| part.len() == 4 && part.chars().all(|c| c.is_ascii_hexdigit()))
    })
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

    /// Notes that `unit` is on `connection` now. Returns whether that is news: a unit seen again
    /// where it was last seen, on a connection it was the last one on, changes nothing.
    pub fn met(&mut self, unit: &str, connection: &str) -> bool {
        if self.on(connection) == Some(unit) && self.connection_of(unit) == Some(connection) {
            return false;
        }
        self.0.retain(|met| !(met.unit == unit && met.connection == connection));
        self.0.insert(0, Met { unit: unit.to_string(), connection: connection.to_string() });
        true
    }

    /// The unit last met on `connection`.
    pub fn on(&self, connection: &str) -> Option<&str> {
        self.0.iter().find(|met| met.connection == connection).map(|met| met.unit.as_str())
    }

    /// The connection `unit` was last seen on.
    pub fn connection_of(&self, unit: &str) -> Option<&str> {
        self.0.iter().find(|met| met.unit == unit).map(|met| met.connection.as_str())
    }

    /// The unit last met on each connection: the one its events are taken for.
    pub fn by_connection(&self) -> BTreeMap<String, String> {
        let mut units = BTreeMap::new();
        for met in self.0.iter().rev() {
            units.insert(met.connection.clone(), met.unit.clone());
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
/// names, else the one last met on its connection, as for a wireless mouse asleep, else its
/// connection. Notes in `units` where each unit read is. A unit may come out on two connections:
/// `once_each` lists it once.
pub fn identify(statuses: Vec<DeviceStatus>, units: &mut Units) -> Vec<DeviceStatus> {
    let mut named: Vec<DeviceStatus> = Vec::with_capacity(statuses.len());
    for mut status in statuses {
        if is_connection(&status.connection) {
            if let Some(unit) = status.serial.as_deref().and_then(razer_unit) {
                units.met(&unit, &status.connection);
                status.id = unit;
            } else if let Some(unit) = units.on(&status.connection) {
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
        assert_eq!(units.on("1532:00aa"), Some("razer:PM2414H26300793"));
        assert_eq!(units.by_connection()["1532:00aa"], "razer:PM2414H26300793");
        // The first one was last seen on the cable; its receiver is still taken for it.
        assert_eq!(units.on("1532:00ab"), Some("razer:PM2524H29500804"));
        assert_eq!(units.by_connection()["1532:00ab"], "razer:PM2524H29500804");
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
        assert!(units.met("razer:A1B2", "1532:00ab"));
        assert!(units.met("razer:C3D4", "1532:00aa"));
        assert!(!units.met("razer:A1B2", "1532:00ab"));
        assert!(!units.met("razer:C3D4", "1532:00aa"));
        assert!(units.met("razer:A1B2", "1532:00aa"));
        assert_eq!(units.on("1532:00aa"), Some("razer:A1B2"));
        assert!(units.met("razer:C3D4", "1532:00aa"));
        assert!(!units.met("razer:C3D4", "1532:00aa"));
        assert_eq!(units.iter().count(), 3);
        // The receiver only ever had one unit; the cable had both.
        assert_eq!(units.sole(), [("1532:00ab", "razer:A1B2")]);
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
