use serde::{Deserialize, Serialize};

/// A media key: playback, volume or display brightness. Media keys are usages of the USB HID
/// consumer page (0x0C), not of the keyboard page, and they take no modifiers.
///
/// Operating systems post them apart from keyboard keys: macOS as system-defined events
/// (`NX_KEYTYPE_*`), Windows as `VK_MEDIA_*` and `VK_VOLUME_*` virtual keys. Windows has no
/// virtual key for display brightness.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MediaKey {
    PlayPause,
    PreviousTrack,
    NextTrack,
    Mute,
    VolumeDown,
    VolumeUp,
    BrightnessDown,
    BrightnessUp,
}

impl MediaKey {
    pub const ALL: [MediaKey; 8] = [
        MediaKey::PlayPause,
        MediaKey::PreviousTrack,
        MediaKey::NextTrack,
        MediaKey::Mute,
        MediaKey::VolumeDown,
        MediaKey::VolumeUp,
        MediaKey::BrightnessDown,
        MediaKey::BrightnessUp,
    ];

    /// Usage on the HID consumer page (HID Usage Tables, section 15).
    pub const fn usage(self) -> u16 {
        match self {
            MediaKey::PlayPause => 0xCD,
            MediaKey::PreviousTrack => 0xB6,
            MediaKey::NextTrack => 0xB5,
            MediaKey::Mute => 0xE2,
            MediaKey::VolumeDown => 0xEA,
            MediaKey::VolumeUp => 0xE9,
            MediaKey::BrightnessDown => 0x70,
            MediaKey::BrightnessUp => 0x6F,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serde_uses_snake_case_names() {
        assert_eq!(serde_json::to_string(&MediaKey::PlayPause).unwrap(), "\"play_pause\"");
        assert_eq!(serde_json::from_str::<MediaKey>("\"volume_up\"").unwrap(), MediaKey::VolumeUp);
        assert!(serde_json::from_str::<MediaKey>("\"eject\"").is_err());
    }

    #[test]
    fn usages_are_distinct() {
        for (i, a) in MediaKey::ALL.iter().enumerate() {
            for b in &MediaKey::ALL[i + 1..] {
                assert_ne!(a.usage(), b.usage(), "{a:?} and {b:?}");
            }
        }
    }
}
