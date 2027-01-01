//! Blocks that need something to hold them: when they look whether it is still there, and what becomes of them
//! then (`1.21.11-supports`). What holds which block is for [`Spot`] to say, which also tells where a player may
//! place one.

use std::ops::RangeInclusive;

use mako_physics_v774::{Direction, Spot, is_covered};
use mako_world_v774::{AIR, BlockRegistry, BlockState};

use super::{Cell, Ground, beside, side_named};

const WALLS: [(Direction, &str); 4] = [
    (Direction::North, "north"),
    (Direction::East, "east"),
    (Direction::South, "south"),
    (Direction::West, "west"),
];
const SIDES: [&str; 6] = ["down", "up", "north", "south", "west", "east"];
/// From this age on a pitcher crop has an upper half.
const PITCHER_IS_TALL: u8 = 3;
const ANY_LIGHT: RangeInclusive<u8> = 0..=15;

/// What holds a block, and with that which changes it looks at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Held {
    /// Nothing, or it stays without it.
    Free,
    /// The neighbour on this side; only a change there counts.
    By(Direction),
    /// Its other half on this side; only a change there counts.
    Half(Direction),
    /// What is below and the half above; only changes there count.
    Door,
    /// What its kind asks for. Every change counts for this one and those that follow.
    Plant,
    Mushroom,
    LowerPlant,
    UpperPlant,
    /// A stem that bends to its fruit on this side.
    Stem(Direction),
    /// A bell between two walls, this side and the other.
    Walls(Direction),
    /// Each of its sides by the neighbour there.
    Sides,
    Vine,
    /// What is below, and on a slope also the block on this side. Plain updates count, shape updates don't.
    Rail(Option<Direction>),
    /// What is below. A shape update from there counts, and every plain update.
    Diode,
}

impl Held {
    pub(super) fn of(registry: &BlockRegistry, state: BlockState) -> Self {
        let Some(name) = registry.short_name(state) else {
            return Self::Free;
        };
        let property = |key: &str| registry.property(state, key);
        let facing = property("facing").and_then(side_named);
        let by = |side: Option<Direction>| side.map_or(Self::Free, Self::By);
        let wall = || by(facing.map(Direction::opposite));
        match name {
            "cake" | "big_dripleaf" | "seagrass" | "soul_fire" => Self::By(Direction::Down),
            "torch" | "soul_torch" | "copper_torch" | "redstone_torch" => Self::By(Direction::Down),
            "spore_blossom" | "hanging_roots" => Self::By(Direction::Up),
            "ladder"
            | "tripwire_hook"
            | "piston_head"
            | "amethyst_cluster"
            | "small_amethyst_bud"
            | "medium_amethyst_bud"
            | "large_amethyst_bud" => wall(),
            "cocoa" => by(facing),
            "bell" => match property("attachment") {
                Some("floor") => Self::By(Direction::Down),
                Some("ceiling") => Self::By(Direction::Up),
                Some("single_wall") => by(facing),
                _ => facing.map_or(Self::Free, Self::Walls),
            },
            "glow_lichen" | "resin_clump" | "sculk_vein" => Self::Sides,
            "vine" => Self::Vine,
            "rail" | "powered_rail" | "detector_rail" | "activator_rail" => {
                let slope = property("shape").and_then(|shape| shape.strip_prefix("ascending_"));
                Self::Rail(slope.and_then(side_named))
            }
            "repeater" | "comparator" | "redstone_wire" => Self::Diode,
            "attached_melon_stem" | "attached_pumpkin_stem" => {
                facing.map_or(Self::Plant, Self::Stem)
            }
            "brown_mushroom" | "red_mushroom" => Self::Mushroom,
            "tall_seagrass" if property("half") == Some("upper") => Self::Half(Direction::Down),
            "tall_seagrass" => Self::Door,
            "pitcher_crop" if property("half") == Some("lower") => {
                let age = property("age").and_then(|age| age.parse().ok());
                if age.is_some_and(|age: u8| age >= PITCHER_IS_TALL) {
                    Self::LowerPlant
                } else {
                    Self::Plant
                }
            }
            "tall_grass" | "large_fern" | "sunflower" | "lilac" | "rose_bush" | "peony"
            | "pitcher_plant" | "small_dripleaf" | "pitcher_crop" => match property("half") {
                Some("upper") => Self::UpperPlant,
                _ => Self::LowerPlant,
            },
            _ if is_low_plant(name) => Self::Plant,
            _ if name.starts_with("potted_") || name.ends_with("_wall_hanging_sign") => Self::Free,
            _ if name.ends_with("_hanging_sign") => Self::By(Direction::Up),
            _ if [
                "_wall_torch",
                "_wall_sign",
                "_wall_banner",
                "_coral_wall_fan",
            ]
            .iter()
            .any(|end| name.ends_with(end))
                || name == "wall_torch" =>
            {
                wall()
            }
            _ if [
                "_sign",
                "_banner",
                "candle_cake",
                "_pressure_plate",
                "_coral",
                "_coral_fan",
            ]
            .iter()
            .any(|end| name.ends_with(end)) =>
            {
                Self::By(Direction::Down)
            }
            _ if name.ends_with("_button") || name == "lever" => match property("face") {
                Some("floor") => Self::By(Direction::Down),
                Some("ceiling") => Self::By(Direction::Up),
                _ => wall(),
            },
            _ if name.ends_with("lantern") => match property("hanging") {
                Some("true") => Self::By(Direction::Up),
                Some(_) => Self::By(Direction::Down),
                None => Self::Free,
            },
            _ if name.ends_with("_door") => match property("half") {
                Some("upper") => Self::Half(Direction::Down),
                _ => Self::Door,
            },
            _ if name.ends_with("_bed") => {
                let other = match property("part") {
                    Some("foot") => facing,
                    _ => facing.map(Direction::opposite),
                };
                other.map_or(Self::Free, Self::Half)
            }
            _ => Self::Free,
        }
    }
}

/// Plants, snow and carpets of one cell, that look at every change beside them. Those that wait a tick before
/// they break are not among them.
fn is_low_plant(name: &str) -> bool {
    matches!(
        name,
        "short_grass"
            | "fern"
            | "bush"
            | "firefly_bush"
            | "dead_bush"
            | "short_dry_grass"
            | "tall_dry_grass"
            | "dandelion"
            | "golden_dandelion"
            | "open_eyeblossom"
            | "closed_eyeblossom"
            | "poppy"
            | "blue_orchid"
            | "allium"
            | "azure_bluet"
            | "red_tulip"
            | "orange_tulip"
            | "white_tulip"
            | "pink_tulip"
            | "oxeye_daisy"
            | "cornflower"
            | "lily_of_the_valley"
            | "torchflower"
            | "wither_rose"
            | "pink_petals"
            | "wildflowers"
            | "leaf_litter"
            | "azalea"
            | "flowering_azalea"
            | "crimson_fungus"
            | "warped_fungus"
            | "crimson_roots"
            | "warped_roots"
            | "nether_sprouts"
            | "sweet_berry_bush"
            | "wheat"
            | "carrots"
            | "potatoes"
            | "beetroots"
            | "torchflower_crop"
            | "melon_stem"
            | "pumpkin_stem"
            | "nether_wart"
            | "bamboo_sapling"
            | "mangrove_propagule"
            | "sea_pickle"
            | "cactus_flower"
            | "lily_pad"
            | "frogspawn"
            | "snow"
    ) || !name.starts_with("potted_") && name.ends_with("_sapling")
        || name.ends_with("_carpet")
}

/// What a shape update from `side` does to a block that needs something to hold it: `state` as it is, `AIR`,
/// or the same block with one side less. Every block is asked, also one without a family.
pub(super) fn after_shape(
    ground: &mut Ground<'_>,
    at: Cell,
    state: BlockState,
    side: Direction,
) -> BlockState {
    let stays = match ground.held(state) {
        Held::Free | Held::Rail(_) => return state,
        Held::By(on) => side != on || is_held(ground, at, state, on),
        Held::Diode => side != Direction::Down || is_held(ground, at, state, side),
        Held::Half(on) => side != on || has_half(ground, at, state, on),
        Held::Door => match side {
            Direction::Down => is_held(ground, at, state, side),
            Direction::Up => has_half(ground, at, state, side),
            _ => true,
        },
        Held::Plant => stands(ground, at, state, ANY_LIGHT),
        Held::Mushroom => mushroom_stands(ground, at, state),
        Held::LowerPlant => {
            stands(ground, at, state, ANY_LIGHT) && has_half(ground, at, state, Direction::Up)
        }
        Held::UpperPlant => has_half(ground, at, state, Direction::Down),
        Held::Stem(fruit) => {
            if side == fruit && !has_fruit(ground, at, state, fruit) {
                return stem_of(ground, state);
            }
            stands(ground, at, state, ANY_LIGHT)
        }
        Held::Walls(one) => {
            let lost = [one, one.opposite()].contains(&side) && !is_held(ground, at, state, side);
            return if lost {
                on_one_wall(ground, state, side.opposite())
            } else {
                state
            };
        }
        Held::Sides => return with_its_sides(ground, at, state, side),
        Held::Vine => return vine(ground, at, state, side),
    };
    if stays { state } else { AIR }
}

/// What a plain update does to a block that needs something to hold it. Every block is asked, also one without
/// a family.
pub(super) fn after_update(ground: &mut Ground<'_>, at: Cell, state: BlockState) {
    let below = Direction::Down;
    let stays = match ground.held(state) {
        Held::Rail(slope) => {
            is_held(ground, at, state, below)
                && slope.is_none_or(|slope| {
                    // The block it leans on holds it as if it lay on that one.
                    let over = beside(beside(at, slope), Direction::Up);
                    is_held(ground, over, state, below)
                })
        }
        Held::Diode => is_held(ground, at, state, below),
        _ => return,
    };
    if !stays {
        ground.break_quietly(at, true);
    }
}

type Look<'a> = &'a mut dyn FnMut(i32, i32, i32) -> Option<BlockState>;

/// Asks what is around `at`, where `state` stands or is about to. In land that is not loaded nobody knows, and
/// then the block stays.
fn ask(
    ground: &Ground<'_>,
    at: Cell,
    state: BlockState,
    light: RangeInclusive<u8>,
    question: impl FnOnce(&mut Spot<'_, Look<'_>>) -> bool,
) -> bool {
    let mut unknown = false;
    let mut look = |x, y, z| {
        if (x, y, z) == at {
            return Some(state);
        }
        let there = ground.block((x, y, z));
        unknown |= there.is_none();
        there
    };
    let holds = question(&mut Spot {
        registry: ground.registry(),
        tags: None,
        block_at: &mut look,
        at: [at.0, at.1, at.2],
        light,
        face: Direction::Up,
    });
    holds || unknown
}

fn is_held(ground: &Ground<'_>, at: Cell, state: BlockState, side: Direction) -> bool {
    ask(ground, at, state, ANY_LIGHT, |spot| {
        spot.held_from(state, side)
    })
}

fn stands(ground: &Ground<'_>, at: Cell, state: BlockState, light: RangeInclusive<u8>) -> bool {
    ask(ground, at, state, light, |spot| spot.stands(state))
}

/// The light of lamps is not known here, so only the sky's makes a mushroom go.
fn mushroom_stands(ground: &mut Ground<'_>, at: Cell, state: BlockState) -> bool {
    if stands(ground, at, state, 15..=15) {
        return true;
    }
    if !stands(ground, at, state, ANY_LIGHT) {
        return false;
    }
    let (x, y, z) = at;
    // Working out the light of a chunk takes long, and most have nothing above them.
    let open = !ground.world.any_from(x, y + 1, z, &|there| there != AIR);
    let sky = if open {
        15
    } else {
        ground.world.sky_light(x, y, z)
    };
    stands(ground, at, state, sky..=15)
}

/// Whether the other half of a door, a bed or a plant stands on that side.
fn has_half(ground: &Ground<'_>, at: Cell, state: BlockState, side: Direction) -> bool {
    let Some(there) = ground.block(beside(at, side)) else {
        return true;
    };
    let registry = ground.registry();
    let half = |state| {
        let half = registry.property(state, "half");
        half.or_else(|| registry.property(state, "part"))
    };
    ground.block_of(there) == ground.block_of(state) && half(there) != half(state)
}

fn has_fruit(ground: &Ground<'_>, at: Cell, state: BlockState, side: Direction) -> bool {
    let fruit = if ground.is(state, "attached_melon_stem") {
        "melon"
    } else {
        "pumpkin"
    };
    let there = ground.block(beside(at, side));
    there.is_none_or(|there| ground.is(there, fruit))
}

/// The grown stem that is left without its fruit.
fn stem_of(ground: &Ground<'_>, state: BlockState) -> BlockState {
    let stem = if ground.is(state, "attached_melon_stem") {
        "minecraft:melon_stem"
    } else {
        "minecraft:pumpkin_stem"
    };
    let stem = ground.registry().default_state(stem);
    stem.map_or(state, |stem| ground.with(stem, "age", "7"))
}

/// A bell that hung between two walls and has only the one on `side` left.
fn on_one_wall(ground: &Ground<'_>, bell: BlockState, side: Direction) -> BlockState {
    let bell = ground.with(bell, "attachment", "single_wall");
    let wall = WALLS.iter().find(|(wall, _)| *wall == side);
    wall.map_or(bell, |(_, name)| ground.with(bell, "facing", name))
}

fn has(registry: &BlockRegistry, state: BlockState, side: &str) -> bool {
    registry.property(state, side) == Some("true")
}

/// `state`, or nothing when it has no side left.
fn unless_bare(registry: &BlockRegistry, state: BlockState) -> BlockState {
    if SIDES.iter().any(|side| has(registry, state, side)) {
        state
    } else {
        AIR
    }
}

fn with_its_sides(ground: &Ground<'_>, at: Cell, state: BlockState, side: Direction) -> BlockState {
    let name = super::name_of(side);
    let lost = has(ground.registry(), state, name) && !is_held(ground, at, state, side);
    let left = if lost {
        ground.with(state, name, "false")
    } else {
        state
    };
    unless_bare(ground.registry(), left)
}

/// A vine looks at all its sides, unless the change is below it. It also hangs on the same side of the vine above.
fn vine(ground: &Ground<'_>, at: Cell, state: BlockState, side: Direction) -> BlockState {
    if side == Direction::Down {
        return state;
    }
    let registry = ground.registry();
    let above = ground.block(beside(at, Direction::Up));
    let mut left = state;
    for (wall, name) in WALLS {
        let hangs =
            || above.is_none_or(|above| ground.is(above, "vine") && has(registry, above, name));
        if has(registry, state, name) && !hangs() && !is_held(ground, at, state, wall) {
            left = ground.with(left, name, "false");
        }
    }
    // Here the top of the block above counts, not the side that the vine is on.
    if above.is_some_and(|above| !is_covered(registry, above, Direction::Up)) {
        left = ground.with(left, "up", "false");
    }
    unless_bare(registry, left)
}
