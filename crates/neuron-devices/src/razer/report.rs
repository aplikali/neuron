//! The 90-byte Razer control report.
//!
//! | offset | meaning                                                    |
//! |--------|------------------------------------------------------------|
//! | 0      | status (0 in requests)                                     |
//! | 1      | transaction id (0x1F on current devices)                   |
//! | 2–3    | remaining packets (0)                                      |
//! | 4      | protocol type (0)                                          |
//! | 5      | data size                                                  |
//! | 6      | command class                                              |
//! | 7      | command id (bit 7 set = read)                              |
//! | 8–87   | arguments                                                  |
//! | 88     | checksum: XOR of bytes 2…87                                |
//! | 89     | reserved (0)                                               |

pub const REPORT_LEN: usize = 90;
pub const ARGS_LEN: usize = 80;
/// Transaction id answered by the Basilisk V3 Pro, Naga V3 Pro and Tartarus V2 Pro.
pub const TRANSACTION_ID: u8 = 0x1F;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    /// The device has not processed the request yet.
    New,
    Busy,
    Ok,
    Failed,
    /// Seen when a wireless mouse is asleep or out of reach: wake it and resend.
    Timeout,
    Unsupported,
    Other(u8),
}

impl From<u8> for Status {
    fn from(byte: u8) -> Self {
        match byte {
            0x00 => Status::New,
            0x01 => Status::Busy,
            0x02 => Status::Ok,
            0x03 => Status::Failed,
            0x04 => Status::Timeout,
            0x05 => Status::Unsupported,
            other => Status::Other(other),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Command {
    pub class: u8,
    pub id: u8,
    pub size: u8,
    pub args: Vec<u8>,
}

impl Command {
    pub fn new(class: u8, id: u8, size: u8, args: &[u8]) -> Self {
        assert!(args.len() <= ARGS_LEN, "at most {ARGS_LEN} argument bytes");
        Self { class, id, size, args: args.to_vec() }
    }

    pub fn is_read(&self) -> bool {
        self.id & 0x80 != 0
    }

    pub fn to_report(&self, transaction_id: u8) -> [u8; REPORT_LEN] {
        let mut r = [0u8; REPORT_LEN];
        r[1] = transaction_id;
        r[5] = self.size;
        r[6] = self.class;
        r[7] = self.id;
        r[8..8 + self.args.len()].copy_from_slice(&self.args);
        r[88] = checksum(&r);
        r
    }
}

pub fn checksum(report: &[u8; REPORT_LEN]) -> u8 {
    report[2..88].iter().fold(0, |acc, b| acc ^ b)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reply {
    pub status: Status,
    pub transaction_id: u8,
    pub class: u8,
    pub id: u8,
    pub size: u8,
    pub args: [u8; ARGS_LEN],
}

impl Reply {
    pub fn parse(report: &[u8]) -> Option<Reply> {
        let report: &[u8; REPORT_LEN] = report.get(..REPORT_LEN)?.try_into().ok()?;
        if checksum(report) != report[88] {
            return None;
        }
        Some(Reply {
            status: Status::from(report[0]),
            transaction_id: report[1],
            class: report[6],
            id: report[7],
            size: report[5],
            args: report[8..88].try_into().ok()?,
        })
    }

    /// Exclude report padding. A missing setting is different from a zero setting.
    pub fn payload(&self) -> Option<&[u8]> {
        self.args.get(..usize::from(self.size))
    }

    /// Devices sometimes answer one command late: only accept the reply to *this* command.
    pub fn answers(&self, command: &Command) -> bool {
        self.class == command.class && self.id == command.id
    }
}

/// Commands verified on the user's devices, the profile ones as rz3 documents them for the Basilisk
/// V3 Pro 35K (github.com/cemozkeser/rz3, docs/PROTOCOL.md) and read on the Naga and Basilisk V3
/// Pro. Reads, plus the writes Neuron relies on.
pub mod commands {
    use super::Command;

    pub const VARSTORE: u8 = 0x01;
    /// Profile 0, the volatile copy of the profile in use: what is written there takes effect at
    /// once and lasts until the device switches profile (rz3's PROTOCOL.md).
    pub const LIVE: u8 = 0x00;

    pub fn firmware() -> Command {
        Command::new(0x00, 0x81, 0x02, &[])
    }
    pub fn serial() -> Command {
        Command::new(0x00, 0x82, 0x16, &[])
    }
    pub fn device_mode() -> Command {
        Command::new(0x00, 0x84, 0x02, &[])
    }
    /// 0x00 = normal, 0x03 = driver mode (extra buttons reported to the host).
    pub fn set_device_mode(mode: u8) -> Command {
        Command::new(0x00, 0x04, 0x02, &[mode, 0x00])
    }
    pub fn polling_rate() -> Command {
        Command::new(0x00, 0x85, 0x01, &[])
    }
    /// Standard 00/05, as in OpenRazer's razer_chroma_misc_set_polling_rate.
    /// The separate HyperPolling protocol uses different codes.
    pub fn set_polling_rate(hz: u16) -> Option<Command> {
        let code = match hz {
            1000 => 1,
            500 => 2,
            125 => 8,
            _ => return None,
        };
        Some(Command::new(0, 5, 1, &[code]))
    }
    pub fn dpi() -> Command {
        Command::new(0x04, 0x85, 0x07, &[LIVE])
    }
    /// Sets current sensitivity (OpenRazer uses profile 0). The stage table has a separate command.
    pub fn set_dpi(profile: u8, x: u16, y: u16) -> Command {
        let ([x1, x2], [y1, y2]) = (x.to_be_bytes(), y.to_be_bytes());
        Command::new(0x04, 0x05, 0x07, &[profile, x1, x2, y1, y2, 0x00, 0x00])
    }
    /// The DPI stages of `profile`: `[profile, active stage, count, 7 bytes per stage…]`.
    pub fn dpi_stages(profile: u8) -> Command {
        Command::new(0x04, 0x86, 0x26, &[profile])
    }
    /// Sets the DPI stages of a profile, in the layout `dpi_stages` reads, the profile first.
    pub fn set_dpi_stages(table: &[u8]) -> Command {
        Command::new(0x04, 0x06, 0x26, table)
    }
    pub fn battery() -> Command {
        Command::new(0x07, 0x80, 0x02, &[])
    }
    pub fn charging() -> Command {
        Command::new(0x07, 0x84, 0x02, &[])
    }
    /// Basilisk V3 Pro only (the Naga answers "unsupported").
    pub fn scroll_mode() -> Command {
        Command::new(0x02, 0x94, 0x02, &[VARSTORE])
    }
    /// The onboard profile in use, by slot.
    pub fn active_profile() -> Command {
        Command::new(0x05, 0x84, 0x01, &[])
    }
    /// The profiles the device holds: how many slots it has, then the slot of each profile.
    pub fn profiles() -> Command {
        Command::new(0x05, 0x81, 0x50, &[])
    }
    pub fn set_active_profile(slot: u8) -> Command {
        Command::new(0x05, 0x04, 0x01, &[slot])
    }
    /// Creates a profile in an empty slot, with the device's default settings.
    pub fn create_profile(slot: u8) -> Command {
        Command::new(0x05, 0x02, 0x01, &[slot])
    }
    pub fn delete_profile(slot: u8) -> Command {
        Command::new(0x05, 0x03, 0x01, &[slot])
    }
    /// The mapping of `button` in `profile`, on the normal layer.
    pub fn button_mapping(profile: u8, button: u8) -> Command {
        button_mapping_on(profile, button, false)
    }
    /// The mapping of `button` in `profile`, on the Hypershift layer or the normal one.
    pub fn button_mapping_on(profile: u8, button: u8, hypershift: bool) -> Command {
        Command::new(0x02, 0x8C, 0x0A, &[profile, button, u8::from(hypershift)])
    }
    /// Writes a mapping record. A button set to nothing (action type 0) takes the record's first
    /// three bytes only, as rz3 writes it.
    pub fn set_button_mapping(record: &[u8; 10]) -> Command {
        if record[3] == 0x00 {
            return Command::new(0x02, 0x0C, 0x03, &record[..3]);
        }
        Command::new(0x02, 0x0C, 0x0A, record)
    }
    /// The buttons the device can map: how many, then the number of each (rz3's PROTOCOL.md,
    /// section 6; the Tartarus V2 Pro answers "unsupported").
    pub fn buttons() -> Command {
        Command::new(0x02, 0x84, 0x50, &[])
    }
    /// Get Mouse Side Pad Connection Status. The button inventory always
    /// includes all three sets of slots, even with no plate attached.
    pub fn naga_plate() -> Command {
        Command::new(0x00, 0xB9, 0x01, &[])
    }
    /// What `key` does in `profile` on a keypad (the Tartarus V2 Pro, read 2026-12-10), on the
    /// Hypershift layer or the normal one: a record as a mouse's `button_mapping_on` gives it,
    /// `[profile, key, layer, type, size, data…]`. Keys are numbered by the position of their
    /// factory key on a full keyboard (1 for the key left of 1, 0x3D for the space bar).
    pub fn key_mapping(profile: u8, key: u8, hypershift: bool) -> Command {
        Command::new(0x02, 0x8D, 0x50, &[profile, key, u8::from(hypershift)])
    }
    /// The same for an analog key, with its actuation and release points after the layer:
    /// `[profile, key, layer, actuation, release, type, size, data…]`. A key without them answers
    /// "failed".
    pub fn analog_key_mapping(profile: u8, key: u8, hypershift: bool) -> Command {
        Command::new(0x02, 0x92, 0x50, &[profile, key, u8::from(hypershift)])
    }
    /// Writes a key's record, as `key_mapping` reads it.
    pub fn set_key_mapping(record: &[u8; 10]) -> Command {
        let size = if record[3] == 0x00 { 0 } else { usize::from(record[4]).min(5) };
        Command::new(0x02, 0x0D, 0x50, &[&record[..4], &[size as u8], &record[5..5 + size]].concat())
    }
    /// Writes an analog key's record, with its actuation and release `points`, as
    /// `analog_key_mapping` reads it.
    pub fn set_analog_key_mapping(record: &[u8; 10], points: [u8; 2]) -> Command {
        let size = if record[3] == 0x00 { 0 } else { usize::from(record[4]).min(5) };
        let args = [&record[..3], &points, &record[3..4], &[size as u8], &record[5..5 + size]].concat();
        Command::new(0x02, 0x12, 0x50, &args)
    }
}

/// Decoders for the replies of `commands`.
pub mod decode {
    use super::Reply;

    /// Fitted Naga V3 Pro plate in buttons. Only a confirmed zero means
    /// detached. Code 2 is a seven-button plate on a different model.
    pub fn naga_plate_buttons(r: &Reply) -> Option<u8> {
        if r.status != super::Status::Ok || !r.answers(&super::commands::naga_plate()) {
            return None;
        }
        match r.payload()? {
            [0] => Some(0),
            [1] => Some(2),
            [3] => Some(12),
            [4] => Some(6),
            _ => None,
        }
    }

    pub fn firmware(r: &Reply) -> (u8, u8) {
        (r.args[0], r.args[1])
    }
    /// The serial number, ASCII padded with zeros (`PM2414H26300793`), the same one the device
    /// gives over its cable, its receiver and Bluetooth.
    pub fn serial(r: &Reply) -> String {
        // The 0x16 bytes `commands::serial` asks for.
        let args = &r.args[..0x16];
        let end = args.iter().position(|&b| b == 0).unwrap_or(args.len());
        String::from_utf8_lossy(&args[..end]).trim().to_string()
    }
    pub fn dpi(r: &Reply) -> (u16, u16) {
        (u16::from_be_bytes([r.args[1], r.args[2]]), u16::from_be_bytes([r.args[3], r.args[4]]))
    }
    /// Battery level in percent.
    pub fn battery(r: &Reply) -> u8 {
        (u16::from(r.args[1]) * 100 / 255) as u8
    }
    pub fn charging(r: &Reply) -> bool {
        r.args[1] == 1
    }
    pub fn active_profile(r: &Reply) -> u8 {
        r.args[0]
    }
    /// The number of each button the device can map, in its order.
    pub fn buttons(r: &Reply) -> Vec<u8> {
        r.args[1..=usize::from(r.args[0]).min(r.args.len() - 1)].to_vec()
    }
    /// (slots, the slot of each profile the device holds).
    pub fn profiles(r: &Reply) -> (u8, Vec<u8>) {
        let slots = r.args[0];
        let held = r.args[1..=usize::from(slots).min(r.args.len() - 1)].iter().copied().filter(|&slot| slot != 0);
        (slots, held.collect())
    }
    pub fn polling_rate_hz(r: &Reply) -> Option<u16> {
        let &[code] = r.payload()? else { return None };
        match code {
            0x01 => Some(1000),
            0x02 => Some(500),
            0x08 => Some(125),
            _ => None,
        }
    }
    /// One seven-byte stage holds its index, big-endian X and Y, then two reserved bytes.
    /// See OpenRazer's razer_chroma_misc_set_dpi_stages in driver/razerchromacommon.c.
    fn stage_axes(r: &Reply) -> impl Iterator<Item = (u16, u16)> + '_ {
        r.args[3..]
            .as_chunks::<7>()
            .0
            .iter()
            .take(usize::from(r.args[2].min(5)))
            .map(|stage| (u16::from_be_bytes([stage[1], stage[2]]), u16::from_be_bytes([stage[3], stage[4]])))
    }

    /// (active stage 1-based, DPI of each stage along X).
    pub fn dpi_stages(r: &Reply) -> (u8, Vec<u16>) {
        (r.args[1], stage_axes(r).map(|(x, _)| x).collect())
    }

    /// Only pair Y with the existing X list for a complete live table.
    /// Exclude stored profile replies and zero-filled or missing axes.
    pub fn live_stage_y(r: &Reply) -> Option<Vec<u16>> {
        crate::razer::presets::live_table(r.payload()?)?;
        Some(stage_axes(r).map(|(_, y)| y).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(s: &str) -> Vec<u8> {
        s.split_whitespace().map(|b| u8::from_str_radix(b, 16).unwrap()).collect()
    }

    fn padded(prefix: &str) -> [u8; REPORT_LEN] {
        let mut r = [0u8; REPORT_LEN];
        let bytes = hex(prefix);
        r[..bytes.len()].copy_from_slice(&bytes);
        r[88] = checksum(&r);
        r
    }

    #[test]
    fn standard_polling_rate_uses_only_known_single_byte_values() {
        // Both USB receivers returned 01 initially and 02 at 500 Hz on 2026-12-18.
        let mut reply = Reply::parse(&padded("02 1f 00 00 00 01 00 85 01")).unwrap();
        for (rate, code) in [(1000, 1), (500, 2), (125, 8)] {
            reply.args[0] = code;
            assert_eq!(decode::polling_rate_hz(&reply), Some(rate));
            assert_eq!(commands::set_polling_rate(rate), Some(Command::new(0, 5, 1, &[code])));
        }
        for rate in [0, 250, 2000, 4000, 8000] {
            assert!(commands::set_polling_rate(rate).is_none());
        }
        reply.args[0] = 4;
        assert_eq!(decode::polling_rate_hz(&reply), None);
        reply.args[0] = 1;
        for size in [0, 2, 81] {
            reply.size = size;
            assert_eq!(decode::polling_rate_hz(&reply), None);
        }
    }

    #[test]
    fn naga_plate_reads_one_status_byte_and_distinguishes_detached_from_unknown() {
        let request = commands::naga_plate();
        assert_eq!(request, Command::new(0, 0xb9, 1, &[]));
        assert!(request.is_read());
        let mut r = Reply::parse(&padded("02 1f 00 00 00 01 00 b9 04")).unwrap();
        for (code, buttons) in [(4, Some(6)), (3, Some(12)), (1, Some(2)), (0, Some(0)), (2, None), (0xff, None)] {
            r.args[0] = code;
            assert_eq!(decode::naga_plate_buttons(&r), buttons);
        }
        r.args[0] = 0;
        for size in [0, 2, 81] {
            r.size = size;
            assert_eq!(decode::naga_plate_buttons(&r), None);
        }
        r.size = 1;
        r.status = Status::Timeout;
        assert_eq!(decode::naga_plate_buttons(&r), None);
        r.status = Status::Ok;
        r.class = 2;
        assert_eq!(decode::naga_plate_buttons(&r), None);
    }

    /// The Basilisk's buttons, read on 2026-12-10.
    #[test]
    fn decodes_the_buttons_a_device_maps() {
        let reply = Reply::parse(&padded("02 1f 00 00 00 50 02 84 0d 01 02 03 04 05 34 35 60 0e 0f 6a 09 0a")).unwrap();
        assert_eq!(decode::buttons(&reply), [1, 2, 3, 4, 5, 0x34, 0x35, 0x60, 0x0E, 0x0F, 0x6A, 9, 10]);
        let off = commands::set_button_mapping(&[5, 0x60, 1, 0, 1, 0, 0, 0, 0, 0]).to_report(TRANSACTION_ID);
        assert_eq!(&off[5..12], hex("03 02 0c 05 60 01 00").as_slice(), "three bytes for a button set to nothing");
    }

    /// The Tartarus V2 Pro's serial, read on 2026-12-12.
    #[test]
    fn decodes_a_serial_number() {
        let reply =
            Reply::parse(&padded("02 1f 00 00 00 16 00 82 50 4d 32 36 33 34 47 30 32 36 30 30 32 30 38")).unwrap();
        assert_eq!(decode::serial(&reply), "PM2634G02600208");
    }

    /// The writes that set the Tartarus V2 Pro's keys on 2026-12-10, read back as written: key 2
    /// (`1`) to F13 with its points (`7f 79`), and record 0xDB (no points) to L.
    #[test]
    fn writes_a_keypad_s_keys() {
        let args = |command: Command| command.to_report(TRANSACTION_ID)[5..20].to_vec();
        let f13 = [4, 0x02, 0, 0x02, 0x02, 0x00, 0x68, 0, 0, 0];
        assert_eq!(
            args(commands::set_analog_key_mapping(&f13, [0x7f, 0x79])),
            hex("50 02 12 04 02 00 7f 79 02 02 00 68 00 00 00")
        );
        let l = [4, 0xDB, 0, 0x02, 0x02, 0x00, 0x0F, 0, 0, 0];
        assert_eq!(args(commands::set_key_mapping(&l)), hex("50 02 0d 04 db 00 02 02 00 0f 00 00 00 00 00"));
        let off = [4, 0xDB, 0, 0x00, 0x01, 0, 0, 0, 0, 0];
        assert_eq!(args(commands::set_key_mapping(&off)), hex("50 02 0d 04 db 00 00 00 00 00 00 00 00 00 00"));
        assert!(commands::key_mapping(1, 1, true).is_read() && commands::analog_key_mapping(1, 1, false).is_read());
    }

    /// Replies read on 2026-12-07: the Basilisk holds profiles 1 and 3, the Naga profile 1.
    #[test]
    fn decodes_the_profiles_a_device_holds() {
        let reply = |prefix: &str| Reply::parse(&padded(&format!("02 1f 00 00 00 50 05 81 {prefix}"))).unwrap();
        assert_eq!(decode::profiles(&reply("05 01 03")), (5, vec![1, 3]));
        assert_eq!(decode::profiles(&reply("05 01")), (5, vec![1]));
    }

    #[test]
    fn request_layout_and_checksum() {
        let r = commands::button_mapping(0x01, 0x6A).to_report(TRANSACTION_ID);
        assert_eq!(&r[..11], hex("00 1f 00 00 00 0a 02 8c 01 6a 00").as_slice());
        assert_eq!(r[88], 0x0a ^ 0x02 ^ 0x8c ^ 0x01 ^ 0x6a);
        assert!(commands::button_mapping(1, 1).is_read());
        assert!(!commands::set_device_mode(3).is_read());
    }

    /// Real reply from the Naga V3 Pro (button 0x6A, factory scroll-mode toggle), checksum 0xfc.
    #[test]
    fn parses_a_captured_reply() {
        let mut raw = padded("02 1f 00 00 00 0a 02 8c 01 6a 01 12 01 01");
        assert_eq!(raw[88], 0xfc);
        let reply = Reply::parse(&raw).unwrap();
        assert_eq!(reply.status, Status::Ok);
        assert_eq!(reply.payload().unwrap().len(), 10);
        assert!(reply.answers(&commands::button_mapping(1, 0x6A)));
        assert!(!reply.answers(&commands::dpi()));
        raw[88] ^= 0xff;
        assert_eq!(Reply::parse(&raw), None, "bad checksum is rejected");
    }

    #[test]
    fn live_stage_axes_require_a_complete_current_table() {
        // Synthetic table. The first axes use the Naga DPI bytes below.
        let mut r = Reply::parse(&padded("02 1f 00 00 00 11 04 86 00 02 02 00 0c 80 0c 80 00 00 01 06 40 03 20 00 00"))
            .unwrap();
        assert_eq!(decode::dpi_stages(&r), (2, vec![3200, 1600]));
        assert_eq!(decode::live_stage_y(&r), Some(vec![3200, 800]));
        for (index, bad) in [(0, 1), (1, 0), (1, 3), (2, 0), (2, 6), (10, 0)] {
            let original = r.args[index];
            r.args[index] = bad;
            assert_eq!(decode::live_stage_y(&r), None);
            r.args[index] = original;
        }
        r.size -= 1;
        assert_eq!(decode::live_stage_y(&r), None);
        r.size += 1;
        r.args[13..15].fill(0);
        assert_eq!(decode::live_stage_y(&r), None);
    }

    #[test]
    fn live_stage_axes_include_the_fifth_stage_and_skip_reserved_bytes() {
        let r = Reply::parse(&padded(
            "02 1f 00 00 00 26 04 86 00 05 05
             00 01 90 01 90 00 00  01 03 20 03 20 00 00  02 06 40 06 40 01 00
             03 0c 80 0c 80 00 00  04 19 00 0c 80 00 00",
        ))
        .unwrap();
        assert_eq!(decode::dpi_stages(&r), (5, vec![400, 800, 1600, 3200, 6400]));
        assert_eq!(decode::live_stage_y(&r), Some(vec![400, 800, 1600, 3200, 3200]));
    }

    #[test]
    fn decodes_values_seen_on_the_naga() {
        let r = Reply::parse(&padded("02 1f 00 00 00 07 04 85 00 0c 80 0c 80")).unwrap();
        assert_eq!(decode::dpi(&r), (3200, 3200));
        let r = Reply::parse(&padded("02 1f 00 00 00 02 07 80 00 ff")).unwrap();
        assert_eq!(decode::battery(&r), 100);
        let r = Reply::parse(&padded("04 1f 00 00 00 02 00 81")).unwrap();
        assert_eq!(r.status, Status::Timeout);
    }
}
