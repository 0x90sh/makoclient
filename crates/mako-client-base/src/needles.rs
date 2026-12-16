use std::f32::consts::{FRAC_PI_2, TAU};

use mako_render::daylight::celestial_angle;

const COMPASS_DRAG: f32 = 0.8;
const CLOCK_DRAG: f32 = 0.9;
const PULL: f32 = 0.1;

#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct Needle {
    turn: f32,
    velocity: f32,
}

impl Needle {
    fn chase(&mut self, target: f32, drag: f32) {
        let gap = target - self.turn;
        let gap = gap - gap.round();
        self.velocity = (self.velocity + gap * PULL) * drag;
        self.turn = (self.turn + self.velocity).rem_euclid(1.0);
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NeedleView {
    pub x: f64,
    pub z: f64,
    pub yaw: f32,
    pub spawn: Option<[i32; 3]>,
    pub time: i64,
    pub overworld: bool,
}

#[derive(Debug, Clone, Default)]
pub struct Needles {
    compass: Needle,
    clock: Needle,
    noise: u32,
}

impl Needles {
    pub fn tick(&mut self, view: &NeedleView) {
        let compass = match view.spawn {
            Some(spawn) if view.overworld => spawn_turn(view, spawn),
            _ => self.random(),
        };
        let clock = if view.overworld {
            celestial_angle(view.time as f64)
        } else {
            self.random()
        };
        self.compass.chase(compass, COMPASS_DRAG);
        self.clock.chase(clock, CLOCK_DRAG);
    }

    pub fn compass_turn(&self) -> f32 {
        self.compass.turn
    }

    pub fn clock_turn(&self) -> f32 {
        self.clock.turn
    }

    fn random(&mut self) -> f32 {
        self.noise = self
            .noise
            .wrapping_mul(1_664_525)
            .wrapping_add(1_013_904_223);
        (self.noise >> 8) as f32 / (1u32 << 24) as f32
    }
}

fn spawn_turn(view: &NeedleView, spawn: [i32; 3]) -> f32 {
    let dx = f64::from(spawn[0]) + 0.5 - view.x;
    let dz = f64::from(spawn[2]) + 0.5 - view.z;
    let toward = dz.atan2(dx) as f32;
    ((toward - view.yaw.to_radians() - FRAC_PI_2) / TAU).rem_euclid(1.0)
}

pub fn frame(turn: f32, frames: usize) -> usize {
    if frames == 0 || !turn.is_finite() {
        return 0;
    }
    ((turn.rem_euclid(1.0) * frames as f32) as usize) % frames
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view(spawn: Option<[i32; 3]>, yaw: f32) -> NeedleView {
        NeedleView {
            x: 0.5,
            z: 0.5,
            yaw,
            spawn,
            time: 6000,
            overworld: true,
        }
    }

    #[test]
    fn spawn_straight_ahead_points_up() {
        assert!(spawn_turn(&view(None, 0.0), [0, 64, 10]).abs() < 1e-4);
        let facing_west = spawn_turn(&view(None, 90.0), [-10, 64, 0]);
        assert!(!(1e-4..=1.0 - 1e-4).contains(&facing_west));
    }

    #[test]
    fn spawn_to_the_right_turns_clockwise() {
        let turn = spawn_turn(&view(None, 0.0), [-10, 64, 0]);
        assert!((turn - 0.25).abs() < 1e-4);
        let behind = spawn_turn(&view(None, 0.0), [0, 64, -10]);
        assert!((behind - 0.5).abs() < 1e-4);
    }

    #[test]
    fn needle_settles_on_the_target() {
        let mut needles = Needles::default();
        let view = view(Some([-10, 64, 0]), 0.0);
        for _ in 0..200 {
            needles.tick(&view);
        }
        assert!((needles.compass_turn() - 0.25).abs() < 0.01);
        assert!((needles.clock_turn() - celestial_angle(6000.0)).abs() < 0.01);
    }

    #[test]
    fn needle_takes_the_short_way_round() {
        let mut needle = Needle {
            turn: 0.95,
            velocity: 0.0,
        };
        needle.chase(0.05, COMPASS_DRAG);
        assert!(needle.turn > 0.95 || needle.turn < 0.05);
    }

    #[test]
    fn compass_without_spawn_or_in_the_nether_wanders() {
        let mut needles = Needles::default();
        let mut nether = view(Some([0, 64, 0]), 0.0);
        nether.overworld = false;
        let mut seen = std::collections::HashSet::new();
        for _ in 0..100 {
            needles.tick(&nether);
            seen.insert(frame(needles.compass_turn(), 32));
        }
        assert!(seen.len() > 3);
    }

    #[test]
    fn frames_wrap() {
        assert_eq!(frame(0.0, 32), 0);
        assert_eq!(frame(0.999, 32), 31);
        assert_eq!(frame(1.0, 32), 0);
        assert_eq!(frame(-0.25, 32), 24);
        assert_eq!(frame(f32::NAN, 32), 0);
        assert_eq!(frame(0.5, 0), 0);
    }
}
