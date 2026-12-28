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
enum Place {
    Middle,
    Bottom,
    /// The block's own whole coordinates.
    Corner,
}

/// One kind of noise. Volume and pitch are the least value and the width of the even spread above
/// it.
#[derive(Debug, PartialEq)]
pub struct Kind {
    event: &'static str,
    chance: f64,
    volume: [f32; 2],
    pitch: [f32; 2],
    place: Place,
    category: Category,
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
const WET_GHAST: Kind = Kind {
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

impl Kind {
    /// One pick of the block at `at`.
    pub fn pick(&self, effects: &mut Effects, at: [i32; 3], noises: &mut Vec<Noise>) {
        let lift = match self.place {
            Place::Middle => [0.5; 3],
            Place::Bottom => [0.5, 0.0, 0.5],
            Place::Corner => [0.0; 3],
        };
        let place = std::array::from_fn(|i| f64::from(at[i]) + lift[i]);
        self.pick_at(effects, place, noises);
    }

    /// One pick, sounding at a place of its own.
    pub fn pick_at(&self, effects: &mut Effects, at: [f64; 3], noises: &mut Vec<Noise>) {
        if !effects.roll(self.chance) {
            return;
        }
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
