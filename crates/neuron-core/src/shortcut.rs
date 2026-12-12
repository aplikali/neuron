//! Shortcuts: actions bound to a key, with or without modifiers, fired when the key is pressed or
//! released. One list for every profile; each shortcut says in which profiles and for which devices
//! it applies. See `docs/shortcuts-and-scripts.md`.

use std::cmp::Reverse;
use std::fmt;
use std::ops::BitOr;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::Key;
use crate::input::DeviceId;
use crate::profile::Action;

/// Stable id of a profile: the name of its file, without `.json`.
pub type ProfileId = String;

/// A set of modifiers, left and right alike.
#[derive(Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct Modifiers(u8);

impl Modifiers {
    pub const NONE: Modifiers = Modifiers(0);
    pub const CTRL: Modifiers = Modifiers(1);
    pub const ALT: Modifiers = Modifiers(2);
    pub const SHIFT: Modifiers = Modifiers(4);
    /// ⌘ on macOS, the Windows key on Windows.
    pub const GUI: Modifiers = Modifiers(8);

    const NAMES: [(Modifiers, &'static str); 4] =
        [(Modifiers::CTRL, "ctrl"), (Modifiers::ALT, "alt"), (Modifiers::SHIFT, "shift"), (Modifiers::GUI, "gui")];

    pub fn is_empty(self) -> bool {
        self.0 == 0
    }

    pub fn contains(self, other: Modifiers) -> bool {
        self.0 & other.0 == other.0
    }

    pub fn without(self, other: Modifiers) -> Modifiers {
        Modifiers(self.0 & !other.0)
    }

    /// The modifier a key stands for, either side; none for other keys.
    pub fn of_key(key: Key) -> Modifiers {
        match key.usage() {
            0xE0 | 0xE4 => Modifiers::CTRL,
            0xE1 | 0xE5 => Modifiers::SHIFT,
            0xE2 | 0xE6 => Modifiers::ALT,
            0xE3 | 0xE7 => Modifiers::GUI,
            _ => Modifiers::NONE,
        }
    }

    /// Names of the modifiers in the set, in a fixed order: ctrl, alt, shift, gui.
    pub fn names(self) -> impl Iterator<Item = &'static str> {
        Modifiers::NAMES.into_iter().filter(move |(m, _)| self.contains(*m)).map(|(_, name)| name)
    }
}

impl BitOr for Modifiers {
    type Output = Modifiers;

    fn bitor(self, other: Modifiers) -> Modifiers {
        Modifiers(self.0 | other.0)
    }
}

impl fmt::Debug for Modifiers {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_list().entries(self.names()).finish()
    }
}

/// Stored as a list of names: `["ctrl", "alt"]`.
impl Serialize for Modifiers {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_seq(self.names())
    }
}

impl<'de> Deserialize<'de> for Modifiers {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Vec::<String>::deserialize(deserializer)?.iter().try_fold(Modifiers::NONE, |set, name| {
            let found = Modifiers::NAMES.iter().find(|(_, n)| n == name).map(|(m, _)| *m);
            found
                .map(|m| set | m)
                .ok_or_else(|| serde::de::Error::custom(format!("unknown modifier '{name}' (ctrl, alt, shift or gui)")))
        })
    }
}

/// When a shortcut fires.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Trigger {
    #[default]
    Press,
    /// On every release of the key, whatever else is held. Consumes nothing.
    Release,
    /// On the second of two taps of the key alone (see `DOUBLE_TAP`), when it is released.
    /// Consumes nothing.
    Double,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Shortcut {
    /// Exactly the modifiers that must be in effect. Release and double-tap shortcuts take none.
    #[serde(default, skip_serializing_if = "no_modifiers")]
    pub modifiers: Modifiers,
    /// A key position, like every key in Neuron. A modifier key stands for both sides.
    pub key: Key,
    #[serde(default, skip_serializing_if = "is_press")]
    pub on: Trigger,
    /// Profiles where the shortcut applies; all of them, including future ones, when left out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profiles: Option<Vec<ProfileId>>,
    /// Devices the key may come from; all of them when left out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub devices: Option<Vec<DeviceId>>,
    pub action: Action,
}

fn no_modifiers(modifiers: &Modifiers) -> bool {
    modifiers.is_empty()
}

fn is_press(trigger: &Trigger) -> bool {
    *trigger == Trigger::Press
}

impl Shortcut {
    fn applies(&self, profile: Option<&str>, device: &DeviceId) -> bool {
        let profile_ok = self.profiles.as_ref().is_none_or(|ids| profile.is_some_and(|p| ids.iter().any(|id| id == p)));
        profile_ok && self.devices.as_ref().is_none_or(|ids| ids.contains(device))
    }

    /// A shortcut limited to some profiles wins over one for all profiles, then one limited to
    /// some devices wins over one for all devices.
    fn rank(&self) -> u8 {
        u8::from(self.profiles.is_some()) * 2 + u8::from(self.devices.is_some())
    }

    /// Whether `self` and `other` fire on the same event.
    fn same_event(&self, other: &Shortcut) -> bool {
        self.matches(other.on, other.key, other.modifiers)
    }

    fn matches(&self, on: Trigger, key: Key, modifiers: Modifiers) -> bool {
        self.on == on && same_key(self.key, key) && (on != Trigger::Press || self.modifiers == modifiers)
    }
}

/// The same key, a modifier on either side.
pub(crate) fn same_key(a: Key, b: Key) -> bool {
    if a.is_modifier() && b.is_modifier() { Modifiers::of_key(a) == Modifiers::of_key(b) } else { a == b }
}

/// The shortcut list, as stored in `shortcuts.json`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Shortcuts {
    #[serde(default)]
    pub shortcuts: Vec<Shortcut>,
}

/// A mistake in the shortcut list the app should point out, by position in the list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ShortcutProblem {
    /// Two shortcuts can fire for the same event with the same precedence; the first one wins.
    Conflict { first: usize, second: usize },
    /// A release or double-tap shortcut with modifiers: they are ignored.
    ModifiersOnRelease(usize),
}

fn overlap<T: PartialEq>(a: &Option<Vec<T>>, b: &Option<Vec<T>>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => a.iter().any(|x| b.contains(x)),
        _ => true,
    }
}

impl Shortcuts {
    /// Gives the shortcuts limited to the device `from`, and the `device` actions aimed at it, to
    /// `to`, another name of the same device. A shortcut of `to` for the same key wins, wherever
    /// it is in the list: the one of `from` stays `from`'s. Returns whether anything changed.
    pub fn rename_device(&mut self, from: &DeviceId, to: &DeviceId) -> bool {
        let of_to =
            |s: &Shortcut| s.devices.as_ref().is_some_and(|devices| devices.contains(to) && !devices.contains(from));
        let taken: Vec<bool> = (self.shortcuts.iter())
            .map(|a| (self.shortcuts.iter()).any(|b| of_to(b) && a.same_event(b) && overlap(&a.profiles, &b.profiles)))
            .collect();
        let mut changed = false;
        for (shortcut, taken) in self.shortcuts.iter_mut().zip(taken) {
            if let Some(devices) = &mut shortcut.devices
                && devices.contains(from)
                && !taken
            {
                devices.retain(|device| device != from);
                if !devices.contains(to) {
                    devices.push(to.clone());
                }
                changed = true;
            }
            if let Action::Device { device, .. } = &mut shortcut.action
                && device == from
            {
                *device = to.clone();
                changed = true;
            }
        }
        changed
    }

    /// The shortcut that fires for `key` with `modifiers` in effect, in `profile`, for a key from
    /// `device`. On release and on double taps, modifiers are not looked at.
    pub fn find(
        &self,
        on: Trigger,
        key: Key,
        modifiers: Modifiers,
        profile: Option<&str>,
        device: &DeviceId,
    ) -> Option<&Shortcut> {
        self.shortcuts
            .iter()
            .enumerate()
            .filter(|(_, s)| s.matches(on, key, modifiers) && s.applies(profile, device))
            .max_by_key(|(i, s)| (s.rank(), Reverse(*i)))
            .map(|(_, s)| s)
    }

    pub fn problems(&self) -> Vec<ShortcutProblem> {
        let mut problems = Vec::new();
        for (i, a) in self.shortcuts.iter().enumerate() {
            if a.on != Trigger::Press && !a.modifiers.is_empty() {
                problems.push(ShortcutProblem::ModifiersOnRelease(i));
            }
            for (j, b) in self.shortcuts.iter().enumerate().skip(i + 1) {
                if a.same_event(b)
                    && a.rank() == b.rank()
                    && overlap(&a.profiles, &b.profiles)
                    && overlap(&a.devices, &b.devices)
                {
                    problems.push(ShortcutProblem::Conflict { first: i, second: j });
                }
            }
        }
        problems
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DEFY: &str = "35ef:0012";
    const MAC: &str = "05ac:0342";

    fn key(name: &str) -> Key {
        Key::from_name(name).unwrap()
    }

    fn text(text: &str) -> Action {
        Action::Text { text: text.into() }
    }

    fn shortcuts(json: &str) -> Shortcuts {
        serde_json::from_str(json).unwrap()
    }

    #[test]
    fn a_device_renamed_keeps_its_shortcuts() {
        let mut list = shortcuts(
            r#"{ "shortcuts": [
                { "key": "f17", "devices": ["1532:00ab", "35ef:0012"], "action": { "type": "text", "text": "(" } },
                { "key": "f18", "action": { "type": "device", "device": "1532:00ab", "command": { "type": "profile", "profile": 2 } } }
            ] }"#,
        );
        let unit = DeviceId::from("razer:PM2524H29500804");
        assert!(list.rename_device(&"1532:00ab".into(), &unit));
        assert_eq!(list.shortcuts[0].devices, Some(vec![DeviceId::from(DEFY), unit.clone()]));
        assert!(matches!(&list.shortcuts[1].action, Action::Device { device, .. } if device == &unit));
        assert!(!list.rename_device(&"1532:00ab".into(), &unit));
    }

    #[test]
    fn a_shortcut_renamed_does_not_take_the_place_of_the_unit_s_own() {
        let mut list = shortcuts(
            r#"{ "shortcuts": [
                { "key": "f17", "devices": ["1532:00ab"], "action": { "type": "text", "text": "(" } },
                { "key": "f18", "devices": ["1532:00ab"], "action": { "type": "text", "text": ")" } },
                { "key": "f17", "devices": ["razer:PM2524H29500804"], "action": { "type": "text", "text": "[" } }
            ] }"#,
        );
        let unit = DeviceId::from("razer:PM2524H29500804");
        assert!(list.rename_device(&"1532:00ab".into(), &unit));
        // F17 of the unit stays its own: the receiver's comes first and would win.
        assert_eq!(list.shortcuts[0].devices, Some(vec![DeviceId::from("1532:00ab")]));
        assert_eq!(list.shortcuts[1].devices, Some(vec![unit.clone()]));
        let fired = list.find(Trigger::Press, key("f17"), Modifiers::NONE, None, &unit);
        assert!(matches!(fired.map(|s| &s.action), Some(Action::Text { text }) if text == "["));
        assert!(!list.rename_device(&"1532:00ab".into(), &unit));
    }

    /// The maintainer's Hammerspoon bindings, rebuilt as shortcuts.
    fn sample() -> Shortcuts {
        shortcuts(
            r#"{ "shortcuts": [
                { "key": "f17", "devices": ["35ef:0012"], "profiles": ["desk"], "action": { "type": "text", "text": "(" } },
                { "modifiers": ["alt"], "key": "2", "action": { "type": "text", "text": "²" } },
                { "modifiers": ["alt", "shift"], "key": "2", "action": { "type": "text", "text": "@" } },
                { "key": "alt", "on": "release", "action": { "type": "disabled" } },
                { "key": "f17", "action": { "type": "keys", "keys": ["f1"] } }
            ] }"#,
        )
    }

    fn find<'a>(
        s: &'a Shortcuts,
        on: Trigger,
        k: &str,
        m: Modifiers,
        profile: &str,
        device: &str,
    ) -> Option<&'a Action> {
        s.find(on, key(k), m, Some(profile), &DeviceId::from(device)).map(|s| &s.action)
    }

    #[test]
    fn matches_the_exact_modifiers() {
        let s = sample();
        assert_eq!(find(&s, Trigger::Press, "2", Modifiers::ALT, "desk", MAC), Some(&text("²")));
        assert_eq!(find(&s, Trigger::Press, "2", Modifiers::ALT | Modifiers::SHIFT, "desk", MAC), Some(&text("@")));
        assert_eq!(find(&s, Trigger::Press, "2", Modifiers::NONE, "desk", MAC), None);
        assert_eq!(find(&s, Trigger::Press, "2", Modifiers::ALT | Modifiers::GUI, "desk", MAC), None);
    }

    #[test]
    fn a_shortcut_limited_to_a_profile_or_a_device_wins() {
        let s = sample();
        assert_eq!(find(&s, Trigger::Press, "f17", Modifiers::NONE, "desk", DEFY), Some(&text("(")));
        // Elsewhere, the shortcut for every profile and device applies.
        assert_eq!(find(&s, Trigger::Press, "f17", Modifiers::NONE, "elden", DEFY), Some(&Action::keys(&[key("f1")])));
        assert_eq!(find(&s, Trigger::Press, "f17", Modifiers::NONE, "desk", MAC), Some(&Action::keys(&[key("f1")])));
        // Without a known profile, only shortcuts for every profile apply.
        let none = s.find(Trigger::Press, key("f17"), Modifiers::NONE, None, &DeviceId::from(DEFY));
        assert_eq!(none.map(|s| &s.action), Some(&Action::keys(&[key("f1")])));
    }

    #[test]
    fn release_shortcuts_ignore_modifiers_and_sides() {
        let s = sample();
        assert_eq!(find(&s, Trigger::Release, "left_alt", Modifiers::SHIFT, "desk", MAC), Some(&Action::Disabled));
        assert_eq!(find(&s, Trigger::Release, "right_alt", Modifiers::NONE, "desk", MAC), Some(&Action::Disabled));
        assert_eq!(find(&s, Trigger::Press, "left_alt", Modifiers::NONE, "desk", MAC), None);
    }

    #[test]
    fn modifiers_are_stored_by_name() {
        let s = sample();
        assert_eq!(s.shortcuts[2].modifiers, Modifiers::ALT | Modifiers::SHIFT);
        let json = serde_json::to_string(&s.shortcuts[2]).unwrap();
        assert!(json.contains(r#""modifiers":["alt","shift"]"#), "{json}");
        assert!(!json.contains("\"on\""), "{json}");
        assert!(
            serde_json::from_str::<Shortcut>(
                r#"{ "modifiers": ["meta"], "key": "a", "action": { "type": "disabled" } }"#
            )
            .is_err()
        );
        assert_eq!(serde_json::from_str::<Shortcuts>("{}").unwrap(), Shortcuts::default());
    }

    #[test]
    fn reports_conflicts_and_modifiers_on_release() {
        assert!(sample().problems().is_empty());
        let s = shortcuts(
            r#"{ "shortcuts": [
                { "modifiers": ["alt"], "key": "e", "action": { "type": "text", "text": "é" } },
                { "modifiers": ["alt"], "key": "e", "profiles": ["desk"], "action": { "type": "text", "text": "è" } },
                { "modifiers": ["alt"], "key": "e", "action": { "type": "text", "text": "ê" } },
                { "modifiers": ["alt"], "key": "alt", "on": "release", "action": { "type": "disabled" } }
            ] }"#,
        );
        assert_eq!(
            s.problems(),
            vec![ShortcutProblem::Conflict { first: 0, second: 2 }, ShortcutProblem::ModifiersOnRelease(3)]
        );
    }
    #[test]
    fn double_taps_ignore_modifiers() {
        let s = shortcuts(
            r#"{ "shortcuts": [
                { "key": "shift", "on": "double", "action": { "type": "text", "text": "x" } },
                { "modifiers": ["alt"], "key": "cmd", "on": "double", "action": { "type": "disabled" } }
            ] }"#,
        );
        assert_eq!(s.shortcuts[0].on, Trigger::Double);
        // Either side, and whatever modifiers are said to be in effect.
        assert_eq!(find(&s, Trigger::Double, "right_shift", Modifiers::GUI, "desk", MAC), Some(&text("x")));
        assert_eq!(find(&s, Trigger::Release, "left_shift", Modifiers::NONE, "desk", MAC), None);
        assert_eq!(s.problems(), vec![ShortcutProblem::ModifiersOnRelease(1)]);
    }
}
