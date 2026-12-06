//! `neuron.press("ctrl+c")`: a combination, pressed then released.

use neuron_core::{Key, Output};

/// The outputs of pressing and releasing a combination: modifiers down, key down, key up, modifiers
/// up. Modifiers are `ctrl`, `alt`, `shift`, `gui` (or `cmd`), pressing the left key; keys use the
/// names of profiles.
pub(crate) fn outputs(combo: &str) -> Result<Vec<Output>, String> {
    let mut keys = Vec::new();
    for name in combo.split('+').map(str::trim) {
        let key = match name.to_ascii_lowercase().as_str() {
            "gui" => Key::from_name("left_gui"),
            other => Key::from_name(other),
        };
        keys.push(key.ok_or_else(|| format!("unknown key '{name}' in \"{combo}\""))?);
    }
    let Some((key, modifiers)) = keys.split_last() else {
        return Err("empty combination".into());
    };
    let mut outputs: Vec<Output> = modifiers.iter().map(|m| Output::KeyDown(*m)).collect();
    outputs.push(Output::KeyDown(*key));
    outputs.push(Output::KeyUp(*key));
    outputs.extend(modifiers.iter().rev().map(|m| Output::KeyUp(*m)));
    Ok(outputs)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(name: &str) -> Key {
        Key::from_name(name).unwrap()
    }

    #[test]
    fn presses_modifiers_around_the_key() {
        assert_eq!(
            outputs("gui+shift+4").unwrap(),
            vec![
                Output::KeyDown(key("left_gui")),
                Output::KeyDown(key("left_shift")),
                Output::KeyDown(key("4")),
                Output::KeyUp(key("4")),
                Output::KeyUp(key("left_shift")),
                Output::KeyUp(key("left_gui")),
            ]
        );
        assert_eq!(outputs("cmd+C").unwrap()[0], Output::KeyDown(key("left_gui")));
        assert_eq!(outputs("f13").unwrap(), vec![Output::KeyDown(key("f13")), Output::KeyUp(key("f13"))]);
        assert!(outputs("ctrl+nope").is_err());
    }
}
