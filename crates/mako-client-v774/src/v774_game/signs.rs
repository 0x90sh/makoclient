//! Sign boards past the draw range of block entities.
//!
//! The real client draws a sign's board only while the sign is within 64 blocks of the camera
//! (measured: drawn at 63.1 blocks from the block's centre, gone from 64.1; scenarios
//! `40_sign_range` to `45_sign_range_76`). The boards are part of the chunk mesh here, so a sign
//! that has block entity data (what a server sends, the real client's condition) is marked
//! "lidless" while it is out of range: the mesher then leaves the board out, and the block is
//! meshed again whenever the sign crosses the range.

use mako_render::v774::block_entities::sign_of;
use mako_world_v774::{BlockRegistry, World};
use rustc_hash::FxHashSet;

/// Boards are drawn within this many blocks of the camera.
pub const RANGE: f64 = 64.0;
/// Block entities are looked at within this many blocks (a little more than the range).
const SCAN: f64 = 72.0;

/// Whether a sign whose block centre is `distance_squared` from the camera is out of range.
pub fn out_of_range(distance_squared: f64) -> bool {
    distance_squared > RANGE * RANGE
}

#[derive(Default)]
pub struct Signs {
    hidden: FxHashSet<[i32; 3]>,
    gone: Vec<[i32; 3]>,
    changes: Vec<([i32; 3], bool)>,
}

impl Signs {
    pub fn clear(&mut self) {
        self.hidden.clear();
    }

    /// The signs the chunk mesh draws without their board.
    pub fn hidden(&self) -> impl Iterator<Item = [i32; 3]> + '_ {
        self.hidden.iter().copied()
    }

    /// Hides the boards that left the range and brings back the ones that entered it (or whose
    /// sign is gone); the blocks that need meshing again go to `dirty`.
    pub fn tick(
        &mut self,
        world: &mut World,
        registry: &BlockRegistry,
        eye: [f64; 3],
        dirty: &mut Vec<[i32; 3]>,
    ) {
        // Signs that were broken or replaced (and their data dropped).
        self.gone.clear();
        for &at in &self.hidden {
            let still_sign = world
                .block(at[0], at[1], at[2])
                .and_then(|state| registry.short_name(state))
                .is_some_and(|name| sign_of(name).is_some());
            if !still_sign {
                self.gone.push(at);
            }
        }
        for i in 0..self.gone.len() {
            let at = self.gone[i];
            self.hidden.remove(&at);
            if world.set_lidless(at, false) {
                dirty.push(at);
            }
        }
        // The signs near the range.
        self.changes.clear();
        for (at, _) in world.block_entities_near(eye[0], eye[2], SCAN) {
            let Some(name) = world
                .block(at[0], at[1], at[2])
                .and_then(|state| registry.short_name(state))
            else {
                continue;
            };
            if sign_of(name).is_none() {
                continue;
            }
            let d = [
                f64::from(at[0]) + 0.5 - eye[0],
                f64::from(at[1]) + 0.5 - eye[1],
                f64::from(at[2]) + 0.5 - eye[2],
            ];
            let out = out_of_range(d[0] * d[0] + d[1] * d[1] + d[2] * d[2]);
            if out != self.hidden.contains(&at) {
                self.changes.push((at, out));
            }
        }
        for i in 0..self.changes.len() {
            let (at, out) = self.changes[i];
            if out {
                self.hidden.insert(at);
            } else {
                self.hidden.remove(&at);
            }
            if world.set_lidless(at, out) {
                dirty.push(at);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_range_is_the_measured_one() {
        // Drawn at 63.1 blocks, gone from 64.1.
        assert!(!out_of_range(63.1 * 63.1));
        assert!(out_of_range(64.1 * 64.1));
        assert!(!out_of_range(64.0 * 64.0));
    }
}
