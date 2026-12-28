//! Particles the client makes by itself around some mobs and lit TNT, every tick and without a
//! packet. Kinds, numbers, places and speeds are read off the real client (`1.21.11-particles-mobs`,
//! run 52193580171, 399 ticks of each). The other mobs recorded there make none. Invisible mobs make
//! the same, and babies, scaled ones and large phantoms make them in their own size (run 52304325572).

use mako_protocol::v774::metadata::EntityDataValue;
use mako_world_v774::sizes::{baby_hitbox_scale, baby_metadata_index, entity_size};
use mako_world_v774::{Entity, World};

use crate::v774_effects::Effects;
use crate::v774_game::entities::EntitiesV774Client;

/// The mobs `make` has something for.
const MAKERS: [&str; 7] = [
    "enderman",
    "endermite",
    "blaze",
    "glow_squid",
    "wither",
    "phantom",
    "tnt",
];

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
/// far their beat gets in a tick. Every phantom is `WING_AHEAD` ticks further than the one before it:
/// five that came at different ticks, and the wings of three with known numbers (runs 52115108719 and
/// 52117287179) fit to 0.0001.
const WING_SIDE: f64 = 1.332;
const WING_HEIGHT: f64 = 0.375;
const WING_SWING: f64 = 0.5625;
const WING_RATE: f64 = 0.13;
const WING_AHEAD: f64 = 3.0;

/// The body the particles come from.
struct Body {
    feet: [f64; 3],
    yaw: f32,
    /// How many times as large as a grown mob of its kind it is.
    grown: f64,
    /// Where a phantom's wings are, in radians.
    beat: f64,
}

/// One tick of every mob that has particles of its own, where its body shows: a few ticks behind the
/// server's last word.
pub fn tick(world: &World, entities: &EntitiesV774Client, effects: &mut Effects) {
    for entity in world.entities.iter() {
        let Some(name) = world
            .entity_kind_name(entity.kind)
            .filter(|name| MAKERS.contains(&name.trim_start_matches("minecraft:")))
        else {
            continue;
        };
        let pose = entities.motions.sample(entity.id);
        let age = pose.as_ref().map_or(0.0, |pose| f64::from(pose.age));
        let (feet, yaw) = pose.map_or((entity.position, entity.yaw), |pose| {
            (pose.position, pose.body_yaw)
        });
        let body = Body {
            feet,
            yaw,
            grown: f64::from(entities.attribute_scale(entity) * own_size(name, entity)),
            beat: (age + f64::from(entity.id) * WING_AHEAD) * WING_RATE,
        };
        make(name.trim_start_matches("minecraft:"), &body, effects);
    }
}

/// The size of a baby and of a phantom next to a plain one: a phantom of size 4 is 1.6 times as large.
fn own_size(name: &str, entity: &Entity) -> f32 {
    if name == "minecraft:phantom"
        && let Some(EntityDataValue::Int(size)) = entity.metadata.get(&16)
    {
        return 1.0 + 0.15 * (*size).clamp(0, 64) as f32;
    }
    let young = baby_metadata_index(name).and_then(|index| entity.metadata.get(&index));
    match young {
        Some(EntityDataValue::Boolean(true)) => baby_hitbox_scale(name),
        _ => 1.0,
    }
}

fn make(name: &str, body: &Body, effects: &mut Effects) {
    let &Body {
        feet: [x, y, z],
        yaw,
        grown,
        beat,
    } = body;
    let (width, height) = entity_size(name).map_or((0.0, 0.0), |size| {
        (
            f64::from(size.width) * grown,
            f64::from(size.height) * grown,
        )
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
                let (side, up) = (side * grown, up * grown);
                let at = [x + side * cos, y + up, z + side * sin]
                    .map(|middle| middle + effects.gaussian() * WITHER_SPREAD * grown);
                effects.spawn_id(ID_SMOKE, at, [0.0; 3]);
            }
        }
        "phantom" => {
            let (sin, cos) = f64::from(yaw).to_radians().sin_cos();
            let up = (WING_HEIGHT + WING_SWING * beat.cos()) * grown;
            for side in [WING_SIDE * grown, -WING_SIDE * grown] {
                let at = [x + side * cos, y + up, z + side * sin];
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
    fn seen(name: &str, grown: f64) -> (usize, [f64; 3], [f64; 3]) {
        let mut effects = Effects::new(7);
        let (mut count, mut low, mut high) = (0, [f64::MAX; 3], [f64::MIN; 3]);
        for tick in 0..399 {
            effects.clear();
            let body = Body {
                feet: [0.0; 3],
                yaw: 0.0,
                grown,
                beat: f64::from(tick) * WING_RATE,
            };
            make(name, &body, &mut effects);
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
            let ours = seen(name, 1.0);
            assert_eq!(ours.0, count, "{name}");
            assert!(MAKERS.contains(&name), "{name}");
            for axis in 0..3 {
                assert!((ours.1[axis] - low[axis]).abs() < near, "{name} {ours:?}");
                assert!((ours.2[axis] - high[axis]).abs() < near, "{name} {ours:?}");
            }
        }
        for name in [
            "ghast", "allay", "axolotl", "squid", "vex", "sniffer", "dolphin",
        ] {
            assert_eq!(seen(name, 1.0).0, 0, "{name}");
        }
    }

    /// Mobs of another size, run 52304325572, `p2_sizes`: half the width, lowest and highest place.
    #[test]
    fn sized_mobs_make_particles_in_their_own_size() {
        for (name, grown, half, low, high) in [
            ("enderman", 2.0, 0.6, -0.25, 5.55),
            ("enderman", 0.5, 0.15, -0.25, 1.2),
            ("blaze", 2.0, 0.6, 0.0, 3.6),
            ("endermite", 3.0, 0.6, 0.0, 0.9),
            ("glow_squid", 0.5, 0.24, 0.0, 0.4),
            ("glow_squid", 2.0, 0.96, 0.0, 1.6),
            ("phantom", 1.6, 2.131, -0.3, 1.5),
        ] {
            let (_, lowest, highest) = seen(name, grown);
            for (ours, real) in [
                (highest[0], half),
                (-lowest[0], half),
                (lowest[1], low),
                (highest[1], high),
            ] {
                assert!((ours - real).abs() < 0.06, "{name} {grown}: {ours} {real}");
            }
        }
    }

    #[test]
    fn babies_and_large_phantoms_have_their_own_size() {
        use mako_protocol::v774::metadata::EntityDataEntry;
        use mako_protocol::v774::metadata::clientbound::SetEntityData;
        let size = |name: &str, value: EntityDataValue| {
            let mut store = mako_world_v774::EntityStore::new();
            store.spawn(&mako_protocol::v774::entities::clientbound::SpawnEntity {
                entity_id: 1,
                uuid: 1,
                kind: 0,
                position: [0.0; 3],
                velocity: mako_protocol::v774::entities::LpVec3([0.0; 3]),
                pitch: 0,
                yaw: 0,
                head_yaw: 0,
                data: 0,
            });
            store.apply_metadata(&SetEntityData {
                entity_id: 1,
                entries: vec![EntityDataEntry { index: 16, value }],
            });
            own_size(name, store.get(1).unwrap())
        };
        assert_eq!(size("minecraft:phantom", EntityDataValue::Int(4)), 1.6);
        assert_eq!(
            size("minecraft:phantom", EntityDataValue::Int(i32::MIN)),
            1.0
        );
        assert!(size("minecraft:phantom", EntityDataValue::Int(i32::MAX)) < 11.0);
        assert_eq!(
            size("minecraft:glow_squid", EntityDataValue::Boolean(true)),
            0.5
        );
        assert_eq!(
            size("minecraft:glow_squid", EntityDataValue::Boolean(false)),
            1.0
        );
        assert_eq!(
            size("minecraft:enderman", EntityDataValue::Boolean(true)),
            1.0
        );
    }
}
