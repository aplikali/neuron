use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::key::Key;
use crate::stick::{Direction, StickMapper};

/// Receives the key presses the engine decides on. Implemented by the platform output
/// (CGEventPost on macOS, SendInput on Windows) and by test recorders.
pub trait KeySink {
    fn key_down(&mut self, key: Key);
    fn key_up(&mut self, key: Key);
}

/// Device-independent gamepad snapshot, decoupled from the readers so the engine stays testable.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GamepadState {
    pub left_x: i16,
    pub left_y: i16,
    pub right_x: i16,
    pub right_y: i16,
    pub left_click: bool,
    pub right_click: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum StickSide {
    Left,
    #[default]
    Right,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StickKeyBinding {
    pub up: Option<Key>,
    pub down: Option<Key>,
    pub left: Option<Key>,
    pub right: Option<Key>,
    pub click: Option<Key>,
}

impl StickKeyBinding {
    pub fn wasd() -> Self {
        Self { up: Some(Key::W), down: Some(Key::S), left: Some(Key::A), right: Some(Key::D), click: None }
    }

    pub fn arrows() -> Self {
        Self { up: Some(Key::UP), down: Some(Key::DOWN), left: Some(Key::LEFT), right: Some(Key::RIGHT), click: None }
    }

    pub fn keys_for(&self, direction: Direction) -> BTreeSet<Key> {
        [
            (Direction::UP, self.up),
            (Direction::DOWN, self.down),
            (Direction::LEFT, self.left),
            (Direction::RIGHT, self.right),
        ]
        .into_iter()
        .filter(|(d, _)| direction.contains(*d))
        .filter_map(|(_, key)| key)
        .collect()
    }
}

/// What changed on a `handle` call, for logging and UI feedback.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Change {
    pub direction: Direction,
    pub x: f64,
    pub y: f64,
}

/// Feeds gamepad states through a `StickMapper` and turns direction changes into key down/up
/// events. Only keys that actually change are touched, and `release_all` guarantees that nothing
/// stays stuck (call it on stop, disconnect or profile switch).
#[derive(Clone, Debug)]
pub struct StickEngine {
    side: StickSide,
    mapper: StickMapper,
    binding: StickKeyBinding,
    pressed: BTreeSet<Key>,
    click_pressed: bool,
}

impl StickEngine {
    pub fn new(side: StickSide, mapper: StickMapper, binding: StickKeyBinding) -> Self {
        Self { side, mapper, binding, pressed: BTreeSet::new(), click_pressed: false }
    }

    pub fn handle(&mut self, state: &GamepadState, sink: &mut impl KeySink) -> Option<Change> {
        let (raw_x, raw_y, click) = match self.side {
            StickSide::Right => (state.right_x, state.right_y, state.right_click),
            StickSide::Left => (state.left_x, state.left_y, state.left_click),
        };

        let before = self.mapper.direction();
        let direction = self.mapper.update_raw(raw_x, raw_y);
        let change = (direction != before).then(|| {
            let wanted = self.binding.keys_for(direction);
            self.apply(wanted, sink);
            Change { direction, x: StickMapper::normalize(raw_x), y: StickMapper::normalize(raw_y) }
        });

        if click != self.click_pressed
            && let Some(key) = self.binding.click
        {
            self.click_pressed = click;
            if click { sink.key_down(key) } else { sink.key_up(key) }
        }
        change
    }

    pub fn release_all(&mut self, sink: &mut impl KeySink) {
        self.apply(BTreeSet::new(), sink);
        self.mapper.reset();
        if self.click_pressed
            && let Some(key) = self.binding.click
        {
            sink.key_up(key);
        }
        self.click_pressed = false;
    }

    fn apply(&mut self, wanted: BTreeSet<Key>, sink: &mut impl KeySink) {
        for key in self.pressed.difference(&wanted) {
            sink.key_up(*key);
        }
        for key in wanted.difference(&self.pressed) {
            sink.key_down(*key);
        }
        self.pressed = wanted;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Recorder(Vec<String>);

    impl KeySink for Recorder {
        fn key_down(&mut self, key: Key) {
            self.0.push(format!("+{key}"));
        }
        fn key_up(&mut self, key: Key) {
            self.0.push(format!("-{key}"));
        }
    }

    fn state(x: i16, y: i16, click: bool) -> GamepadState {
        GamepadState { right_x: x, right_y: y, right_click: click, ..Default::default() }
    }

    fn engine() -> StickEngine {
        let binding = StickKeyBinding { click: Some(Key::SPACE), ..StickKeyBinding::wasd() };
        StickEngine::new(StickSide::Right, StickMapper::default(), binding)
    }

    #[test]
    fn diagonal_transitions_only_touch_changed_keys() {
        let mut e = engine();
        let mut out = Recorder::default();
        e.handle(&state(0, 32767, false), &mut out); // up
        e.handle(&state(23000, 23000, false), &mut out); // up-right: only D goes down
        e.handle(&state(32767, 0, false), &mut out); // right: only W goes up
        e.handle(&state(0, 0, true), &mut out); // center + click
        e.handle(&state(0, 0, false), &mut out);
        assert_eq!(out.0, ["+W", "+D", "-W", "-D", "+space", "-space"]);
    }

    #[test]
    fn release_all_lifts_everything() {
        let mut e = engine();
        let mut out = Recorder::default();
        e.handle(&state(23000, 23000, true), &mut out);
        e.release_all(&mut out);
        let ups: BTreeSet<_> = out.0.iter().filter(|s| s.starts_with('-')).cloned().collect();
        assert_eq!(ups, BTreeSet::from(["-W".to_string(), "-D".to_string(), "-space".to_string()]));
        assert_eq!(out.0.len(), 6);
    }

    #[test]
    fn ignores_the_other_stick() {
        let mut e = engine();
        let mut out = Recorder::default();
        let s = GamepadState { left_x: 32767, ..Default::default() };
        assert_eq!(e.handle(&s, &mut out), None);
        assert!(out.0.is_empty());
    }

    #[test]
    fn reports_changes_with_raw_position() {
        let mut e = engine();
        let mut out = Recorder::default();
        let change = e.handle(&state(0, 32767, false), &mut out).unwrap();
        assert_eq!(change.direction, Direction::UP);
        assert!((change.y - 1.0).abs() < 1e-9);
        assert_eq!(e.handle(&state(0, 32000, false), &mut out), None); // same direction: no change
    }
}
