//! The sounds blocks around the player make by themselves, without a packet: fire, furnaces,
//! liquids, portals and the like.
//!
//! The sampler of `v774_ambient` picks the blocks; how often a pick sounds, how loud, how high and
//! where was counted in recordings of the real client (`1.21.11-block-noises`, runs 52216157639
//! and 52212870602).

use mako_audio::Category;
use mako_world_v774::BlockRegistry;

use crate::v774_effects::Effects;

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Place {
    Middle,
    Bottom,
    /// The block's own whole coordinates.
    Corner,
}

/// One kind of noise. Volume and pitch are the least value and the width of the even spread above
/// it.
#[derive(Debug, PartialEq)]
pub struct Kind {
    pub(crate) event: &'static str,
    pub(crate) chance: f64,
    pub(crate) volume: [f32; 2],
    pub(crate) pitch: [f32; 2],
    pub(crate) place: Place,
    pub(crate) category: Category,
}

/// A sound to start this tick.
#[derive(Debug, Clone, PartialEq)]
pub struct Noise {
    pub event: &'static str,
    pub at: [f64; 3],
    pub volume: f32,
    pub pitch: f32,
    pub category: Category,
}

const FIRE: Kind = Kind {
    event: "block.fire.ambient",
    chance: 1.0 / 24.0,
    volume: [1.0, 1.0],
    pitch: [0.3, 0.7],
    place: Place::Middle,
    category: Category::Block,
};
const CAMPFIRE: Kind = Kind {
    event: "block.campfire.crackle",
    chance: 0.1,
    volume: [0.5, 1.0],
    pitch: [0.6, 0.7],
    ..FIRE
};
const FURNACE: Kind = Kind {
    event: "block.furnace.fire_crackle",
    chance: 0.1,
    volume: [1.0, 0.0],
    pitch: [1.0, 0.0],
    place: Place::Bottom,
    category: Category::Block,
};
const BLAST_FURNACE: Kind = Kind {
    event: "block.blastfurnace.fire_crackle",
    ..FURNACE
};
const SMOKER: Kind = Kind {
    event: "block.smoker.smoke",
    ..FURNACE
};
const RESPAWN_ANCHOR: Kind = Kind {
    event: "block.respawn_anchor.ambient",
    chance: 0.01,
    place: Place::Middle,
    ..FURNACE
};
const NETHER_PORTAL: Kind = Kind {
    event: "block.portal.ambient",
    chance: 0.01,
    volume: [0.5, 0.0],
    pitch: [0.8, 0.4],
    ..FIRE
};
pub(crate) const WET_GHAST: Kind = Kind {
    event: "block.dried_ghast.ambient_water",
    chance: 1.0 / 40.0,
    place: Place::Middle,
    ..FURNACE
};
const FLOWING_WATER: Kind = Kind {
    event: "block.water.ambient",
    chance: 1.0 / 64.0,
    volume: [0.75, 0.25],
    pitch: [0.5, 1.0],
    place: Place::Middle,
    category: Category::Ambient,
};
const BUBBLES_UP: Kind = Kind {
    event: "block.bubble_column.upwards_ambient",
    chance: 0.005,
    volume: [0.2, 0.2],
    pitch: [0.9, 0.15],
    place: Place::Corner,
    category: Category::Block,
};
const BUBBLES_DOWN: Kind = Kind {
    event: "block.bubble_column.whirlpool_ambient",
    ..BUBBLES_UP
};
/// Only lava with air above it.
pub const LAVA: Kind = Kind {
    event: "block.lava.ambient",
    category: Category::Ambient,
    ..BUBBLES_UP
};
/// With each spark, where the spark starts.
pub const LAVA_POP: Kind = Kind {
    event: "block.lava.pop",
    chance: 1.0,
    ..LAVA
};
/// Every burning wick by itself, half a block up and to both sides of it.
pub const CANDLE: Kind = Kind {
    event: "block.candle.ambient",
    chance: 0.17,
    ..FIRE
};
const WICK_OFFSET: f64 = 0.5;
/// Every tick, not only when the sampler picks it: 843 times in 43,167 ticks of a spawner.
const TRIAL_SPAWNER: Kind = Kind {
    event: "block.trial_spawner.ambient",
    chance: 0.02,
    volume: [0.75, 0.25],
    pitch: [0.5, 1.0],
    place: Place::Middle,
    category: Category::Block,
};
const OMINOUS_TRIAL_SPAWNER: Kind = Kind {
    event: "block.trial_spawner.ambient_ominous",
    ..TRIAL_SPAWNER
};

/// A vault that shows an item, every tick: 101 times in 4,586 ticks.
pub const VAULT: Kind = Kind {
    event: "block.vault.ambient",
    ..TRIAL_SPAWNER
};

/// The noise a pick of this block state makes, apart from lava and candles.
pub fn of_state(registry: &BlockRegistry, id: u32) -> Option<&'static Kind> {
    let property = |key| registry.property(id, key);
    let lit = property("lit") == Some("true");
    Some(match registry.short_name(id)? {
        "fire" | "soul_fire" => &FIRE,
        "campfire" | "soul_campfire" if lit => &CAMPFIRE,
        "furnace" if lit => &FURNACE,
        "blast_furnace" if lit => &BLAST_FURNACE,
        "smoker" if lit => &SMOKER,
        "respawn_anchor" if property("charges") != Some("0") => &RESPAWN_ANCHOR,
        "nether_portal" => &NETHER_PORTAL,
        "dried_ghast" if property("waterlogged") == Some("true") => &WET_GHAST,
        // Neither a source (0) nor falling water (8).
        "water" if property("level").is_some_and(|level| !matches!(level, "0" | "8")) => {
            &FLOWING_WATER
        }
        "bubble_column" if property("drag") == Some("true") => &BUBBLES_DOWN,
        "bubble_column" => &BUBBLES_UP,
        _ => return None,
    })
}

/// The noise of a trial spawner that waits for players or fights them.
pub fn of_spawner(registry: &BlockRegistry, id: u32) -> Option<&'static Kind> {
    if !matches!(
        registry.property(id, "trial_spawner_state"),
        Some("waiting_for_players" | "active")
    ) {
        return None;
    }
    Some(if registry.property(id, "ominous") == Some("true") {
        &OMINOUS_TRIAL_SPAWNER
    } else {
        &TRIAL_SPAWNER
    })
}

impl Kind {
    /// One pick of the block at `at`.
    pub fn pick(&self, effects: &mut Effects, at: [i32; 3], noises: &mut Vec<Noise>) {
        self.pick_at(effects, self.place_in(at), noises);
    }

    pub(crate) fn place_in(&self, at: [i32; 3]) -> [f64; 3] {
        let lift = match self.place {
            Place::Middle => [0.5; 3],
            Place::Bottom => [0.5, 0.0, 0.5],
            Place::Corner => [0.0; 3],
        };
        std::array::from_fn(|i| f64::from(at[i]) + lift[i])
    }

    /// One pick, sounding at a place of its own.
    pub fn pick_at(&self, effects: &mut Effects, at: [f64; 3], noises: &mut Vec<Noise>) {
        if effects.roll(self.chance) {
            self.sound(effects, at, noises);
        }
    }

    pub(crate) fn sound(&self, effects: &mut Effects, at: [f64; 3], noises: &mut Vec<Noise>) {
        let mut spread = |[least, width]: [f32; 2]| {
            if width == 0.0 {
                least
            } else {
                least + effects.unit() as f32 * width
            }
        };
        noises.push(Noise {
            event: self.event,
            at,
            volume: spread(self.volume),
            pitch: spread(self.pitch),
            category: self.category,
        });
    }
}

/// One pick of a burning wick at `wick`.
pub fn pick_wick(effects: &mut Effects, wick: [f64; 3], noises: &mut Vec<Noise>) {
    CANDLE.pick_at(effects, wick.map(|v| v + WICK_OFFSET), noises);
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    const REPORT: &[u8] = br#"{
        "minecraft:air": {"states": [{"id": 0, "default": true}]},
        "minecraft:fire": {"states": [{"id": 1, "default": true}]},
        "minecraft:campfire": {"states": [
            {"id": 2, "default": true, "properties": {"lit": "true"}},
            {"id": 3, "properties": {"lit": "false"}}]},
        "minecraft:furnace": {"states": [
            {"id": 4, "properties": {"lit": "true"}},
            {"id": 5, "default": true, "properties": {"lit": "false"}}]},
        "minecraft:respawn_anchor": {"states": [
            {"id": 6, "default": true, "properties": {"charges": "0"}},
            {"id": 7, "properties": {"charges": "1"}}]},
        "minecraft:water": {"states": [
            {"id": 8, "default": true, "properties": {"level": "0"}},
            {"id": 9, "properties": {"level": "3"}},
            {"id": 10, "properties": {"level": "8"}}]},
        "minecraft:dried_ghast": {"states": [
            {"id": 11, "default": true, "properties": {"waterlogged": "false"}},
            {"id": 12, "properties": {"waterlogged": "true"}}]},
        "minecraft:bubble_column": {"states": [
            {"id": 13, "default": true, "properties": {"drag": "true"}},
            {"id": 14, "properties": {"drag": "false"}}]},
        "minecraft:magma_block": {"states": [{"id": 15, "default": true}]}
    }"#;

    #[test]
    fn only_the_states_that_were_heard_make_a_noise() {
        let registry = BlockRegistry::from_blocks_report(REPORT).unwrap();
        let event = |id| of_state(&registry, id).map(|kind| kind.event);
        let heard: Vec<_> = (0..=15).filter_map(|id| Some((id, event(id)?))).collect();
        assert_eq!(
            heard,
            [
                (1, "block.fire.ambient"),
                (2, "block.campfire.crackle"),
                (4, "block.furnace.fire_crackle"),
                (7, "block.respawn_anchor.ambient"),
                (9, "block.water.ambient"),
                (12, "block.dried_ghast.ambient_water"),
                (13, "block.bubble_column.whirlpool_ambient"),
                (14, "block.bubble_column.upwards_ambient"),
            ]
        );
    }

    fn picks(kind: &Kind, picks: usize) -> Vec<Noise> {
        let mut effects = Effects::new(7);
        let mut noises = Vec::new();
        for _ in 0..picks {
            kind.pick(&mut effects, [3, 64, -5], &mut noises);
        }
        noises
    }

    /// The share of picks that sounded in the recordings, and its two standard deviations.
    #[test]
    fn a_pick_sounds_as_often_as_in_the_recordings() {
        for (kind, heard, of) in [
            (&FIRE, 784, 18_809),
            (&CAMPFIRE, 2_559, 25_450),
            (&RESPAWN_ANCHOR, 192, 19_367),
            (&FLOWING_WATER, 94, 6_733),
            (&LAVA, 35, 7_208),
            (&WET_GHAST, 157, 6_879),
            (&CANDLE, 9_212, 55_080),
            (&TRIAL_SPAWNER, 843, 43_167),
        ] {
            let real = f64::from(heard) / f64::from(of);
            let ours = picks(kind, 200_000).len() as f64 / 200_000.0;
            let room = 2.0 * (real * (1.0 - real) / f64::from(of)).sqrt() + 0.002;
            assert!(
                (ours - real).abs() < room,
                "{}: {ours} against {real}",
                kind.event
            );
        }
    }

    #[test]
    fn volume_pitch_and_place_are_the_measured_ones() {
        let range = |values: Vec<f32>| {
            let least = values.iter().copied().fold(f32::MAX, f32::min);
            (least, values.iter().copied().fold(f32::MIN, f32::max))
        };
        for (kind, volume, pitch, at) in [
            (&FIRE, (1.0, 2.0), (0.3, 1.0), [3.5, 64.5, -4.5]),
            (&CAMPFIRE, (0.5, 1.5), (0.6, 1.3), [3.5, 64.5, -4.5]),
            (&FURNACE, (1.0, 1.0), (1.0, 1.0), [3.5, 64.0, -4.5]),
            (&NETHER_PORTAL, (0.5, 0.5), (0.8, 1.2), [3.5, 64.5, -4.5]),
            (&FLOWING_WATER, (0.75, 1.0), (0.5, 1.5), [3.5, 64.5, -4.5]),
            (&LAVA, (0.2, 0.4), (0.9, 1.05), [3.0, 64.0, -5.0]),
        ] {
            let noises = picks(kind, 400_000);
            assert!(noises.iter().all(|noise| noise.at == at), "{}", kind.event);
            for (got, want) in [
                (
                    range(noises.iter().map(|noise| noise.volume).collect()),
                    volume,
                ),
                (
                    range(noises.iter().map(|noise| noise.pitch).collect()),
                    pitch,
                ),
            ] {
                assert!(
                    got.0 >= want.0
                        && got.1 <= want.1
                        && got.0 - want.0 < 0.02
                        && want.1 - got.1 < 0.02,
                    "{}: {got:?} against {want:?}",
                    kind.event
                );
            }
        }
    }
}
