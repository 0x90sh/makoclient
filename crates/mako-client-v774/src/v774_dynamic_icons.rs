//! The clock and the compass in a slot: their item definitions pick one of 64 (clock) or 32
//! (compass) frames from the time of day or the direction of the world spawn.
//!
//! The frame choice was measured on the real 1.21.11 client (oracle run 50586978229, scenarios
//! `1.21.11-items-dynamic`): the clock frame for 48 times of day, the compass frame for ten
//! spawn positions. The jar's item definitions give the frame counts and the order of the
//! compass frames (`range_dispatch` on `time` and `compass`).

use std::f64::consts::{PI, TAU};

/// Frames of `item/clock_NN`.
pub const CLOCK_FRAMES: usize = 64;
/// Frames of `item/compass_NN`.
pub const COMPASS_FRAMES: usize = 32;

/// The angle (0 to 1) the clock's needle aims at for `day_time` ticks (the world's time of day).
///
/// It is the sun's angle: 0 at noon round to 1, eased so that it dwells at noon and midnight
/// (the wiki's "celestial angle"). Frame `round(angle * 64)` is what the real client drew at all
/// 48 measured times of day.
pub fn clock_angle(day_time: f64) -> f64 {
    let x = (day_time / 24000.0 - 0.25).rem_euclid(1.0);
    let eased = 0.5 - (PI * x).cos() / 2.0;
    x + (eased - x) / 3.0
}

/// The frame of the clock needle at `angle` (0 to 1).
pub fn clock_frame(angle: f64) -> usize {
    ((angle * CLOCK_FRAMES as f64 + 0.5).floor() as usize) % CLOCK_FRAMES
}

/// The angle (0 to 1) the compass needle aims at, for a player at `player` (x, z) facing `yaw`
/// degrees and a target block at `target` (x, z): 0.5 points straight ahead, 0.25 to the left,
/// 0.75 to the right and 0 straight behind.
pub fn compass_angle(player: (f64, f64), yaw_degrees: f32, target: (i32, i32)) -> f64 {
    let dx = f64::from(target.0) + 0.5 - player.0;
    let dz = f64::from(target.1) + 0.5 - player.1;
    let yaw = f64::from(yaw_degrees).to_radians();
    // Facing south (yaw 0) east is to the left.
    let ahead = -yaw.sin() * dx + yaw.cos() * dz;
    let left = yaw.cos() * dx + yaw.sin() * dz;
    (0.5 - left.atan2(ahead) / TAU).rem_euclid(1.0)
}

/// The frame of the compass needle at `angle` (0 to 1).
pub fn compass_frame(angle: f64) -> usize {
    ((angle * COMPASS_FRAMES as f64 + 0.5).floor() as usize) % COMPASS_FRAMES
}

/// A needle that swings after its target like a damped spring, once per game tick: its speed
/// gains `pull` of the way to the target, then keeps `keep` of itself. Fitted to the real client
/// (oracle run 50590864812: 60 frames, one per tick, after a jump of the time of day and after a
/// quarter turn): the clock with 0.1 and 0.9 matches 59 of 60 frames, the compass with 0.1 and
/// 0.8 matches 54 of 60 (the rest within two frames).
#[derive(Debug, Clone, Copy, Default)]
pub struct Needle {
    angle: f64,
    speed: f64,
    started: bool,
    ticks: f64,
}

/// Spring constants of the clock.
pub const CLOCK_SPRING: (f64, f64) = (0.1, 0.9);
/// Spring constants of the compass.
pub const COMPASS_SPRING: (f64, f64) = (0.1, 0.8);

impl Needle {
    /// Moves the needle towards `target` over `ticks` game ticks (fractions are carried over).
    /// The first call, and a call after [`Self::reset`], puts it on the target.
    pub fn advance(&mut self, ticks: f64, target: f64, (pull, keep): (f64, f64)) -> f64 {
        if !self.started {
            self.started = true;
            self.angle = target;
            self.speed = 0.0;
            self.ticks = 0.0;
        }
        self.ticks += ticks.clamp(0.0, 20.0);
        while self.ticks >= 1.0 {
            self.ticks -= 1.0;
            let delta = (target - self.angle + 0.5).rem_euclid(1.0) - 0.5;
            self.speed = (self.speed + delta * pull) * keep;
            self.angle = (self.angle + self.speed).rem_euclid(1.0);
        }
        self.angle
    }

    /// The needle jumps to its target at the next call (a new dimension).
    pub fn reset(&mut self) {
        self.started = false;
    }
}

/// Reads a `minecraft:compass|lode:<dimension>:<x>:<z>` icon key: the target's dimension and
/// block column.
pub fn parse_lodestone_key(key: &str) -> Option<(&str, i32, i32)> {
    let rest = key.strip_prefix("minecraft:compass|lode:")?;
    let (rest, z) = rest.rsplit_once(':')?;
    let (dimension, x) = rest.rsplit_once(':')?;
    Some((dimension, x.parse().ok()?, z.parse().ok()?))
}

/// The texture of frame `frame` of `item` (`minecraft:clock` or `minecraft:compass`), as the
/// icon key and texture id.
pub fn frame_texture(item: &str, frame: usize) -> Option<String> {
    let name = item.strip_prefix("minecraft:")?;
    matches!(name, "clock" | "compass").then(|| format!("item/{name}_{frame:02}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The clock frames the real client drew at these times of day (measured).
    const CLOCK: [(i64, usize); 25] = [
        (0, 50),
        (500, 52),
        (1000, 53),
        (2000, 55),
        (3000, 58),
        (4000, 60),
        (5000, 62),
        (6000, 0),
        (7000, 2),
        (8000, 4),
        (9000, 6),
        (10000, 9),
        (11000, 11),
        (12000, 14),
        (13000, 17),
        (14000, 20),
        (15000, 23),
        (16000, 26),
        (17000, 29),
        (18000, 32),
        (19000, 35),
        (20000, 38),
        (21000, 41),
        (22000, 44),
        (23500, 49),
    ];

    #[test]
    fn the_clock_matches_the_real_client() {
        for (time, frame) in CLOCK {
            assert_eq!(clock_frame(clock_angle(time as f64)), frame, "time {time}");
        }
    }

    #[test]
    fn the_compass_points_at_the_spawn() {
        // Player at 0.5, 0.5 facing south; spawn blocks as in the real run.
        let at = |x, z| compass_frame(compass_angle((0.5, 0.5), 0.0, (x, z)));
        assert_eq!(at(0, 20), 16);
        assert_eq!(at(20, 20), 12);
        assert_eq!(at(20, 0), 8);
        assert_eq!(at(20, -20), 4);
        assert_eq!(at(0, -20), 0);
        assert_eq!(at(-20, 20), 20);
        assert_eq!(at(3, 3), 12);
        // Turning to face the spawn points the needle ahead again.
        let turned = |yaw, x, z| compass_frame(compass_angle((0.5, 0.5), yaw, (x, z)));
        assert_eq!(turned(-90.0, 20, 0), 16);
        assert_eq!(turned(90.0, -20, 0), 16);
        // Spawn to the south, measured at these yaws of the player.
        assert_eq!(turned(90.0, 0, 20), 8);
        assert_eq!(turned(-180.0, 0, 20), 0);
        assert_eq!(turned(45.0, 0, 20), 12);
        assert_eq!(turned(-45.0, 0, 20), 20);
        assert_eq!(turned(135.0, 0, 20), 4);
    }

    /// The needle frames the real client showed in the ticks after the time jumped from 0 to
    /// 12000 (frame at tick 3 onwards), compared at some ticks.
    #[test]
    fn the_clock_needle_swings_like_the_real_one() {
        let mut needle = Needle::default();
        needle.advance(1.0, clock_angle(0.0), CLOCK_SPRING);
        let target = clock_angle(12000.0);
        let mut frames = Vec::new();
        for _ in 0..60 {
            let angle = needle.advance(1.0, target, CLOCK_SPRING);
            frames.push(clock_frame(angle));
        }
        // Real run (three ticks after the jump): 53, 57, 63, 6, 12, 19, 24, 27, 30, 30, 29 ...,
        // an overshoot to 19 and a rest around 14.
        assert_eq!(&frames[..8], &[53, 57, 63, 6, 12, 19, 24, 27]);
        assert!(frames[8..11].iter().all(|f| (27..=30).contains(f)));
        assert!(frames[52..].iter().all(|f| (13..=16).contains(f)));
    }

    #[test]
    fn a_needle_takes_the_short_way_round() {
        let mut needle = Needle::default();
        needle.advance(1.0, 0.95, COMPASS_SPRING);
        let mut last = needle.advance(1.0, 0.05, COMPASS_SPRING);
        // Moving forward across 1.0 to 0.05 rather than all the way back.
        assert!(last > 0.95 || last < 0.2);
        for _ in 0..200 {
            last = needle.advance(1.0, 0.05, COMPASS_SPRING);
        }
        assert!((last - 0.05).abs() < 1e-3, "{last}");
    }

    #[test]
    fn lodestone_keys_parse() {
        assert_eq!(
            parse_lodestone_key("minecraft:compass|lode:minecraft:overworld:-20:7"),
            Some(("minecraft:overworld", -20, 7))
        );
        assert_eq!(parse_lodestone_key("minecraft:compass"), None);
    }

    #[test]
    fn frames_name_their_textures() {
        assert_eq!(
            frame_texture("minecraft:clock", 5).as_deref(),
            Some("item/clock_05")
        );
        assert_eq!(frame_texture("minecraft:stone", 5), None);
    }
}
