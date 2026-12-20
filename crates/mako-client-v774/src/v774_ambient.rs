//! Particles that blocks make by themselves: bubble columns, firefly bushes. A list of the
//! emitting blocks near the player is kept by scanning two sections a tick round and round (no
//! allocation once the list has grown), and each emitter rolls its own chance every tick.
//!
//! Rates and places come from the real client's recording (`1.21.11-particles-world/28`,
//! `1.21.11-particles-ambient`): a bubble column block spawns bubble column up about 0.05 a
//! tick, as a pair (one at the block's middle and its y, one within 0.5 sideways and 0 to 1
//! above); over magma it spawns current down at x + 0.5, y + 0.8, z about 0.035 a tick; a firefly
//! bush spawns 0.053 fireflies a tick at night within 5 blocks sideways and 0 to 5 above it.

use mako_world_v774::World;
use mako_world_v774::registry::BlockRegistry;

use crate::v774_effects::Effects;

const NONE: u8 = 0;
const UP: u8 = 1;
const DOWN: u8 = 2;
const BUSH: u8 = 3;

const ID_BUBBLE_UP: i32 = 72;
const ID_CURRENT_DOWN: i32 = 71;
const ID_FIREFLY: i32 = 114;

const UP_RATE: f64 = 0.05;
const DOWN_RATE: f64 = 0.035;
const BUSH_RATE: f64 = 0.053;
/// Sections scanned a tick, and the reach of the scan in sections sideways and up and down.
const PER_TICK: usize = 2;
const REACH: i32 = 3;
const REACH_Y: i32 = 2;
const SIDE: i32 = 2 * REACH + 1;
const HIGH: i32 = 2 * REACH_Y + 1;
const CYCLE: usize = (SIDE * SIDE * HIGH) as usize;
/// Emitters farther than this from the player stay quiet.
const RANGE_SQUARED: f64 = 32.0 * 32.0;

#[derive(Default)]
pub struct Ambient {
    classes: Vec<u8>,
    ready: bool,
    list: Vec<([i32; 3], u8)>,
    cursor: usize,
}

impl Ambient {
    pub fn clear(&mut self) {
        self.list.clear();
        self.cursor = 0;
    }

    fn classify(&mut self, registry: &BlockRegistry) {
        self.ready = true;
        self.classes = (0..registry.state_count())
            .map(|id| {
                let id = id as u32;
                match registry.short_name(id) {
                    Some("bubble_column") => {
                        if registry.property(id, "drag") == Some("true") {
                            DOWN
                        } else {
                            UP
                        }
                    }
                    Some("firefly_bush") => BUSH,
                    _ => NONE,
                }
            })
            .collect();
    }

    fn class(&self, state: u32) -> u8 {
        self.classes.get(state as usize).copied().unwrap_or(NONE)
    }

    fn scan(&mut self, world: &World, centre: [i32; 3]) {
        let n = self.cursor as i32;
        self.cursor = (self.cursor + 1) % CYCLE;
        let (sx, sz, sy) = (
            centre[0] + n % SIDE - REACH,
            centre[2] + (n / SIDE) % SIDE - REACH,
            centre[1] + n / (SIDE * SIDE) - REACH_Y,
        );
        self.list
            .retain(|(at, _)| !(at[0] >> 4 == sx && at[1] >> 4 == sy && at[2] >> 4 == sz));
        for x in 0..16 {
            for z in 0..16 {
                for y in 0..16 {
                    let at = [sx * 16 + x, sy * 16 + y, sz * 16 + z];
                    if let Some(state) = world.block(at[0], at[1], at[2]) {
                        let class = self.class(state);
                        if class != NONE {
                            self.list.push((at, class));
                        }
                    }
                }
            }
        }
    }

    /// One game tick: scans, then lets every emitter near `eye` roll. `night` is the time of day
    /// after 13000 and before 23000.
    pub fn tick(
        &mut self,
        world: &World,
        registry: &BlockRegistry,
        effects: &mut Effects,
        eye: [f64; 3],
        night: bool,
    ) {
        if !self.ready {
            self.classify(registry);
        }
        let centre = [
            (eye[0].floor() as i32) >> 4,
            (eye[1].floor() as i32) >> 4,
            (eye[2].floor() as i32) >> 4,
        ];
        for _ in 0..PER_TICK {
            self.scan(world, centre);
        }
        let mut i = 0;
        while i < self.list.len() {
            let (at, class) = self.list[i];
            let still = world
                .block(at[0], at[1], at[2])
                .is_some_and(|state| self.class(state) == class);
            if !still {
                self.list.swap_remove(i);
                continue;
            }
            i += 1;
            let d = [
                f64::from(at[0]) + 0.5 - eye[0],
                f64::from(at[1]) + 0.5 - eye[1],
                f64::from(at[2]) + 0.5 - eye[2],
            ];
            if d[0] * d[0] + d[1] * d[1] + d[2] * d[2] > RANGE_SQUARED {
                continue;
            }
            let [x, y, z] = at.map(f64::from);
            match class {
                UP if effects.roll(UP_RATE) => {
                    effects.spawn_id(ID_BUBBLE_UP, [x + 0.5, y, z + 0.5]);
                    let (a, b, c) = (effects.signed(), effects.unit(), effects.signed());
                    effects.spawn_id(ID_BUBBLE_UP, [x + 0.5 + a * 0.5, y + b, z + 0.5 + c * 0.5]);
                }
                DOWN if effects.roll(DOWN_RATE) => {
                    effects.spawn_id(ID_CURRENT_DOWN, [x + 0.5, y + 0.8, z]);
                }
                BUSH if night && effects.roll(BUSH_RATE) => {
                    let (a, b, c) = (effects.signed(), effects.unit(), effects.signed());
                    effects.spawn_id(
                        ID_FIREFLY,
                        [x + 0.5 + a * 5.0, y + b * 5.0, z + 0.5 + c * 5.0],
                    );
                }
                _ => {}
            }
        }
    }
}

/// Whether `time` of day (ticks) is night for the firefly bush.
pub fn is_night(time: f64) -> bool {
    let t = time.rem_euclid(24000.0);
    (13000.0..23000.0).contains(&t)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn night_is_between_13000_and_23000() {
        assert!(!is_night(12999.0));
        assert!(is_night(13000.0));
        assert!(is_night(22999.0));
        assert!(!is_night(23000.0));
        assert!(is_night(24000.0 * 7.0 + 18000.0));
    }

    #[test]
    fn the_emitter_types_exist() {
        let mut effects = Effects::new(5);
        for id in [ID_BUBBLE_UP, ID_CURRENT_DOWN, ID_FIREFLY] {
            effects.spawn_id(id, [0.5, 64.0, 0.5]);
        }
        assert_eq!(effects.particles().len(), 3);
    }
}
