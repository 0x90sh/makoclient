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

/// The clock frame at `day_time` ticks (the time of day of the world, `/time query daytime`).
///
/// The frame is the sun's angle in 64ths: the sun angle runs from 0 at noon round to 1, eased
/// so that it dwells at noon and midnight (the wiki's "celestial angle"), and frame 0 is noon.
/// All 48 measured times (every 500 ticks) pick the frame this gives.
pub fn clock_frame(day_time: f64) -> usize {
    let x = (day_time / 24000.0 - 0.25).rem_euclid(1.0);
    let eased = 0.5 - (PI * x).cos() / 2.0;
    let angle = x + (eased - x) / 3.0;
    (((angle * CLOCK_FRAMES as f64) + 0.5).floor() as usize) % CLOCK_FRAMES
}

/// The compass frame for a player at `player` (x, z), facing `yaw` degrees, and a target block
/// at `target` (x, z): frame 16 points straight ahead, 8 to the left, 24 to the right and 0
/// straight behind. Ten measured spawn positions agree to one frame (see the checklist).
pub fn compass_frame(player: (f64, f64), yaw_degrees: f32, target: (i32, i32)) -> usize {
    let dx = f64::from(target.0) + 0.5 - player.0;
    let dz = f64::from(target.1) + 0.5 - player.1;
    let yaw = f64::from(yaw_degrees).to_radians();
    // Facing south (yaw 0) east is to the left.
    let ahead = -yaw.sin() * dx + yaw.cos() * dz;
    let left = yaw.cos() * dx + yaw.sin() * dz;
    let left_turn = left.atan2(ahead);
    let value = (-left_turn / TAU * COMPASS_FRAMES as f64).rem_euclid(COMPASS_FRAMES as f64);
    (16 + (value + 0.5).floor() as usize) % COMPASS_FRAMES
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
            assert_eq!(clock_frame(time as f64), frame, "time {time}");
        }
    }

    #[test]
    fn the_compass_points_at_the_spawn() {
        // Player at 0.5, 0.5 facing south; spawn blocks as in the real run.
        let at = |x, z| compass_frame((0.5, 0.5), 0.0, (x, z));
        assert_eq!(at(0, 20), 16);
        assert_eq!(at(20, 20), 12);
        assert_eq!(at(20, 0), 8);
        assert_eq!(at(20, -20), 4);
        assert_eq!(at(0, -20), 0);
        assert_eq!(at(-20, 20), 20);
        assert_eq!(at(3, 3), 12);
        // Turning to face the spawn points the needle ahead again.
        assert_eq!(compass_frame((0.5, 0.5), -90.0, (20, 0)), 16);
        assert_eq!(compass_frame((0.5, 0.5), 90.0, (-20, 0)), 16);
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
