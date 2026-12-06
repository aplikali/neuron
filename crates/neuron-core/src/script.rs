//! What the engine hands over when a press runs a script. Running it is someone else's job (the
//! `neuron-script` crate): the engine only says which code to run and with which event.

use crate::Key;
use crate::layer_engine::Output;
use crate::shortcut::Modifiers;

/// One run of a script action, with what the script sees in `event`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ScriptCall {
    pub code: String,
    /// The combination matched, with modifier and key names (`"alt+shift+e"`); for a release
    /// shortcut, the key alone (`"alt"`). `None` for a script on a layer.
    pub combo: Option<String>,
    /// For a script on a layer, the input pressed.
    pub input: Option<String>,
    /// Id of the device the press came from.
    pub device: Option<String>,
    pub caps_lock: bool,
    /// The press is an auto-repeat.
    pub repeat: bool,
    /// The shortcut fires on release.
    pub release: bool,
}

/// Runs script calls. Implementations return what the call produced to post, waiting a short
/// while for it; output produced later is posted by other means.
pub trait ScriptRunner: Send + Sync {
    fn run(&self, call: ScriptCall) -> Vec<Output>;
}

/// `"alt+shift+e"`: modifier names in a fixed order, then the key. A modifier key stands for its
/// family (`"alt"`), whichever side was pressed.
pub fn combo_name(modifiers: Modifiers, key: Key) -> String {
    let key_name = match Modifiers::of_key(key).names().next() {
        Some(family) => family.to_string(),
        None => key.name().map_or_else(|| format!("0x{:02x}", key.usage()), str::to_string),
    };
    modifiers.names().map(str::to_string).chain([key_name]).collect::<Vec<_>>().join("+")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(name: &str) -> Key {
        Key::from_name(name).unwrap()
    }

    #[test]
    fn combos_name_modifiers_then_the_key() {
        assert_eq!(combo_name(Modifiers::ALT | Modifiers::SHIFT, key("e")), "alt+shift+e");
        assert_eq!(combo_name(Modifiers::NONE, key("f17")), "f17");
        assert_eq!(combo_name(Modifiers::GUI | Modifiers::CTRL, key("2")), "ctrl+gui+2");
        assert_eq!(combo_name(Modifiers::NONE, key("right_alt")), "alt");
    }
}
