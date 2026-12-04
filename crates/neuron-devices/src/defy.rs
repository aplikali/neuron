//! Dygma Defy "Focus" protocol, spoken over the keyboard's CDC serial port (115200 baud).
//!
//! A request is a command name followed by optional space-separated arguments and a newline.
//! The reply is the value (possibly multi-line) followed by a line holding a single `.`.
//! Never send `upgrade.*` commands: they flash firmware.

pub const VENDOR_ID: u16 = 0x35EF;
pub const PRODUCT_ID_DEFY_WIRED: u16 = 0x0012;
/// Positions per layer on the Defy (keymap.custom holds `LAYERS × KEYS_PER_LAYER` values).
pub const KEYS_PER_LAYER: usize = 80;

/// Encodes one request line. Refuses firmware-flashing commands.
pub fn request(command: &str, args: &[&str]) -> Result<String, ForbiddenCommand> {
    if command.starts_with("upgrade.") {
        return Err(ForbiddenCommand(command.to_string()));
    }
    let mut line = command.to_string();
    for arg in args {
        line.push(' ');
        line.push_str(arg);
    }
    line.push('\n');
    Ok(line)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ForbiddenCommand(pub String);

/// Returns the reply body once the terminating `.` line has arrived, `None` while incomplete.
pub fn complete_reply(buffer: &str) -> Option<String> {
    let text = buffer.replace('\r', "");
    let text = text.strip_suffix('\n').unwrap_or(&text);
    // The terminator is a "." alone on its line (a value such as "1." must not end the reply).
    let body = if text == "." { "" } else { text.strip_suffix("\n.")? };
    Some(body.trim_end().to_string())
}

pub fn numbers(body: &str) -> Vec<u16> {
    body.split_whitespace().filter_map(|n| n.parse().ok()).collect()
}

/// `keymap.custom`: one Kaleidoscope key code per position, layer after layer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Keymap {
    pub layers: Vec<Vec<u16>>,
}

impl Keymap {
    pub fn parse(body: &str) -> Option<Keymap> {
        let codes = numbers(body);
        if codes.is_empty() || !codes.len().is_multiple_of(KEYS_PER_LAYER) {
            return None;
        }
        Some(Keymap { layers: codes.chunks(KEYS_PER_LAYER).map(<[u16]>::to_vec).collect() })
    }

    /// Positions holding `code` on `layer` (e.g. where F17/F18 are on the base layer).
    pub fn positions_of(&self, layer: usize, code: u16) -> Vec<usize> {
        self.layers
            .get(layer)
            .map_or(vec![], |keys| keys.iter().enumerate().filter(|(_, c)| **c == code).map(|(i, _)| i).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_requests_and_blocks_firmware_commands() {
        assert_eq!(request("version", &[]).unwrap(), "version\n");
        assert_eq!(request("layer.moveTo", &["2"]).unwrap(), "layer.moveTo 2\n");
        assert!(request("upgrade.start", &[]).is_err());
    }

    /// Replies as captured from the user's Defy.
    #[test]
    fn detects_complete_replies() {
        assert_eq!(complete_reply("v2.3.0\r\n.\r\n").as_deref(), Some("v2.3.0"));
        assert_eq!(complete_reply("39 \r\n.\r\n").as_deref(), Some("39"));
        assert_eq!(complete_reply("keymap.custom\r\nversion\r\n\r\n.\r\n").as_deref(), Some("keymap.custom\nversion"));
        assert_eq!(complete_reply("v2.3.0\r\n"), None);
        assert_eq!(complete_reply("1."), None, "a value ending with a dot is not the terminator");
        assert_eq!(complete_reply(".\r\n").as_deref(), Some(""));
    }

    #[test]
    fn keymap_layers() {
        let mut body: Vec<String> = (0..KEYS_PER_LAYER as u16).map(|i| i.to_string()).collect();
        body[5] = "108".into(); // F17 (HID 0x6C) at position 5 of layer 0
        body.extend((0..KEYS_PER_LAYER).map(|_| "0".to_string()));
        let keymap = Keymap::parse(&body.join(" ")).unwrap();
        assert_eq!(keymap.layers.len(), 2);
        assert_eq!(keymap.positions_of(0, 108), vec![5]);
        assert_eq!(Keymap::parse("1 2 3"), None);
    }
}
