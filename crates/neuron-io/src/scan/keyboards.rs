//! Model-level keyboard discovery from the HID enumeration already held by the device thread.
//! Never open the interface, request a report, or use a serial number here.

use std::collections::BTreeMap;

use hidapi::{BusType, HidApi};
use neuron_devices::{defy, razer};

use super::{DeviceKind, DeviceStatus, KeyboardTransport};
use crate::units;

pub(super) fn external(api: &HidApi, only: Option<&str>) -> Vec<DeviceStatus> {
    keyboards(
        api.device_list().map(|d| Collection {
            vendor: d.vendor_id(),
            product: d.product_id(),
            bus: d.bus_type(),
            page: d.usage_page(),
            usage: d.usage(),
            name: d.product_string().unwrap_or_default(),
        }),
        only,
    )
}

#[derive(Clone, Copy)]
struct Collection<'a> {
    vendor: u16,
    product: u16,
    bus: BusType,
    page: u16,
    usage: u16,
    name: &'a str,
}

#[derive(Default)]
struct Model<'a> {
    usb: bool,
    bluetooth: bool,
    pointer: bool,
    keyboard_label: bool,
    excluded: bool,
    keyboard: Option<&'a str>,
}

impl<'a> Model<'a> {
    fn include(&mut self, d: Collection<'a>) {
        // A mouse may advertise a keyboard for its extra buttons. Consider every collection
        // sharing the event address, even when it belongs to another interface.
        let name = d.name.to_ascii_lowercase();
        if ["virtual", "receiver", "dongle", "mouse", "trackpad", "gamepad", "controller"]
            .iter()
            .any(|word| name.contains(word))
        {
            self.excluded = true;
        }
        match (d.page, d.usage) {
            (1, 1 | 2) => self.pointer = true,
            (1, 4 | 5 | 8) | (0x0d, _) => self.excluded = true,
            (1, 6) => {
                match d.bus {
                    BusType::Usb => self.usb = true,
                    BusType::Bluetooth => self.bluetooth = true,
                    _ => self.excluded = true,
                }
                self.keyboard_label |= name.contains("keyboard");
                let candidate = d.name.trim();
                if self.keyboard.is_none_or(|old| old.is_empty() || (!candidate.is_empty() && candidate < old)) {
                    self.keyboard = Some(candidate);
                }
            }
            _ => {}
        }
    }

    fn status(self, vendor_id: u16, product_id: u16) -> Option<DeviceStatus> {
        let name = self.keyboard?;
        // Some programmable keyboards expose mouse keys too. Only accept that combination
        // when the product identifies itself as a keyboard.
        if self.excluded || (self.pointer && !self.keyboard_label) {
            return None;
        }
        let transport = match (self.usb, self.bluetooth) {
            (true, false) => KeyboardTransport::Usb,
            (false, true) => KeyboardTransport::Bluetooth,
            (true, true) => KeyboardTransport::Both,
            _ => return None,
        };
        let id = units::address_of(vendor_id, product_id, None);
        let name: String = name.chars().filter(|c| !c.is_control()).take(80).collect();
        Some(DeviceStatus {
            connection: id.clone(),
            name: if name.is_empty() { format!("Clavier {id}") } else { name },
            id,
            vendor_id,
            product_id,
            kind: Some(DeviceKind::StandardKeyboard),
            keyboard_transport: Some(transport),
            ..Default::default()
        })
    }
}

fn keyboards<'a>(collections: impl Iterator<Item = Collection<'a>>, only: Option<&str>) -> Vec<DeviceStatus> {
    let mut models = BTreeMap::<_, Model>::new();
    for d in collections {
        if matches!(d.vendor, 0 | razer::VENDOR_ID | razer::BLUETOOTH_VENDOR_ID | defy::VENDOR_ID)
            || d.product == 0
            || only.is_some_and(|target| !units::names(target, &units::address_of(d.vendor, d.product, None)))
        {
            continue;
        }
        models.entry((d.vendor, d.product)).or_default().include(d);
    }
    models.into_iter().filter_map(|((vendor, product), model)| model.status(vendor, product)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: Collection<'static> =
        Collection { vendor: 0x1234, product: 0xabcd, bus: BusType::Usb, page: 1, usage: 6, name: "Example 75" };

    #[test]
    fn external_keyboards_use_the_event_address_and_no_vendor_protocol() {
        let bt = Collection { bus: BusType::Bluetooth, product: 2, ..KEY };
        let fixtures = [KEY, bt, KEY, Collection { page: 12, usage: 1, ..KEY }];
        assert_eq!(keyboards(fixtures.into_iter(), None).len(), 2);
        for (id, transport) in [("1234:abcd", KeyboardTransport::Usb), ("1234:0002", KeyboardTransport::Bluetooth)] {
            let rows = keyboards(fixtures.into_iter(), Some(&id.to_uppercase()));
            assert_eq!(rows.len(), 1);
            let d = &rows[0];
            assert_eq!(d.id, id);
            assert_eq!(d.address(), id);
            assert_eq!(d.kind, Some(DeviceKind::StandardKeyboard));
            assert_eq!(d.keyboard_transport, Some(transport));
            assert!(!d.bluetooth && d.serial.is_none() && d.onboard.is_none() && d.location.is_none());
        }
        for other in ["1532:00ab", "1234:abcd@00000001", units::BUILT_IN_KEYBOARD] {
            assert!(keyboards(fixtures.into_iter(), Some(other)).is_empty());
        }
        let rows = keyboards([KEY, Collection { bus: BusType::Bluetooth, ..KEY }].into_iter(), None);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].keyboard_transport, Some(KeyboardTransport::Both));
    }

    #[test]
    fn external_keyboard_names_are_bounded_and_do_not_depend_on_enumeration_order() {
        let unnamed = Collection { name: "", ..KEY };
        let row = |a, b| keyboards([a, b].into_iter(), None).remove(0);
        assert_eq!(row(unnamed, unnamed).name, "Clavier 1234:abcd");
        assert_eq!(row(KEY, unnamed).name, row(unnamed, KEY).name);
        let long = "é".repeat(90);
        let labelled = Collection { name: &long, ..KEY };
        assert_eq!(row(labelled, unnamed).name, "é".repeat(80));
        let broken = Collection { name: " \tA\nB ", ..KEY };
        assert_eq!(row(broken, unnamed).name, "AB");
    }

    #[test]
    fn external_keyboard_evidence_is_independent_of_the_display_name() {
        let keys = Collection { name: "Example Keyboard", ..KEY };
        let pointer = Collection { usage: 2, ..KEY };
        for collections in [[KEY, keys, pointer], [pointer, keys, KEY]] {
            let rows = keyboards(collections.into_iter(), None);
            assert_eq!(rows.len(), 1);
            assert_eq!(rows[0].name, KEY.name);
        }
        let labelled_pointer = Collection { name: "Example Keyboard", ..pointer };
        assert!(keyboards([KEY, labelled_pointer].into_iter(), None).is_empty());
    }

    #[test]
    fn external_keyboards_skip_managed_devices_and_ambiguous_collections() {
        for vendor in [0, razer::VENDOR_ID, razer::BLUETOOTH_VENDOR_ID, defy::VENDOR_ID] {
            assert!(keyboards([Collection { vendor, ..KEY }].into_iter(), None).is_empty());
        }
        for other in [
            Collection { product: 0, ..KEY },
            Collection { bus: BusType::Unknown, ..KEY },
            Collection { bus: BusType::Spi, ..KEY },
            Collection { page: 12, ..KEY },
            Collection { name: "Virtual Keyboard", ..KEY },
            Collection { name: "USB Receiver", ..KEY },
        ] {
            assert!(keyboards([other].into_iter(), None).is_empty());
        }
        for usage in [1, 2, 4, 5, 8] {
            let other = Collection { usage, ..KEY };
            assert!(keyboards([KEY, other].into_iter(), None).is_empty());
            assert!(keyboards([other, KEY].into_iter(), None).is_empty());
        }
        let mouse_keys = Collection { usage: 2, ..KEY };
        let keyboard = Collection { name: "Example Keyboard", ..KEY };
        assert_eq!(keyboards([mouse_keys, keyboard].into_iter(), None).len(), 1);
        let other = Collection { product: 2, ..mouse_keys };
        assert_eq!(keyboards([other, KEY].into_iter(), None).len(), 1);
    }
}
