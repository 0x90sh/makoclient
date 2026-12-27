//! Where a placed block can stand, as the real client predicts it. The rules were read off its own
//! answers for every block item next to every block state (`BlockPlaceProbe` of the oracle,
//! `placement_support_1211.rs`).

use std::ops::RangeInclusive;

use mako_world_v774::{BlockRegistry, BlockState, RegistryLookups};

use crate::collision::classify_block;
use crate::outline::{Ground, Support, is_ground, supports};
use crate::raycast::Direction;

const WALLS: [Direction; 4] = [
    Direction::North,
    Direction::South,
    Direction::West,
    Direction::East,
];

/// What a neighbour must be to hold the block.
#[derive(Debug, Clone, Copy)]
enum By {
    /// Its face carries this much.
    Face(Support),
    /// Its face is covered: like a full face, and leaves and chorus flowers count too.
    Covered,
    /// Something is there to stand on, however small.
    Top,
    Solid,
    NotAir,
    Tag(&'static str),
    Blocks(&'static [&'static str]),
    /// The top of a full stack, or where the game's own tags allow or forbid snow.
    Snow,
    /// Dripstone that points away from the block it hangs or stands on.
    Dripstone(&'static str),
    /// Scaffolding that is less than this far from the ground.
    Scaffolding(u8),
    /// A wall hanging sign along the same wall.
    HangingSign,
    /// A vine that also hangs on one of the sides, or a block covered below and above.
    VineAbove,
    /// A chorus plant that itself stands on a chorus plant or on end stone.
    StandingChorus,
}

#[derive(Debug, Clone, Copy)]
enum At {
    Below,
    Above,
    Walls,
    /// The walls on both ends of the line the click went along, or every wall for a click from
    /// above or below.
    WallsInLine,
}

type Holds = &'static [(At, By)];

const SOIL: Holds = &[
    (At::Below, By::Tag("dirt")),
    (At::Below, By::Blocks(&["farmland"])),
];
const FULL_BELOW: Holds = &[(At::Below, By::Face(Support::Full))];
const RIGID_BELOW: Holds = &[(At::Below, By::Face(Support::Rigid))];
const FULL_AROUND: Holds = &[
    (At::Below, By::Face(Support::Full)),
    (At::Above, By::Face(Support::Full)),
    (At::Walls, By::Face(Support::Full)),
];
const FULL_WALL: Holds = &[(At::Walls, By::Face(Support::Full))];
const TORCH: Holds = &[
    (At::Below, By::Face(Support::Center)),
    (At::Walls, By::Face(Support::Full)),
];
const STANDING_SIGN: Holds = &[(At::Below, By::Solid), (At::Walls, By::Solid)];
const HANGING_SIGN: Holds = &[
    (At::Above, By::Face(Support::Center)),
    (At::WallsInLine, By::Face(Support::Full)),
    (At::WallsInLine, By::HangingSign),
];

/// What holds the block; `None` for one that stays anywhere.
fn holds_of(block: &str) -> Option<Holds> {
    Some(match block {
        "short_grass" | "fern" | "bush" | "firefly_bush" | "tall_grass" | "large_fern"
        | "sunflower" | "lilac" | "rose_bush" | "peony" | "pitcher_plant" | "dandelion"
        | "golden_dandelion" | "open_eyeblossom" | "closed_eyeblossom" | "poppy"
        | "blue_orchid" | "allium" | "azure_bluet" | "red_tulip" | "orange_tulip"
        | "white_tulip" | "pink_tulip" | "oxeye_daisy" | "cornflower" | "lily_of_the_valley"
        | "torchflower" | "pink_petals" | "wildflowers" | "sweet_berry_bush" => SOIL,
        "wither_rose" => &[
            (At::Below, By::Tag("dirt")),
            (
                At::Below,
                By::Blocks(&["farmland", "netherrack", "soul_sand", "soul_soil"]),
            ),
        ],
        "azalea" | "flowering_azalea" | "mangrove_propagule" => &[
            (At::Below, By::Tag("dirt")),
            (At::Below, By::Blocks(&["farmland", "clay"])),
        ],
        "crimson_fungus" | "warped_fungus" | "crimson_roots" | "warped_roots"
        | "nether_sprouts" => &[
            (At::Below, By::Tag("dirt")),
            (At::Below, By::Tag("nylium")),
            (At::Below, By::Blocks(&["farmland", "soul_soil"])),
        ],
        "dead_bush" | "short_dry_grass" | "tall_dry_grass" => {
            &[(At::Below, By::Tag("dry_vegetation_may_place_on"))]
        }
        "wheat" | "carrots" | "potatoes" | "beetroots" | "torchflower_crop" | "pitcher_crop"
        | "melon_stem" | "pumpkin_stem" => &[(At::Below, By::Blocks(&["farmland"]))],
        "nether_wart" => &[(At::Below, By::Blocks(&["soul_sand"]))],
        "big_dripleaf" => &[
            (At::Below, By::Tag("big_dripleaf_placeable")),
            (
                At::Below,
                By::Blocks(&["big_dripleaf", "big_dripleaf_stem"]),
            ),
        ],
        "sea_pickle" => &[(At::Below, By::Top)],
        "leaf_litter" => FULL_BELOW,
        "cactus_flower" => &[
            (At::Below, By::Face(Support::Center)),
            (At::Below, By::Blocks(&["farmland", "cactus"])),
        ],
        "spore_blossom" => &[(At::Above, By::Face(Support::Center))],
        "hanging_roots" => &[(At::Above, By::Face(Support::Full))],
        "weeping_vines" => &[
            (At::Above, By::Face(Support::Full)),
            (
                At::Above,
                By::Blocks(&["weeping_vines", "weeping_vines_plant"]),
            ),
        ],
        "cave_vines" => &[
            (At::Above, By::Face(Support::Full)),
            (At::Above, By::Blocks(&["cave_vines", "cave_vines_plant"])),
        ],
        "twisting_vines" => &[
            (At::Below, By::Face(Support::Full)),
            (
                At::Below,
                By::Blocks(&["twisting_vines", "twisting_vines_plant"]),
            ),
        ],
        "pale_hanging_moss" => &[
            (At::Above, By::Covered),
            (At::Above, By::Blocks(&["pale_hanging_moss"])),
        ],
        "vine" => &[(At::Walls, By::Covered), (At::Above, By::VineAbove)],
        "glow_lichen" | "resin_clump" | "sculk_vein" => &[
            (At::Below, By::Covered),
            (At::Above, By::Covered),
            (At::Walls, By::Covered),
        ],
        "chorus_plant" => &[
            (At::Below, By::Blocks(&["chorus_plant", "end_stone"])),
            (At::Walls, By::StandingChorus),
        ],
        "snow" => &[(At::Below, By::Snow)],
        "redstone_wire" => &[
            (At::Below, By::Face(Support::Full)),
            (At::Below, By::Blocks(&["hopper"])),
        ],
        "repeater" | "comparator" | "rail" | "powered_rail" | "detector_rail"
        | "activator_rail" => RIGID_BELOW,
        "torch" | "soul_torch" | "copper_torch" | "redstone_torch" => TORCH,
        "ladder" | "tripwire_hook" => FULL_WALL,
        "lever" => FULL_AROUND,
        "cocoa" => &[(At::Walls, By::Tag("jungle_logs"))],
        "cake" => &[(At::Below, By::Solid)],
        "pointed_dripstone" => &[
            (At::Below, By::Face(Support::Full)),
            (At::Below, By::Dripstone("up")),
            (At::Above, By::Face(Support::Full)),
            (At::Above, By::Dripstone("down")),
        ],
        "candle" => &[(At::Below, By::Face(Support::Center))],
        "lantern" | "soul_lantern" => &[
            (At::Below, By::Face(Support::Center)),
            (At::Above, By::Face(Support::Center)),
        ],
        _ if block.starts_with("potted_") => return None,
        _ if block.ends_with("_sapling") => SOIL,
        _ if block.ends_with("_carpet") => &[(At::Below, By::NotAir)],
        _ if block.ends_with("_candle") => &[(At::Below, By::Face(Support::Center))],
        // Not `sea_lantern` or `jack_o_lantern`, which are full blocks.
        _ if block.ends_with("copper_lantern") => &[
            (At::Below, By::Face(Support::Center)),
            (At::Above, By::Face(Support::Center)),
        ],
        _ if block.ends_with("_button") => FULL_AROUND,
        _ if block.ends_with("_door") => FULL_BELOW,
        _ if block.ends_with("_pressure_plate") => &[
            (At::Below, By::Face(Support::Rigid)),
            (At::Below, By::Face(Support::Center)),
        ],
        _ if block.ends_with("_hanging_sign") => HANGING_SIGN,
        _ if block.ends_with("_sign") || block.ends_with("_banner") => STANDING_SIGN,
        _ if block.ends_with("_coral") => FULL_BELOW,
        _ if block.ends_with("_coral_fan") => &[
            (At::Below, By::Face(Support::Full)),
            (At::Walls, By::Face(Support::Full)),
        ],
        _ => return None,
    })
}

/// The members of a block tag the rules use, as the game ships them; a server's own list goes first.
fn shipped_tag(tag: &str) -> &'static [&'static str] {
    match tag {
        "dirt" => &[
            "dirt",
            "grass_block",
            "podzol",
            "coarse_dirt",
            "mycelium",
            "rooted_dirt",
            "moss_block",
            "pale_moss_block",
            "mud",
            "muddy_mangrove_roots",
        ],
        "sand" => &["sand", "red_sand", "suspicious_sand"],
        "nylium" => &["crimson_nylium", "warped_nylium"],
        "mushroom_grow_block" => &["mycelium", "podzol", "crimson_nylium", "warped_nylium"],
        "small_dripleaf_placeable" => &["clay", "moss_block"],
        "snow_layer_can_survive_on" => &["honey_block", "soul_sand", "mud"],
        "snow_layer_cannot_survive_on" => &["ice", "packed_ice", "barrier"],
        "jungle_logs" => &[
            "jungle_log",
            "jungle_wood",
            "stripped_jungle_log",
            "stripped_jungle_wood",
        ],
        _ => &[],
    }
}

fn shipped_in_tag(tag: &str, block: &str) -> bool {
    match tag {
        "terracotta" => block.ends_with("terracotta") && !block.contains("glazed"),
        "bamboo_plantable_on" => {
            matches!(
                block,
                "bamboo" | "bamboo_sapling" | "gravel" | "suspicious_gravel"
            ) || shipped_in_tag("sand", block)
                || shipped_in_tag("dirt", block)
        }
        "dry_vegetation_may_place_on" => {
            block == "farmland"
                || ["sand", "terracotta", "dirt"]
                    .iter()
                    .any(|tag| shipped_in_tag(tag, block))
        }
        "big_dripleaf_placeable" => {
            matches!(block, "clay" | "farmland")
                || (block != "pale_moss_block" && shipped_in_tag("dirt", block))
        }
        _ => shipped_tag(tag).contains(&block),
    }
}

/// The world around a cell a block is placed into.
pub struct Spot<'a, F> {
    pub registry: &'a BlockRegistry,
    /// The tags the server sent.
    pub tags: Option<&'a RegistryLookups>,
    pub block_at: F,
    pub at: [i32; 3],
    /// The brighter of sky and block light in the cell, as far as it is known. The time of day
    /// does not count.
    pub light: RangeInclusive<u8>,
    /// The face that was clicked.
    pub face: Direction,
}

/// Crops want this much light. Melons and pumpkins do not.
const CROP_LIGHT: u8 = 8;
/// Mushrooms stand on any opaque block in less light than this.
const MUSHROOM_LIGHT: u8 = 13;

fn needs_light(block: &str) -> bool {
    matches!(
        block,
        "wheat" | "carrots" | "potatoes" | "beetroots" | "torchflower_crop" | "pitcher_crop"
    )
}

/// Blocks that fill two cells.
fn needs_room_above(block: &str) -> bool {
    block.ends_with("_door")
        || matches!(
            block,
            "tall_grass"
                | "large_fern"
                | "sunflower"
                | "lilac"
                | "rose_bush"
                | "peony"
                | "pitcher_plant"
                | "small_dripleaf"
        )
}

impl<F> Spot<'_, F>
where
    F: FnMut(i32, i32, i32) -> Option<BlockState>,
{
    fn near(&mut self, [dx, dy, dz]: [i32; 3]) -> Option<BlockState> {
        let [x, y, z] = self.at;
        (self.block_at)(x + dx, y + dy, z + dz)
    }

    fn beside(&mut self, direction: Direction) -> Option<BlockState> {
        let (x, y, z) = direction.offset();
        self.near([x, y, z])
    }

    fn name(&self, state: BlockState) -> &str {
        self.registry.short_name(state).unwrap_or("")
    }

    fn in_tag(&self, state: BlockState, tag: &str) -> bool {
        match self.tags.and_then(|tags| tags.block_tag(tag)) {
            Some(ids) => self
                .registry
                .block_protocol_id(state)
                .is_some_and(|id| ids.contains(&id)),
            None => shipped_in_tag(tag, self.name(state)),
        }
    }

    fn face(&self, state: BlockState, face: Direction, support: Support) -> bool {
        holds(self.registry, state, face, support)
    }

    fn covered(&self, state: BlockState, face: Direction) -> bool {
        let name = self.name(state);
        self.face(state, face, Support::Full)
            || name == "chorus_flower"
            || name.ends_with("_leaves")
    }

    fn scaffolding(&self, state: BlockState, limit: u8) -> bool {
        self.name(state) == "scaffolding"
            && self
                .registry
                .property(state, "distance")
                .and_then(|distance| distance.parse::<u8>().ok())
                .is_some_and(|distance| distance < limit)
    }

    fn is_soil(&self, state: BlockState) -> bool {
        self.in_tag(state, "dirt") || self.name(state) == "farmland"
    }

    /// Whether the neighbour `state`, whose `face` looks at the cell, is what `by` asks for.
    fn by(&mut self, state: BlockState, face: Direction, by: By) -> bool {
        let property = |key: &str| self.registry.property(state, key);
        match by {
            By::Face(support) => self.face(state, face, support),
            By::Covered => self.covered(state, face),
            By::Top => ground(self.registry, state, Ground::Top),
            By::Solid => ground(self.registry, state, Ground::Solid),
            By::NotAir => !self.registry.is_air(state),
            By::Tag(tag) => self.in_tag(state, tag),
            By::Blocks(names) => names.contains(&self.name(state)),
            By::Snow => {
                !self.in_tag(state, "snow_layer_cannot_survive_on")
                    && (self.in_tag(state, "snow_layer_can_survive_on")
                        || self.covered(state, face)
                        || (self.name(state) == "snow" && property("layers") == Some("8")))
            }
            By::Dripstone(direction) => {
                self.name(state) == "pointed_dripstone"
                    && property("vertical_direction") == Some(direction)
            }
            By::Scaffolding(limit) => self.scaffolding(state, limit),
            By::HangingSign => {
                self.name(state).ends_with("_wall_hanging_sign")
                    && property("facing").is_some_and(|facing| {
                        matches!(facing, "north" | "south")
                            != matches!(face, Direction::North | Direction::South)
                    })
            }
            By::VineAbove => {
                if self.name(state) == "vine" {
                    return ["north", "east", "south", "west"]
                        .iter()
                        .any(|side| property(side) == Some("true"));
                }
                self.covered(state, Direction::Up) && self.covered(state, Direction::Down)
            }
            By::StandingChorus => {
                self.name(state) == "chorus_plant" && {
                    let (x, y, z) = face.offset();
                    self.near([-x, y - 1, -z]).is_some_and(|below| {
                        matches!(self.name(below), "chorus_plant" | "end_stone")
                    })
                }
            }
        }
    }

    fn held(&mut self, holds: Holds) -> bool {
        holds.iter().any(|&(at, by)| match at {
            At::Below => self
                .beside(Direction::Down)
                .is_some_and(|state| self.by(state, Direction::Up, by)),
            At::Above => self
                .beside(Direction::Up)
                .is_some_and(|state| self.by(state, Direction::Down, by)),
            At::Walls | At::WallsInLine => WALLS.iter().any(|&facing| {
                let in_line = matches!(self.face, Direction::Down | Direction::Up)
                    || [facing, facing.opposite()].contains(&self.face);
                (matches!(at, At::Walls) || in_line)
                    && self
                        .beside(facing.opposite())
                        .is_some_and(|state| self.by(state, facing, by))
            }),
        })
    }

    fn below_is(&mut self, test: impl Fn(&Self, BlockState) -> bool) -> bool {
        self.beside(Direction::Down)
            .is_some_and(|below| test(self, below))
    }

    /// Whether the cell holds water to the brim, a source or a falling column.
    fn is_full_of_water(&mut self) -> bool {
        self.near([0; 3])
            .is_some_and(|state| full_water(self.registry, state))
    }

    /// Whether the client predicts that `placed` stays in the cell. A block that takes its
    /// direction from the click (a torch, a button) is refused only when no direction holds it.
    pub fn holds(&mut self, placed: BlockState) -> bool {
        let Some(name) = self.registry.short_name(placed) else {
            return true;
        };
        if needs_room_above(name)
            && !self
                .beside(Direction::Up)
                .is_some_and(|above| self.registry.can_replace(above, placed))
        {
            return false;
        }
        if needs_light(name) && *self.light.end() < CROP_LIGHT {
            return false;
        }
        match name {
            "brown_mushroom" | "red_mushroom" => {
                self.below_is(|spot, below| spot.in_tag(below, "mushroom_grow_block"))
                    || (*self.light.start() < MUSHROOM_LIGHT
                        && self
                            .below_is(|spot, below| ground(spot.registry, below, Ground::Opaque)))
            }
            "bamboo" | "bamboo_sapling" => {
                !self.is_full_of_water()
                    && self.held(&[(At::Below, By::Tag("bamboo_plantable_on"))])
            }
            "sugar_cane" => {
                self.below_is(|spot, below| spot.name(below) == "sugar_cane")
                    || (self.below_is(|spot, below| {
                        spot.in_tag(below, "dirt") || spot.in_tag(below, "sand")
                    }) && WALLS.iter().any(|side| {
                        let (x, _, z) = side.offset();
                        self.near([x, -1, z]).is_some_and(|state| {
                            is_wet(self.registry, state) || self.name(state) == "frosted_ice"
                        })
                    }))
            }
            "cactus" => {
                self.below_is(|spot, below| {
                    spot.in_tag(below, "sand") || spot.name(below) == "cactus"
                }) && !WALLS.iter().any(|&side| {
                    self.beside(side).is_some_and(|state| {
                        ground(self.registry, state, Ground::Solid) || self.name(state) == "lava"
                    })
                }) && !self.beside(Direction::Up).is_some_and(|above| {
                    matches!(self.name(above), "water" | "lava" | "bubble_column")
                })
            }
            "chorus_flower" => {
                let Some(below) = self.beside(Direction::Down) else {
                    return false;
                };
                if matches!(self.name(below), "chorus_plant" | "end_stone") {
                    return true;
                }
                let mut plants = 0;
                self.registry.is_air(below)
                    && WALLS.iter().all(|&side| {
                        self.beside(side).is_some_and(|state| {
                            let plant = self.name(state) == "chorus_plant";
                            plants += u8::from(plant);
                            plant || self.registry.is_air(state)
                        })
                    })
                    && plants == 1
            }
            "lily_pad" | "frogspawn" => {
                let ice = name == "lily_pad";
                !self
                    .near([0; 3])
                    .is_some_and(|state| is_wet(self.registry, state))
                    && self.below_is(|spot, below| {
                        has_still_water(spot.registry, below)
                            || (ice && matches!(spot.name(below), "ice" | "frosted_ice"))
                    })
            }
            "seagrass" => {
                self.is_full_of_water()
                    && self.below_is(|spot, below| {
                        spot.face(below, Direction::Up, Support::Full)
                            && spot.name(below) != "magma_block"
                    })
            }
            "kelp" => {
                self.is_full_of_water()
                    && self.below_is(|spot, below| {
                        matches!(spot.name(below), "kelp" | "kelp_plant")
                            || (spot.face(below, Direction::Up, Support::Full)
                                && spot.name(below) != "magma_block")
                    })
            }
            "small_dripleaf" => {
                self.below_is(|spot, below| spot.in_tag(below, "small_dripleaf_placeable"))
                    || (self.is_full_of_water() && self.below_is(Self::is_soil))
            }
            "scaffolding" => {
                self.below_is(|spot, below| {
                    if spot.name(below) == "scaffolding" {
                        spot.scaffolding(below, 7)
                    } else {
                        spot.face(below, Direction::Up, Support::Full)
                    }
                }) || self.held(&[(At::Walls, By::Scaffolding(6))])
            }
            "bell" => match self.face {
                Direction::Down | Direction::Up => {
                    let at = self.face.opposite();
                    let support = if at == Direction::Up {
                        Support::Center
                    } else {
                        Support::Full
                    };
                    self.beside(at)
                        .is_some_and(|state| self.face(state, self.face, support))
                }
                wall => {
                    self.beside(wall.opposite())
                        .is_some_and(|state| self.face(state, wall, Support::Full))
                        || self.held(&[
                            (At::Below, By::Face(Support::Full)),
                            (At::Above, By::Face(Support::Center)),
                        ])
                }
            },
            "amethyst_cluster"
            | "small_amethyst_bud"
            | "medium_amethyst_bud"
            | "large_amethyst_bud" => {
                let face = self.face;
                self.beside(face.opposite())
                    .is_some_and(|state| self.face(state, face, Support::Full))
            }
            _ => holds_of(name).is_none_or(|holds| self.held(holds)),
        }
    }
}

pub(crate) fn holds(
    registry: &BlockRegistry,
    state: BlockState,
    face: Direction,
    support: Support,
) -> bool {
    supports(registry, state, face, support)
        .unwrap_or_else(|| classify_block(registry, state).is_solid_support())
}

fn ground(registry: &BlockRegistry, state: BlockState, kind: Ground) -> bool {
    is_ground(registry, state, kind)
        .unwrap_or_else(|| classify_block(registry, state).is_solid_support())
}

pub(crate) fn has_still_water(registry: &BlockRegistry, state: BlockState) -> bool {
    match registry.short_name(state) {
        Some("water") => registry.property(state, "level") == Some("0"),
        _ => is_wet(registry, state),
    }
}

fn full_water(registry: &BlockRegistry, state: BlockState) -> bool {
    match registry.short_name(state) {
        Some("water") => registry
            .property(state, "level")
            .and_then(|level| level.parse::<u8>().ok())
            .is_some_and(|level| level == 0 || level >= 8),
        _ => is_wet(registry, state),
    }
}

fn is_wet(registry: &BlockRegistry, state: BlockState) -> bool {
    matches!(
        registry.short_name(state),
        Some("water" | "bubble_column" | "seagrass" | "tall_seagrass" | "kelp" | "kelp_plant")
    ) || registry.property(state, "waterlogged") == Some("true")
}
