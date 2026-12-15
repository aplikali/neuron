//! Razer "analog" input report #11 (0x0B), sent by the Tartarus V2 Pro on its composite keyboard
//! interface. Motion can arrive here while XInput carries only the stick click.
//!
//! Payload: triples `(element id, value high byte, value low byte)` with a big-endian i16 value,
//! terminated by a zero element id. Absent elements are at rest (0). Stick axes are 0xFB (X) and
//! 0xFC (Y), in the same orientation as XInput RX/RY.

use std::collections::BTreeMap;

pub const REPORT_ID: u8 = 0x0B;
pub const STICK_X: u8 = 0xFB;
pub const STICK_Y: u8 = 0xFC;

/// `bytes` may start with the report id (as HID APIs usually deliver it) or with the payload.
pub fn parse(bytes: &[u8]) -> BTreeMap<u8, i16> {
    let payload = bytes.strip_prefix(&[REPORT_ID]).unwrap_or(bytes);
    payload
        .as_chunks::<3>()
        .0
        .iter()
        .take_while(|[id, ..]| *id != 0)
        .map(|&[id, hi, lo]| (id, i16::from_be_bytes([hi, lo])))
        .collect()
}

/// Stick position (x, y) from a parsed report.
pub fn stick(elements: &BTreeMap<u8, i16>) -> (i16, i16) {
    (elements.get(&STICK_X).copied().unwrap_or(0), elements.get(&STICK_Y).copied().unwrap_or(0))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Samples captured from the real Tartarus V2 Pro.
    #[test]
    fn parses_stick_triples() {
        let r = parse(&[0x0b, 0xfb, 0xf8, 0xb3, 0xfc, 0x05, 0x31, 0, 0, 0]);
        assert_eq!(r, BTreeMap::from([(0xfb, -1869), (0xfc, 1329)]));
        assert_eq!(stick(&r), (-1869, 1329));
    }

    #[test]
    fn order_does_not_matter_and_saturates() {
        let r = parse(&[0x0b, 0xfc, 0x17, 0x06, 0xfb, 0x7f, 0xff, 0]);
        assert_eq!(r, BTreeMap::from([(0xfc, 5894), (0xfb, 32767)]));
        assert_eq!(parse(&[0x0b, 0xfb, 0x80, 0x00]), BTreeMap::from([(0xfb, -32768)]));
    }

    #[test]
    fn empty_payload_means_rest() {
        let mut idle = vec![0x0b];
        idle.extend([0u8; 47]);
        assert!(parse(&idle).is_empty());
        assert_eq!(stick(&parse(&idle)), (0, 0));
        assert!(parse(&[0x0b, 0xfb, 0x01]).is_empty(), "truncated triple ignored");
    }
}
