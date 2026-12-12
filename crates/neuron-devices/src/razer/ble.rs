//! Razer's protocol over Bluetooth Low Energy, where a mouse takes no HID feature reports: a vendor
//! GATT service. A request goes to one characteristic and its reply comes back as notifications on
//! another. OpenSnek (github.com/gh123man/OpenSnek, `docs/protocol/BLE_PROTOCOL.md`) reverse
//! engineered it on the Basilisk V3 Pro and other models. The reads below were checked on the
//! maintainer's Basilisk V3 Pro on 2026-12-11. Its serial number and firmware there are those
//! the USB protocol reads on its cable.

use crate::razer::mapping::RECORD_LEN;

/// The vendor service, next to the HID, Battery and Device Information services.
pub const SERVICE: &str = "52401523-F97C-7F90-0E7F-6C6F4E36DB1C";
/// Where requests are written.
pub const REQUESTS: &str = "52401524-F97C-7F90-0E7F-6C6F4E36DB1C";
/// Where replies are notified, once notifications are on.
pub const REPLIES: &str = "52401525-F97C-7F90-0E7F-6C6F4E36DB1C";

/// The length of a request, and of a reply's first notification on the Basilisk V3 Pro.
pub const HEADER_LEN: usize = 8;

/// A button's record, as the USB protocol holds it (`mapping`).
pub type Record = [u8; RECORD_LEN];

/// What a request reads: its four key bytes.
pub type Key = [u8; 4];

/// Keys checked on the Basilisk V3 Pro: reads, then the writes Neuron relies on.
pub mod keys {
    use super::Key;

    /// The serial number, as ASCII padded with zeros.
    pub const SERIAL: Key = [0x01, 0x83, 0x00, 0x00];
    /// The firmware version: major, minor, then two more bytes.
    pub const FIRMWARE: Key = [0x00, 0x81, 0x00, 0x00];
    /// The battery level, from 0 to 255.
    pub const BATTERY: Key = [0x05, 0x81, 0x00, 0x01];
    /// Whether the mouse charges, on its cable.
    pub const CHARGING: Key = [0x05, 0x85, 0x00, 0x01];
    /// The profiles the mouse holds, one byte each.
    pub const PROFILES: Key = [0x03, 0x80, 0x00, 0x00];
    /// The profile in use.
    pub const ACTIVE_PROFILE: Key = [0x03, 0x82, 0x00, 0x00];
    /// The DPI in use, of profile 0, which mirrors the profile in use: x then y, in little
    /// endian. `0B 84 01 00`, which OpenSnek reads, is profile 1's table, whichever profile is
    /// in use (read on 2026-12-11 with profile 2 in use).
    pub const DPI: Key = [0x0B, 0x81, 0x00, 0x00];
    /// The DPI stages of the profile in use: x, y in little endian, then two bytes, for each.
    pub const DPI_STAGES: Key = [0x0B, 0x82, 0x00, 0x00];
    /// The DPI stage in use, from 1.
    pub const DPI_STAGE: Key = [0x0B, 0x83, 0x00, 0x00];
    /// Puts a profile in use, the profile's number as payload; one the mouse does not hold is
    /// refused (OpenSnek, `docs/protocol/BLE_PROFILE_CRUD_SPEC.md`). Its numbers are those of the
    /// USB protocol: 1 is the default profile, 2 to 5 the others, which the profile button cycles
    /// through. Nothing is written to the mouse's memory.
    pub const SET_ACTIVE_PROFILE: Key = [0x03, 0x02, 0x00, 0x00];

    /// What `button` does in `profile`, on both layers (`decode::button_records`).
    pub fn button(profile: u8, button: u8) -> Key {
        [0x08, 0x84, profile, button]
    }

    /// Sets what `button` does in `profile` on one layer, with the record the USB protocol writes
    /// as payload: `[profile, button, layer, action…]`. It writes to the mouse's memory.
    pub fn set_button(profile: u8, button: u8) -> Key {
        [0x08, 0x04, profile, button]
    }

    // A profile is created in an empty slot in five steps, in this order, as Synapse takes them
    // (OpenSnek, `docs/protocol/BLE_PROFILE_CRUD_SPEC.md`, "createProfile"): `delete_profile`,
    // `prepare_profile` with `00`, `profile_state` until it reads `01`, `apply_profile` with `00`,
    // then `add_profile`. Its metadata follows (`set_profile_metadata`). Each writes to the
    // mouse's memory.

    /// Takes `profile` out of the profiles the mouse holds and cycles through. Its settings stay
    /// readable, and a profile created there later may start from them.
    pub fn delete_profile(profile: u8) -> Key {
        [0x03, 0x06, profile, 0x00]
    }

    pub fn prepare_profile(profile: u8) -> Key {
        [0x08, 0x05, profile, 0x00]
    }

    /// `01` once the slot is ready.
    pub fn profile_state(profile: u8) -> Key {
        [0x01, 0x8C, profile, 0x00]
    }

    pub fn apply_profile(profile: u8) -> Key {
        [0x08, 0x07, profile, 0x00]
    }

    /// Adds `profile` to the profiles the mouse holds.
    pub fn add_profile(profile: u8) -> Key {
        [0x03, 0x05, profile, 0x00]
    }

    /// Writes a piece of the metadata of `profile`, one the mouse holds (`super::metadata_piece`).
    pub fn set_profile_metadata(profile: u8) -> Key {
        [0x03, 0x04, profile, 0x00]
    }

    /// Reads a piece of the metadata of `profile`, asked with `super::metadata_request`.
    pub fn profile_metadata(profile: u8) -> Key {
        [0x03, 0x84, profile, 0x00]
    }
}

/// The length of a profile's metadata, which Synapse lists profiles by: a GUID at 0, a name in
/// ASCII at 0x10, up to 100 bytes, and its owner's hash at 0x74, 64 hexadecimal digits.
pub const METADATA_LEN: usize = 0xFA;
/// The metadata goes in pieces of up to this many bytes, at `METADATA_OFFSETS`.
pub const METADATA_PIECE: usize = 0x4C;
pub const METADATA_OFFSETS: [usize; 4] = [0x00, 0x4C, 0x98, 0xE4];
/// The owner OpenSnek gives a profile when no other profile of the mouse has one Synapse takes:
/// Synapse lists a profile whose owner is not 64 hexadecimal digits as broken.
pub const FALLBACK_OWNER: &str = "31933b5452df5708882d4fb55d0b2905f16d829500fe936c56f98d5cd0241a76";

/// A profile's metadata: `uuid` in the Windows order of a GUID's bytes, `name` in printable ASCII,
/// cut at 100 bytes, and `owner`.
pub fn metadata(uuid: [u8; 16], name: &str, owner: &str) -> [u8; METADATA_LEN] {
    let mut metadata = [0; METADATA_LEN];
    let u = uuid;
    let guid = [u[3], u[2], u[1], u[0], u[5], u[4], u[7], u[6], u[8], u[9], u[10], u[11], u[12], u[13], u[14], u[15]];
    metadata[..16].copy_from_slice(&guid);
    let name: Vec<u8> = name.bytes().filter(|b| (0x20..0x7F).contains(b)).take(0x74 - 0x10).collect();
    metadata[0x10..0x10 + name.len()].copy_from_slice(&name);
    let owner = &owner.as_bytes()[..owner.len().min(64)];
    metadata[0x74..0x74 + owner.len()].copy_from_slice(owner);
    metadata
}

/// The payload that writes the piece of `metadata` at `offset`: the metadata's length and the
/// offset, in little endian, then the piece, padded with zeros to a whole one.
pub fn metadata_piece(offset: usize, metadata: &[u8; METADATA_LEN]) -> Vec<u8> {
    let mut payload = [METADATA_LEN as u16, offset as u16].map(u16::to_le_bytes).concat();
    payload.extend_from_slice(&metadata[offset.min(METADATA_LEN)..(offset + METADATA_PIECE).min(METADATA_LEN)]);
    payload.resize(4 + METADATA_PIECE, 0);
    payload
}

/// The payload that asks for the piece of a profile's metadata at `offset`: the offset and the
/// length, in little endian.
pub fn metadata_request(offset: usize) -> [u8; 4] {
    let len = METADATA_PIECE.min(METADATA_LEN.saturating_sub(offset));
    let [a, b] = (offset as u16).to_le_bytes();
    let [c, d] = (len as u16).to_le_bytes();
    [a, b, c, d]
}

/// The header of a request for `key`, numbered `id`, whose payload of `len` bytes follows in
/// pieces of up to 20 bytes. The reply carries `id` back. The mouse also sends a notification of
/// its own when the connection starts (`01 00 … 03`), so ids start above it.
pub fn request(id: u8, key: Key, len: u8) -> [u8; HEADER_LEN] {
    [id, len, 0, 0, key[0], key[1], key[2], key[3]]
}

/// The status a reply's header ends with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Ok,
    /// Refused, as for a profile the mouse does not hold.
    Rejected,
    /// A key or an argument the mouse does not take.
    Unsupported,
    Other(u8),
}

impl Status {
    fn from_byte(byte: u8) -> Status {
        match byte {
            0x02 => Status::Ok,
            0x03 => Status::Rejected,
            0x05 => Status::Unsupported,
            other => Status::Other(other),
        }
    }
}

/// Gathers the notifications that answer request `id`: a header with the payload's length and the
/// status, then the payload, in pieces of up to 20 bytes.
#[derive(Debug)]
pub struct Reply {
    id: u8,
    /// The payload's length, once the header came.
    len: Option<usize>,
    payload: Vec<u8>,
}

impl Reply {
    pub fn new(id: u8) -> Reply {
        Reply { id, len: None, payload: Vec::new() }
    }

    /// Takes one notification. Returns the payload once it is complete, or the status that refused
    /// the request. Notifications before the header that are not ours are ignored.
    pub fn take(&mut self, notification: &[u8]) -> Option<Result<Vec<u8>, Status>> {
        match self.len {
            None => {
                if notification.len() < HEADER_LEN || notification[0] != self.id {
                    return None;
                }
                let status = Status::from_byte(notification[HEADER_LEN - 1]);
                if status != Status::Ok {
                    return Some(Err(status));
                }
                self.len = Some(usize::from(notification[1]));
            }
            Some(_) => self.payload.extend_from_slice(notification),
        }
        let len = self.len?;
        (self.payload.len() >= len).then(|| Ok(self.payload[..len].to_vec()))
    }
}

/// Decoders for the payloads of `keys`.
pub mod decode {
    use super::Record;

    /// The piece of metadata a reply to `metadata_request(offset)` holds, after the offset it
    /// repeats: none for another offset.
    pub fn metadata_piece(payload: &[u8], offset: usize) -> Option<&[u8]> {
        let at = u16::from_le_bytes([*payload.first()?, *payload.get(1)?]);
        (usize::from(at) == offset).then(|| &payload[2..])
    }

    /// The owner in a profile's metadata, when Synapse takes it: 64 hexadecimal digits.
    pub fn owner(metadata: &[u8]) -> Option<String> {
        let owner = metadata.get(0x74..0x74 + 64)?;
        owner.iter().all(u8::is_ascii_hexdigit).then(|| String::from_utf8_lossy(owner).to_lowercase())
    }
    /// The text up to the first zero.
    pub fn serial(payload: &[u8]) -> String {
        let end = payload.iter().position(|&b| b == 0).unwrap_or(payload.len());
        String::from_utf8_lossy(&payload[..end]).trim().to_string()
    }

    /// (major, minor), as the USB protocol gives them.
    pub fn firmware(payload: &[u8]) -> Option<(u8, u8)> {
        Some((*payload.first()?, *payload.get(1)?))
    }

    /// The battery level in percent.
    pub fn battery(payload: &[u8]) -> Option<u8> {
        Some((u16::from(*payload.first()?) * 100 / 255) as u8)
    }

    pub fn charging(payload: &[u8]) -> Option<bool> {
        Some(*payload.first()? != 0)
    }

    /// The slot of each profile the mouse holds.
    pub fn profiles(payload: &[u8]) -> Vec<u8> {
        payload.iter().copied().filter(|&slot| slot != 0).collect()
    }

    pub fn active_profile(payload: &[u8]) -> Option<u8> {
        payload.first().copied()
    }

    /// The DPI in use, along x.
    pub fn dpi(payload: &[u8]) -> Option<u16> {
        Some(u16::from_le_bytes([*payload.first()?, *payload.get(1)?]))
    }

    /// The DPI of each stage, along x.
    pub fn dpi_stages(payload: &[u8]) -> Vec<u16> {
        payload.as_chunks::<6>().0.iter().map(|stage| u16::from_le_bytes([stage[0], stage[1]])).collect()
    }

    pub fn dpi_stage(payload: &[u8]) -> Option<u8> {
        payload.first().copied()
    }

    /// The records of a button in `profile`, on the normal layer and on the Hypershift one, as the
    /// USB protocol reads them: `[profile, button, mode, action…]`. The payload holds the button,
    /// the mode byte, then the two layers' 7 action bytes interleaved, the normal layer's first:
    /// read on the maintainer's Basilisk V3 Pro on 2026-12-11, its Hypershift layer set with
    /// Synapse (Ctrl and an arrow on the wheel and the tilts).
    pub fn button_records(profile: u8, payload: &[u8]) -> Option<[Record; 2]> {
        let (&button, &mode) = (payload.first()?, payload.get(1)?);
        let layers = payload.get(2..16)?;
        let mut records = [[0; super::RECORD_LEN]; 2];
        for (layer, record) in records.iter_mut().enumerate() {
            record[..3].copy_from_slice(&[profile, button, mode]);
            for (i, byte) in record[3..].iter_mut().enumerate() {
                *byte = layers[2 * i + layer];
            }
        }
        Some(records)
    }

    /// The vendor and product ids of a PnP ID (Device Information `2A50`): its source, then the
    /// vendor id, the product id and the version, in little endian.
    pub fn pnp_id(payload: &[u8]) -> Option<(u16, u16)> {
        let id = |at: usize| Some(u16::from_le_bytes([*payload.get(at)?, *payload.get(at + 1)?]));
        Some((id(1)?, id(3)?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::razer::mapping::{Action, ButtonRecord};
    use neuron_core::Key;

    fn hex(s: &str) -> Vec<u8> {
        s.split_whitespace().map(|b| u8::from_str_radix(b, 16).unwrap()).collect()
    }

    /// Everything read from the maintainer's Basilisk V3 Pro over Bluetooth on 2026-12-11, its
    /// connection's own notification first.
    #[test]
    fn reads_a_basilisk_v3_pro_over_bluetooth() {
        let read = |id: u8, notifications: &[&str]| {
            let mut reply = Reply::new(id);
            let mut done = None;
            for notification in notifications {
                assert!(done.is_none(), "a notification after the reply was complete");
                done = reply.take(&hex(notification));
            }
            done.expect("a complete reply").expect("status ok")
        };
        assert_eq!(request(0x30, keys::SERIAL, 0), [0x30, 0, 0, 0, 0x01, 0x83, 0, 0]);
        assert_eq!(request(0x37, keys::SET_ACTIVE_PROFILE, 1), [0x37, 1, 0, 0, 0x03, 0x02, 0, 0]);
        let serial = read(
            0x30,
            &[
                "01 00 00 00 00 00 00 03",
                "30 16 00 00 00 00 00 02",
                "50 4d 32 34 31 34 48 32 36 33 30 30 37 39 33 00 00 00 00 00",
                "00 00",
            ],
        );
        assert_eq!(decode::serial(&serial), "PM2414H26300793");
        let firmware = read(0x31, &["31 04 00 00 00 00 00 02", "02 01 01 00"]);
        assert_eq!(decode::firmware(&firmware), Some((2, 1)));
        assert_eq!(decode::battery(&read(0x32, &["32 01 00 00 00 00 00 02", "ff"])), Some(100));
        assert_eq!(decode::charging(&read(0x33, &["33 01 00 00 00 00 00 02", "00"])), Some(false));
        assert_eq!(decode::profiles(&read(0x34, &["34 02 00 00 00 00 00 02", "01 02"])), [1, 2]);
        assert_eq!(decode::active_profile(&read(0x35, &["35 01 00 00 00 00 00 02", "02"])), Some(2));
        // Read in a later session, with profile 2 in use at its third stage.
        assert_eq!(decode::dpi(&read(0x32, &["32 06 00 00 00 00 00 02", "40 06 40 06 00 00"])), Some(1600));
        let stages = read(
            0x33,
            &[
                "33 1e 00 00 00 00 00 02",
                "90 01 90 01 00 00 20 03 20 03 00 00 40 06 40 06 00 00 80 0c",
                "80 0c 00 00 00 19 00 19 00 00",
            ],
        );
        assert_eq!(decode::dpi_stages(&stages), [400, 800, 1600, 3200, 6400]);
        assert_eq!(decode::dpi_stage(&read(0x34, &["34 01 00 00 00 00 00 02", "03"])), Some(3));
        // Buttons of profile 2: the wheel, a click there and Ctrl+↑ under Hypershift; the left tilt,
        // a sideways scroll and Ctrl+←; the DPI button, mute and the next track.
        let layers = |payload: &str| {
            decode::button_records(2, &hex(payload)).map(|records| records.map(|r| ButtonRecord::from_bytes(&r).action))
        };
        let up = Key::from_name("up").unwrap();
        let ctrl = |key| Action::Key { modifiers: 0x01, key };
        assert_eq!(
            layers("03 01 01 02 01 02 03 01 00 52 00 00 00 00 00 00"),
            Some([Action::MouseButton { button: 3 }, ctrl(up)])
        );
        let [tilt, shifted] = layers("34 01 0e 02 01 02 68 01 00 50 14 00 00 00 00 00").unwrap();
        assert_eq!((tilt.describe(), shifted), ("scroll_left".into(), ctrl(Key::from_name("left").unwrap())));
        let [dpi, shifted] = layers("60 01 0a 0a 02 02 00 00 e2 b5 00 00 00 00 00 00").unwrap();
        assert_eq!((dpi.describe(), shifted.describe()), ("mute".into(), "next_track".into()));
        assert_eq!(decode::button_records(2, &hex("03 01 01 02")), None, "a short payload");
        assert_eq!(keys::button(2, 0x60), [0x08, 0x84, 2, 0x60]);
        // Its PnP ID, from Device Information.
        assert_eq!(decode::pnp_id(&hex("02 8e 06 ac 00 01 00")), Some((0x068e, 0x00ac)));
    }

    #[test]
    fn a_profile_s_metadata_goes_in_four_pieces() {
        let uuid = core::array::from_fn(|i| i as u8);
        let metadata = metadata(uuid, "Profile 2\u{e9}", FALLBACK_OWNER);
        assert_eq!(metadata[..4], [3, 2, 1, 0], "the GUID's first field in little endian");
        assert_eq!(&metadata[0x10..0x1A], b"Profile 2\0", "printable ASCII only");
        assert_eq!(decode::owner(&metadata), Some(FALLBACK_OWNER.to_string()));
        let pieces = METADATA_OFFSETS.map(|offset| metadata_piece(offset, &metadata));
        assert!(pieces.iter().all(|piece| piece.len() == 80));
        assert_eq!(pieces[0][..4], [0xFA, 0x00, 0x00, 0x00]);
        assert_eq!(pieces[3][..4], [0xFA, 0x00, 0xE4, 0x00]);
        assert_eq!(pieces[3][4 + 22..], [0; 54], "the last piece padded");
        assert_eq!(metadata_request(0xE4), [0xE4, 0x00, 22, 0x00]);
        // A reply repeats the offset, then the piece.
        let reply = [&[0x98, 0x00][..], &metadata[0x98..0xE4]].concat();
        assert_eq!(decode::metadata_piece(&reply, 0x98), Some(&metadata[0x98..0xE4]));
        assert_eq!(decode::metadata_piece(&reply, 0x4C), None);
        assert_eq!(decode::owner(&[0; METADATA_LEN]), None, "no owner Synapse takes");
    }

    #[test]
    fn a_refused_request_ends_at_its_header() {
        let mut reply = Reply::new(0x40);
        assert_eq!(reply.take(&hex("40 00 00 00 00 00 00 03")), Some(Err(Status::Rejected)));
        let mut reply = Reply::new(0x41);
        assert_eq!(reply.take(&hex("41 00 00 00 00 00 00 05")), Some(Err(Status::Unsupported)));
        // A reply with no payload is complete at its header.
        let mut reply = Reply::new(0x42);
        assert_eq!(reply.take(&hex("42 00 00 00 00 00 00 02")), Some(Ok(Vec::new())));
    }
}
