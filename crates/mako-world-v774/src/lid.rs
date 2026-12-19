//! The swing of a chest lid. A Block Event packet (event 1) tells the client how many
//! players hold the chest open; every client tick the lid's openness moves by `STEP` towards
//! open while anyone does and towards shut when nobody does. The values and the easing of the
//! drawn angle are checked against the real client's recorded lids
//! (`crates/mako-difftest/tests/lids_1211.rs`).

/// How far the openness moves each tick, as a fraction of a full opening.
pub const STEP: f32 = 0.1;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LidAnimation {
    users: u8,
    open: f32,
    old: f32,
}

impl LidAnimation {
    /// A shut lid nobody holds open.
    pub const fn new() -> Self {
        Self {
            users: 0,
            open: 0.0,
            old: 0.0,
        }
    }

    /// The number of players the server says hold the chest open.
    pub fn set_users(&mut self, users: u8) {
        self.users = users;
    }

    pub fn users(&self) -> u8 {
        self.users
    }

    /// One client tick.
    pub fn tick(&mut self) {
        self.old = self.open;
        self.open = if self.users > 0 {
            (self.open + STEP).min(1.0)
        } else {
            (self.open - STEP).max(0.0)
        };
    }

    /// The openness between the last two ticks (0 shut, 1 fully open), `partial` 0 to 1.
    pub fn openness(&self, partial: f32) -> f32 {
        self.old * (1.0 - partial) + self.open * partial
    }

    /// True when the lid is shut, at rest and nobody holds it open: nothing to animate.
    pub fn at_rest(&self) -> bool {
        self.users == 0 && self.open == 0.0 && self.old == 0.0
    }
}

impl Default for LidAnimation {
    fn default() -> Self {
        Self::new()
    }
}

/// The angle in radians a lid is swung up for an openness: eased so it starts fast and
/// settles gently, a quarter turn when fully open.
pub fn lid_angle(openness: f32) -> f32 {
    let inverse = 1.0 - openness.clamp(0.0, 1.0);
    (1.0 - inverse * inverse * inverse) * std::f32::consts::FRAC_PI_2
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_lid_opens_in_ten_ticks_and_shuts_in_ten() {
        let mut lid = LidAnimation::new();
        assert!(lid.at_rest());
        lid.set_users(1);
        for _ in 0..10 {
            lid.tick();
        }
        assert!((lid.openness(1.0) - 1.0).abs() < 1e-6);
        lid.tick();
        assert_eq!(lid.openness(1.0), 1.0);
        lid.set_users(0);
        for _ in 0..10 {
            lid.tick();
        }
        assert!(lid.openness(1.0) < 1e-6);
        lid.tick();
        assert!(lid.at_rest());
    }

    #[test]
    fn the_angle_runs_from_shut_to_a_quarter_turn() {
        assert_eq!(lid_angle(0.0), 0.0);
        assert!((lid_angle(1.0) - std::f32::consts::FRAC_PI_2).abs() < 1e-6);
        assert!(lid_angle(0.5) > lid_angle(0.25));
    }
}
