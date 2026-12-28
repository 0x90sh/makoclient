//! Particles the client makes by itself around some mobs and lit TNT, every tick and without a
//! packet. Kinds, numbers, places and speeds are read off the real client (`1.21.11-particles-mobs`,
//! run 52193580171, 399 ticks of each). The other mobs recorded there make none.

use mako_world_v774::sizes::entity_size;
use mako_world_v774::{Motions, World};

use crate::v774_effects::Effects;

const ID_GLOW: i32 = 98;
const ID_LARGE_SMOKE: i32 = 53;
const ID_MYCELIUM: i32 = 55;
const ID_PORTAL: i32 = 58;
const ID_SMOKE: i32 = 60;

/// The middles of the wither's three heads from its feet, side and height, and how far its smoke
/// spreads around them.
const WITHER_HEADS: [[f64; 2]; 3] = [[0.0, 3.0], [1.3, 2.2], [-1.3, 2.2]];
const WITHER_SPREAD: f64 = 0.3;

/// The phantom's wing tips: how far to the side, their middle height, how far they swing, and how
/// far their beat gets in a tick.
const WING_SIDE: f64 = 1.332;
const WING_HEIGHT: f64 = 0.375;
const WING_SWING: f64 = 0.5625;
const WING_RATE: f64 = 0.13;

/// One tick of every mob that has particles of its own, where its body shows: a few ticks behind the
/// server's last word.
pub fn tick(world: &World, motions: &Motions, effects: &mut Effects, game_time: i64) {
    for entity in world.entities.iter() {
        let Some(name) = world.entity_kind_name(entity.kind) else {
            continue;
        };
        let name = name.trim_start_matches("minecraft:");
        let (feet, yaw) = motions
            .sample(entity.id)
            .map_or((entity.position, entity.yaw), |pose| {
                (pose.position, pose.body_yaw)
            });
        make(name, feet, yaw, game_time, effects);
    }
}

fn make(name: &str, feet: [f64; 3], yaw: f32, game_time: i64, effects: &mut Effects) {
    let [x, y, z] = feet;
    let (width, height) = entity_size(name).map_or((0.0, 0.0), |size| {
        (f64::from(size.width), f64::from(size.height))
    });
    // A place in the body, `share` of its width to all sides.
    let inside = |effects: &mut Effects, share: f64| {
        [
            x + (effects.unit() - 0.5) * width * share,
            y + effects.unit() * height,
            z + (effects.unit() - 0.5) * width * share,
        ]
    };
    match name {
        "enderman" | "endermite" => {
            let lift = if name == "enderman" { -0.25 } else { 0.0 };
            for _ in 0..2 {
                let [x, y, z] = inside(effects, 1.0);
                let speed = [
                    (effects.unit() - 0.5) * 2.0,
                    -effects.unit(),
                    (effects.unit() - 0.5) * 2.0,
                ];
                effects.spawn_id(ID_PORTAL, [x, y + lift, z], speed);
            }
        }
        "blaze" => {
            for _ in 0..2 {
                let at = inside(effects, 1.0);
                effects.spawn_id(ID_LARGE_SMOKE, at, [0.0; 3]);
            }
        }
        // Seen from more than 32 blocks away too.
        "glow_squid" => {
            let at = inside(effects, 1.2);
            effects.spawn_id_always(ID_GLOW, at, [0.0; 3]);
        }
        "wither" => {
            let (sin, cos) = f64::from(yaw).to_radians().sin_cos();
            for [side, up] in WITHER_HEADS {
                let at = [x + side * cos, y + up, z + side * sin]
                    .map(|middle| middle + effects.gaussian() * WITHER_SPREAD);
                effects.spawn_id(ID_SMOKE, at, [0.0; 3]);
            }
        }
        "phantom" => {
            let (sin, cos) = f64::from(yaw).to_radians().sin_cos();
            let beat = (game_time as f64 * WING_RATE).cos();
            for side in [WING_SIDE, -WING_SIDE] {
                let at = [
                    x + side * cos,
                    y + WING_HEIGHT + WING_SWING * beat,
                    z + side * sin,
                ];
                effects.spawn_id(ID_MYCELIUM, at, [0.0; 3]);
            }
        }
        "tnt" => effects.spawn_id(ID_SMOKE, [x, y + 0.5, z], [0.0; 3]),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 399 ticks at the origin: how many particles, and the lowest and highest place.
    fn seen(name: &str) -> (usize, [f64; 3], [f64; 3]) {
        let mut effects = Effects::new(7);
        let (mut count, mut low, mut high) = (0, [f64::MAX; 3], [f64::MIN; 3]);
        for tick in 0..399 {
            effects.clear();
            make(name, [0.0; 3], 0.0, tick, &mut effects);
            count += effects.particles().len();
            for particle in effects.particles() {
                for axis in 0..3 {
                    low[axis] = low[axis].min(particle.pos[axis]);
                    high[axis] = high[axis].max(particle.pos[axis]);
                }
            }
        }
        (count, low, high)
    }

    /// Next to what the real client did in as many ticks.
    #[test]
    fn mobs_make_the_particles_the_real_client_makes() {
        for (name, count, low, high, near) in [
            ("enderman", 798, [-0.3, -0.25, -0.3], [0.3, 2.65, 0.3], 0.03),
            ("endermite", 798, [-0.2, 0.0, -0.2], [0.2, 0.3, 0.2], 0.03),
            ("blaze", 798, [-0.3, 0.0, -0.3], [0.3, 1.8, 0.3], 0.03),
            (
                "glow_squid",
                399,
                [-0.48, 0.0, -0.48],
                [0.48, 0.8, 0.48],
                0.03,
            ),
            ("phantom", 798, [-1.33, -0.19, 0.0], [1.33, 0.94, 0.0], 0.01),
            ("tnt", 399, [0.0, 0.5, 0.0], [0.0, 0.5, 0.0], 0.001),
            // Spread without an edge.
            (
                "wither",
                1197,
                [-2.07, 1.31, -0.94],
                [2.49, 3.94, 1.05],
                0.6,
            ),
        ] {
            let ours = seen(name);
            assert_eq!(ours.0, count, "{name}");
            for axis in 0..3 {
                assert!((ours.1[axis] - low[axis]).abs() < near, "{name} {ours:?}");
                assert!((ours.2[axis] - high[axis]).abs() < near, "{name} {ours:?}");
            }
        }
        for name in [
            "ghast", "allay", "axolotl", "squid", "vex", "sniffer", "dolphin",
        ] {
            assert_eq!(seen(name).0, 0, "{name}");
        }
    }
}
