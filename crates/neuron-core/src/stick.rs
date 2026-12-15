use std::fmt;
use std::ops::BitOr;

use crate::Diagonal;
use serde::{Deserialize, Serialize};

/// Digital directions produced from an analog stick. Diagonals combine two directions.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Direction(u8);

impl Direction {
    pub const NONE: Direction = Direction(0);
    pub const UP: Direction = Direction(1 << 0);
    pub const DOWN: Direction = Direction(1 << 1);
    pub const LEFT: Direction = Direction(1 << 2);
    pub const RIGHT: Direction = Direction(1 << 3);

    pub const fn contains(self, other: Direction) -> bool {
        self.0 & other.0 == other.0
    }

    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    pub fn diagonal(self) -> Option<Diagonal> {
        match self {
            d if d == Self::UP | Self::LEFT => Some(Diagonal::UpLeft),
            d if d == Self::UP | Self::RIGHT => Some(Diagonal::UpRight),
            d if d == Self::DOWN | Self::LEFT => Some(Diagonal::DownLeft),
            d if d == Self::DOWN | Self::RIGHT => Some(Diagonal::DownRight),
            _ => None,
        }
    }
}

impl BitOr for Direction {
    type Output = Direction;
    fn bitor(self, rhs: Direction) -> Direction {
        Direction(self.0 | rhs.0)
    }
}

impl fmt::Display for Direction {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        const UR: u8 = Direction::UP.0 | Direction::RIGHT.0;
        const UL: u8 = Direction::UP.0 | Direction::LEFT.0;
        const DR: u8 = Direction::DOWN.0 | Direction::RIGHT.0;
        const DL: u8 = Direction::DOWN.0 | Direction::LEFT.0;
        let arrow = match self.0 {
            0 => "·",
            1 => "↑",
            2 => "↓",
            4 => "←",
            8 => "→",
            UR => "↗",
            UL => "↖",
            DR => "↘",
            DL => "↙",
            _ => "?",
        };
        f.write_str(arrow)
    }
}

impl fmt::Debug for Direction {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Direction({self})")
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct StickMapperConfig {
    /// Deflection (0…1) needed to start pressing a direction.
    pub deadzone: f64,
    /// Directions are released only once deflection drops below `deadzone - release_hysteresis`.
    pub release_hysteresis: f64,
    /// Angular width in degrees of each diagonal sector (0 = never diagonal, 90 = no pure cardinal).
    pub diagonal_width: f64,
    /// Extra degrees the stick must travel past a sector edge before switching sectors.
    pub angular_hysteresis: f64,
    /// Counter-clockwise rotation (degrees) applied after inversion, to fix device orientation.
    pub rotation: f64,
    pub invert_x: bool,
    pub invert_y: bool,
}

impl Default for StickMapperConfig {
    fn default() -> Self {
        Self {
            deadzone: 0.30,
            release_hysteresis: 0.05,
            diagonal_width: 45.0,
            angular_hysteresis: 6.0,
            rotation: 0.0,
            invert_x: false,
            invert_y: false,
        }
    }
}

/// Turns analog stick positions into 8-way digital directions, with deadzone and hysteresis so
/// that holding the stick near a threshold or a sector edge does not make keys flicker.
#[derive(Clone, Debug, Default)]
pub struct StickMapper {
    pub config: StickMapperConfig,
    position: (f64, f64),
    direction: Direction,
    sector: Option<usize>,
}

/// Sectors counter-clockwise from +X: E, NE, N, NW, W, SW, S, SE.
const SECTOR_DIRECTIONS: [Direction; 8] = [
    Direction::RIGHT,
    Direction(Direction::UP.0 | Direction::RIGHT.0),
    Direction::UP,
    Direction(Direction::UP.0 | Direction::LEFT.0),
    Direction::LEFT,
    Direction(Direction::DOWN.0 | Direction::LEFT.0),
    Direction::DOWN,
    Direction(Direction::DOWN.0 | Direction::RIGHT.0),
];

impl StickMapper {
    pub fn new(config: StickMapperConfig) -> Self {
        Self { config, ..Self::default() }
    }

    pub fn direction(&self) -> Direction {
        self.direction
    }

    /// Most recent position after inversion and rotation, before the radial deadzone.
    pub fn position(&self) -> (f64, f64) {
        self.position
    }

    /// Raw signed 16-bit axis values (-32768…32767, Y+ = up), as XInput and Razer report #11 send.
    pub fn update_raw(&mut self, raw_x: i16, raw_y: i16) -> Direction {
        self.update(Self::normalize(raw_x), Self::normalize(raw_y))
    }

    /// Normalized position, each axis in -1…1, Y+ = up.
    pub fn update(&mut self, input_x: f64, input_y: f64) -> Direction {
        let (x, y) = self.transform(input_x, input_y);
        self.position = (x, y);
        let magnitude = (x * x + y * y).sqrt().min(1.0);

        let threshold = if self.sector.is_some() {
            self.config.deadzone - self.config.release_hysteresis
        } else {
            self.config.deadzone
        };
        if magnitude < threshold || magnitude <= 0.0 {
            self.sector = None;
            self.direction = Direction::NONE;
            return self.direction;
        }

        let angle = y.atan2(x).to_degrees();
        let stays = self.sector.is_some_and(|current| {
            angular_distance(angle, center(current)) <= self.half_width(current) + self.config.angular_hysteresis
        });
        if !stays {
            let score = |s: usize| angular_distance(angle, center(s)) - self.half_width(s);
            // A zero-width diagonal can otherwise win an exact 45° tie.
            let step = if self.config.diagonal_width <= 0.0 { 2 } else { 1 };
            self.sector = (0..8).step_by(step).min_by(|&a, &b| score(a).total_cmp(&score(b)));
        }
        self.direction = self.sector.map_or(Direction::NONE, |s| SECTOR_DIRECTIONS[s]);
        self.direction
    }

    pub fn reset(&mut self) {
        self.position = (0., 0.);
        self.sector = None;
        self.direction = Direction::NONE;
    }

    pub fn normalize(raw: i16) -> f64 {
        (f64::from(raw) / 32767.0).clamp(-1.0, 1.0)
    }

    fn transform(&self, x: f64, y: f64) -> (f64, f64) {
        let x = if self.config.invert_x { -x } else { x };
        let y = if self.config.invert_y { -y } else { y };
        if self.config.rotation == 0.0 {
            return (x, y);
        }
        let (sin, cos) = self.config.rotation.to_radians().sin_cos();
        (x * cos - y * sin, x * sin + y * cos)
    }

    fn half_width(&self, sector: usize) -> f64 {
        let diagonal = self.config.diagonal_width.clamp(0.0, 90.0);
        if sector.is_multiple_of(2) { (90.0 - diagonal) / 2.0 } else { diagonal / 2.0 }
    }
}

fn center(sector: usize) -> f64 {
    sector as f64 * 45.0
}

/// Absolute angular distance in degrees, in 0…180 (IEEE remainder, like Swift's `remainder`).
fn angular_distance(a: f64, b: f64) -> f64 {
    let d = a - b;
    (d - 360.0 * (d / 360.0).round()).abs()
}

#[cfg(test)]
mod tests {
    use super::*;

    const UR: Direction = Direction(Direction::UP.0 | Direction::RIGHT.0);
    const DL: Direction = Direction(Direction::DOWN.0 | Direction::LEFT.0);

    fn at(deg: f64) -> (f64, f64) {
        let (sin, cos) = deg.to_radians().sin_cos();
        (cos, sin)
    }

    #[test]
    fn calibrated_position_survives_the_deadzone_until_reset() {
        let config = StickMapperConfig { invert_x: true, rotation: 90., ..Default::default() };
        let mut mapper = StickMapper::new(config);
        assert_eq!(mapper.update(0.9, 0.), Direction::DOWN);
        assert_eq!(mapper.update(0.1, -0.2), Direction::NONE);
        let (x, y) = mapper.position();
        assert!((x - 0.2).abs() < 1e-10 && (y + 0.1).abs() < 1e-10);
        mapper.reset();
        assert_eq!(mapper.position(), (0., 0.));
    }

    #[test]
    fn center_is_neutral() {
        let mut m = StickMapper::default();
        assert_eq!(m.update(0.0, 0.0), Direction::NONE);
        assert_eq!(m.update(0.1, -0.1), Direction::NONE);
    }

    #[test]
    fn cardinals_and_diagonals() {
        let mut m = StickMapper::default();
        assert_eq!(m.update(0.0, 1.0), Direction::UP);
        assert_eq!(m.update(1.0, 0.0), Direction::RIGHT);
        assert_eq!(m.update(0.0, -1.0), Direction::DOWN);
        assert_eq!(m.update(-1.0, 0.0), Direction::LEFT);
        assert_eq!(m.update(0.7, 0.7), UR);
        assert_eq!(m.update(-0.7, -0.7), DL);
    }

    #[test]
    fn raw_values() {
        let mut m = StickMapper::default();
        assert_eq!(m.update_raw(0, 32767), Direction::UP);
        assert_eq!(m.update_raw(-32768, 0), Direction::LEFT);
    }

    #[test]
    fn deadzone_has_release_hysteresis() {
        let mut m = StickMapper::default(); // deadzone 0.30, release at 0.25
        assert_eq!(m.update(0.28, 0.0), Direction::NONE);
        assert_eq!(m.update(0.31, 0.0), Direction::RIGHT);
        assert_eq!(m.update(0.27, 0.0), Direction::RIGHT);
        assert_eq!(m.update(0.24, 0.0), Direction::NONE);
    }

    #[test]
    fn angular_hysteresis_prevents_flicker() {
        let mut m = StickMapper::default(); // sector edges at 22.5°, 67.5°…
        let p = at(20.0);
        assert_eq!(m.update(p.0, p.1), Direction::RIGHT);
        let p = at(25.0);
        assert_eq!(m.update(p.0, p.1), Direction::RIGHT); // past the edge, within 6° hysteresis
        let p = at(30.0);
        assert_eq!(m.update(p.0, p.1), UR);
        let p = at(20.0);
        assert_eq!(m.update(p.0, p.1), UR);
        let p = at(15.0);
        assert_eq!(m.update(p.0, p.1), Direction::RIGHT);
    }

    /// Measured on the hardware, identical on both Tartarus V2 Pro channels (XInput RX/RY and
    /// Razer report #11 elements 0xFB/0xFC): forward reads (+X, 0), right reads (0, -Y).
    #[test]
    fn tartarus_v2_pro_calibration() {
        let mut m = StickMapper::new(StickMapperConfig { rotation: 90.0, ..Default::default() });
        assert_eq!(m.update_raw(32767, 0), Direction::UP);
        assert_eq!(m.update_raw(0, -32768), Direction::RIGHT);
        assert_eq!(m.update_raw(-32768, 0), Direction::DOWN);
        assert_eq!(m.update_raw(0, 32767), Direction::LEFT);
        assert_eq!(m.update_raw(23000, -23000), UR);
    }

    #[test]
    fn diagonal_width_zero_disables_diagonals() {
        let mut m = StickMapper::new(StickMapperConfig { diagonal_width: 0.0, ..Default::default() });
        assert_eq!(m.update(0.75, 0.66), Direction::RIGHT);
        for (x, y) in [(1., 1.), (-1., 1.), (-1., -1.), (1., -1.)] {
            m.reset();
            assert_eq!(m.update(x, y).0.count_ones(), 1);
        }
    }

    #[test]
    fn rotation_and_inversion() {
        let mut m = StickMapper::new(StickMapperConfig { rotation: 90.0, ..Default::default() });
        assert_eq!(m.update(1.0, 0.0), Direction::UP);
        let mut m = StickMapper::new(StickMapperConfig { invert_y: true, ..Default::default() });
        assert_eq!(m.update(0.0, 1.0), Direction::DOWN);
    }

    #[test]
    fn display_arrows() {
        assert_eq!(UR.to_string(), "↗");
        assert_eq!(Direction::NONE.to_string(), "·");
        assert!(UR.contains(Direction::UP) && !UR.contains(Direction::DOWN));
    }
}
