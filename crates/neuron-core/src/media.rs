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

    /// Profiles store media keys by name, so renaming a variant would break saved profiles.
    #[rustfmt::skip]
    const TABLE: &[(MediaKey, &str, u16)] = &[
        (MediaKey::PlayPause, "play_pause", 0xCD),
        (MediaKey::PreviousTrack, "previous_track", 0xB6),
        (MediaKey::NextTrack, "next_track", 0xB5),
        (MediaKey::Mute, "mute", 0xE2),
        (MediaKey::VolumeDown, "volume_down", 0xEA),
        (MediaKey::VolumeUp, "volume_up", 0xE9),
        (MediaKey::BrightnessDown, "brightness_down", 0x70),
        (MediaKey::BrightnessUp, "brightness_up", 0x6F),
    ];

    #[test]
    fn names_and_usages() {
        for &(media, name, usage) in TABLE {
            assert_eq!(serde_json::to_string(&media).unwrap(), format!("\"{name}\""));
            assert_eq!(serde_json::from_str::<MediaKey>(&format!("\"{name}\"")).unwrap(), media);
            assert_eq!(media.usage(), usage, "{name}");
        }
        assert!(serde_json::from_str::<MediaKey>("\"eject\"").is_err());
    }
}
