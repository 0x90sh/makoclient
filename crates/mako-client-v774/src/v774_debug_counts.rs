//! What the debug screen counts: chunks, entities, particles, how hard the place is and how high
//! the column under the player reaches.
//!
//! The lines are the real client's with every entry on (`1.21.11-shots-debug-options`,
//! `entries_all`, oracle run 52139258582). What the letters stand for is on the Minecraft Wiki
//! ("Debug screen").

use mako_audio::MAX_VOICES;
use mako_physics_v774::{BlockKind, BlockPhysicsTable};
use mako_world_v774::{BlockRegistry, Section, World};

use crate::v774_weather::stops_rain;

/// `C: 18/26136 (s) D: 16, pC: 000, pU: 00, aB: 04`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ChunkCounts {
    /// Sections in the picture.
    pub drawn: u32,
    /// Render distance in chunks and the sections one above the other in this world.
    pub distance: u32,
    pub tall: u32,
    /// Sections that wait to be built, built ones on their way to the graphics card, and threads
    /// that build.
    pub waiting: usize,
    pub uploads: usize,
    pub builders: usize,
}

impl ChunkCounts {
    pub fn line(self) -> String {
        // The recorded 26136 sections are 33 x 33 columns of 24 at 16 chunks.
        let across = self.distance * 2 + 1;
        format!(
            "C: {}/{} (s) D: {}, pC: {:03}, pU: {:02}, aB: {:02}",
            self.drawn,
            across * across * self.tall,
            self.distance,
            self.waiting,
            self.uploads,
            self.builders
        )
    }
}

/// `E: 0/1, SD: 12`: all entities with the player and the simulation distance. The first number is
/// 0 in every real picture, also in those with cows and a zombie in view (`l03_counts`, oracle run
/// 52340086864).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct EntityCounts {
    pub all: usize,
    pub simulation: i32,
}

impl EntityCounts {
    pub fn line(self) -> String {
        format!("E: 0/{}, SD: {}", self.all, self.simulation)
    }
}

/// How far from the player chunks count for the mobs that may spawn: 17 x 17 of them, the 289 of
/// the real line.
const SPAWN_CHUNKS: u32 = 8;

/// `SC: 289, M: 0, C: 2, A: 3, A: 4, U: 5, W: 6, W: 7, M: 0`: the chunks around the player and the
/// mobs of each spawn category (`l03_counts`: zombie, cows, bats, axolotls, glow squid, squid,
/// cod). The last one, for everything else, stays 0 beside a villager and an armour stand. The
/// zombie was one that never goes away, which the real line leaves out; only the server knows it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SpawnCounts {
    pub chunks: usize,
    pub mobs: [usize; 7],
}

impl SpawnCounts {
    pub fn of(world: &World, x: i32, z: i32) -> Self {
        let (cx, cz) = (x >> 4, z >> 4);
        let near =
            |&(x, z): &(i32, i32)| x.abs_diff(cx) <= SPAWN_CHUNKS && z.abs_diff(cz) <= SPAWN_CHUNKS;
        let mut mobs = [0; 7];
        for entity in world.entities.iter() {
            let kind = world.entity_kind_name(entity.kind);
            if let Some(category) = kind.and_then(spawn_category) {
                mobs[category] += 1;
            }
        }
        Self {
            chunks: world.column_positions().filter(near).count(),
            mobs,
        }
    }

    pub fn line(self) -> String {
        let [monsters, creatures, bats, axolotls, glow_squid, squid, fish] = self.mobs;
        format!(
            "SC: {}, M: {monsters}, C: {creatures}, A: {bats}, A: {axolotls}, U: {glow_squid}, \
             W: {squid}, W: {fish}, M: 0",
            self.chunks
        )
    }
}

/// The place in the line of the kinds that a mob cap counts (the Minecraft Wiki, "Mob spawning").
fn spawn_category(kind: &str) -> Option<usize> {
    Some(match kind.strip_prefix("minecraft:").unwrap_or(kind) {
        "blaze" | "bogged" | "breeze" | "camel_husk" | "cave_spider" | "creaking" | "creeper"
        | "drowned" | "elder_guardian" | "ender_dragon" | "enderman" | "endermite" | "evoker"
        | "ghast" | "giant" | "guardian" | "hoglin" | "husk" | "illusioner" | "magma_cube"
        | "parched" | "phantom" | "piglin" | "piglin_brute" | "pillager" | "ravager"
        | "shulker" | "silverfish" | "skeleton" | "slime" | "spider" | "stray" | "vex"
        | "vindicator" | "warden" | "witch" | "wither" | "wither_skeleton" | "zoglin"
        | "zombie" | "zombie_horse" | "zombie_nautilus" | "zombie_villager"
        | "zombified_piglin" => 0,
        "allay" | "armadillo" | "bee" | "camel" | "cat" | "chicken" | "cow" | "donkey" | "fox"
        | "frog" | "goat" | "happy_ghast" | "horse" | "llama" | "mooshroom" | "mule" | "ocelot"
        | "panda" | "parrot" | "pig" | "polar_bear" | "rabbit" | "sheep" | "skeleton_horse"
        | "sniffer" | "strider" | "tadpole" | "trader_llama" | "turtle" | "wandering_trader"
        | "wolf" => 1,
        "bat" => 2,
        "axolotl" => 3,
        "glow_squid" => 4,
        "dolphin" | "nautilus" | "squid" => 5,
        "cod" | "pufferfish" | "salmon" | "tropical_fish" => 6,
        _ => return None,
    })
}

/// How hard a place is and how much of that counts for what mobs wear and do.
///
/// The Minecraft Wiki's formula ("Difficulty", regional and clamped regional difficulty). `day` is
/// the day time in ticks since the world began, `inhabited` how long players were in the chunk,
/// `moon` how full the moon is, 0 to 1.
pub fn local_difficulty(level: i32, day: i64, inhabited: i64, moon: f32) -> (f32, f32) {
    if level <= 0 {
        return (0.0, 0.0);
    }
    let old = ((day - 72_000) as f32 / 1_440_000.0).clamp(0.0, 1.0) * 0.25;
    let mut lived = (inhabited as f32 / 3_600_000.0).clamp(0.0, 1.0);
    if level < 3 {
        lived *= 0.75;
    }
    lived += (moon * 0.25).min(old);
    if level == 1 {
        lived *= 0.5;
    }
    let regional = level as f32 * (0.75 + old + lived);
    (regional, ((regional - 2.0) / 2.0).clamp(0.0, 1.0))
}

/// How full the moon is on the day of `time`: full on the first, new on the fifth of eight (the
/// Minecraft Wiki, "Moon").
pub fn moon_fullness(time: i64) -> f32 {
    let day = time.div_euclid(24_000).rem_euclid(8) as f32;
    (day - 4.0).abs() / 4.0
}

/// `Local Difficulty: 1.50 // 0.00 (Day 0)`.
pub fn difficulty_line((regional, clamped): (f32, f32), day: i64) -> String {
    // A half goes up: 0.125 shows as 0.13.
    let [regional, clamped] = [regional, clamped].map(|v| (v * 100.0 + 0.5).floor() / 100.0);
    format!(
        "Local Difficulty: {regional:.2} // {clamped:.2} (Day {})",
        day.div_euclid(24_000)
    )
}

/// `Sounds: 0/247 + 0/8` with the limit of our mixer, which samples and streams share. The real
/// line goes on with the mood that brings the cave sounds; there is none here yet.
pub fn sound_line([samples, streams]: [u32; 2]) -> String {
    format!("Sounds: {samples}/{MAX_VOICES} + {streams}/{MAX_VOICES}")
}

/// The highest block of a column each rule counts; one below the world when there is none.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Heights {
    pub surface: i32,
    pub floor: i32,
    pub motion: i32,
    pub motion_no_leaves: i32,
}

/// What a block is to the four rules.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Counted {
    pub surface: bool,
    pub floor: bool,
    pub motion: bool,
    pub leaves: bool,
}

impl Counted {
    /// Water and lava are no floor, leaves with water in them are (`l02_heights`, oracle run
    /// 52340086864).
    pub fn of(registry: &BlockRegistry, table: &BlockPhysicsTable, state: u32) -> Self {
        let kind = table.get(registry, state).kind;
        let motion = stops_rain(kind);
        let fluid = matches!(
            kind,
            BlockKind::Water
                | BlockKind::Lava
                | BlockKind::BubbleColumnUp
                | BlockKind::BubbleColumnDown
        );
        Self {
            surface: !registry.is_air(state),
            floor: motion && !fluid,
            motion,
            leaves: registry
                .block_name(state)
                .is_some_and(|name| name.ends_with("_leaves")),
        }
    }
}

impl Heights {
    pub fn of(world: &World, x: i32, z: i32, rule: impl Fn(u32) -> Counted) -> Option<Self> {
        let column = world.column(x >> 4, z >> 4)?;
        let min_y = world.dimension.min_y;
        let (lx, lz) = ((x & 15) as usize, (z & 15) as usize);
        let mut found = [None; 4];
        for (index, section) in column.sections.iter().enumerate().rev() {
            let base = min_y + index as i32 * 16;
            // The top layer speaks for a section of one block.
            let layers = if let Section::Uniform(_) = section {
                15..16
            } else {
                0..16
            };
            for ly in layers.rev() {
                let counted = rule(section.get(lx, ly, lz));
                let hits = [
                    counted.surface,
                    counted.floor,
                    counted.motion,
                    counted.motion && !counted.leaves,
                ];
                for (found, _) in found.iter_mut().zip(hits).filter(|(_, hit)| *hit) {
                    found.get_or_insert(base + ly as i32);
                }
                if found.iter().all(Option::is_some) {
                    break;
                }
            }
        }
        let [surface, floor, motion, motion_no_leaves] =
            found.map(|height| height.unwrap_or(min_y - 1));
        Some(Self {
            surface,
            floor,
            motion,
            motion_no_leaves,
        })
    }

    /// The client's heights and, `own_server`, the same for the server; another one's are unknown.
    pub fn lines(self, own_server: bool) -> [String; 2] {
        let Self {
            surface: s,
            floor: o,
            motion: m,
            motion_no_leaves: ml,
        } = self;
        let server = if own_server {
            format!("SH S: {s} O: {o} M: {m} ML: {ml}")
        } else {
            "SH S: ?? O: ?? M: ?? ML: ??".into()
        };
        [format!("CH S: {s} M: {m} ML: {ml}"), server]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_lines_are_the_recorded_ones() {
        let chunks = ChunkCounts {
            drawn: 18,
            distance: 16,
            tall: 24,
            builders: 4,
            ..ChunkCounts::default()
        };
        assert_eq!(
            chunks.line(),
            "C: 18/26136 (s) D: 16, pC: 000, pU: 00, aB: 04"
        );
        let entities = EntityCounts {
            all: 1,
            simulation: 12,
        };
        assert_eq!(entities.line(), "E: 0/1, SD: 12");
        let mobs = SpawnCounts {
            chunks: 289,
            mobs: [0, 2, 3, 4, 5, 6, 7],
        };
        assert_eq!(
            mobs.line(),
            "SC: 289, M: 0, C: 2, A: 3, A: 4, U: 5, W: 6, W: 7, M: 0"
        );
        let normal = local_difficulty(2, 6_000, 0, 1.0);
        assert_eq!(
            difficulty_line(normal, 6_000),
            "Local Difficulty: 1.50 // 0.00 (Day 0)"
        );
        // `l03_counts`, oracle run 52340086864: hard, easy on day 10, hard on day 70, peaceful.
        for (level, day, line) in [
            (3, 6_000, "2.25 // 0.13 (Day 0)"),
            (1, 240_006, "0.79 // 0.00 (Day 10)"),
            (3, 1_680_006, "3.38 // 0.69 (Day 70)"),
            (0, 18_000, "0.00 // 0.00 (Day 0)"),
        ] {
            let hard = local_difficulty(level, day, 0, moon_fullness(day));
            let whole = format!("Local Difficulty: {line}");
            assert_eq!(difficulty_line(hard, day), whole);
        }
        let heights = Heights {
            surface: 3,
            floor: 3,
            motion: 3,
            motion_no_leaves: 3,
        };
        assert_eq!(
            heights.lines(true),
            ["CH S: 3 M: 3 ML: 3", "SH S: 3 O: 3 M: 3 ML: 3"]
        );
    }

    #[test]
    fn a_peaceful_world_is_not_hard() {
        assert_eq!(local_difficulty(0, 2_000_000, 4_000_000, 1.0), (0.0, 0.0));
        // The most there is, on hard: 3 x (0.75 + 0.25 + 1 + 0.25).
        let (regional, clamped) = local_difficulty(3, 2_000_000, 4_000_000, 1.0);
        assert!((regional - 6.75).abs() < 1e-5);
        assert_eq!(clamped, 1.0);
    }
}
