//! Random ticks: blocks that change by themselves, as plants do. `picks.rs` says which cells get
//! one, a file for each family says what its blocks make of it.
//!
//! What the blocks do was measured on the real 1.21.11 server (`tools/server-probe/growth.py`) and
//! is compared with the plots it grew (`traces/1.21.11-growth`).

mod climbers;
mod crops;
mod farmland;
mod grass;
mod picks;
#[cfg(test)]
pub(super) mod plots;

use mako_physics_v774::{
    BlockPhysicsTable, Direction, is_covered, is_solid, is_tagged, is_wet, stops_rain,
};
use mako_world_v774::light::LightTable;
use mako_world_v774::{AIR, BlockRegistry, BlockState, RegistryLookups, Section};

use climbers::{BambooLooks, CEILING, Vines};
use crops::{Crop, Fruit, TALL_PITCHER};
use farmland::Soil;
use grass::Cover;

pub(super) use grass::darkening;
pub(super) use picks::Growth;

/// North, east, south and west, as x and z.
const WALLS: [(i32, i32); 4] = [(0, -1), (1, 0), (0, 1), (-1, 0)];
const WALL_NAMES: [&str; 4] = ["north", "east", "south", "west"];

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Cell {
    pub x: i32,
    pub y: i32,
    pub z: i32,
}

impl Cell {
    fn by(self, x: i32, y: i32, z: i32) -> Self {
        Self {
            x: self.x + x,
            y: self.y + y,
            z: self.z + z,
        }
    }

    fn up(self, by: i32) -> Self {
        self.by(0, by, 0)
    }

    /// How high a body of this width with its feet in the cell stands once the block is a whole one.
    pub(super) fn lifts(self, [x, y, z]: [f64; 3], width: f64) -> Option<f64> {
        let over = |v: f64, cell: i32| {
            let from = f64::from(cell);
            v + width / 2.0 > from && v - width / 2.0 < from + 1.0
        };
        let stands = y.floor() == f64::from(self.y) && over(x, self.x) && over(z, self.z);
        stands.then(|| f64::from(self.y) + 1.0)
    }
}

/// What a rule may ask of the world.
pub(super) trait Ground {
    /// Air above and below the world, `None` in a chunk that is not loaded: none is made for this.
    fn block(&mut self, at: Cell) -> Option<BlockState>;
    /// The brighter of sky and block light. The hour and the weather do not count.
    fn light(&mut self, at: Cell) -> u8;
    /// The same with the sky as dark as the hour and the weather make it.
    fn light_now(&mut self, at: Cell) -> u8;
    /// Whether rain falls into the cell right now.
    fn rain_on(&mut self, at: Cell) -> bool;
    fn set(&mut self, at: Cell, state: BlockState);
    /// The block goes and drops what it drops by hand.
    fn break_naturally(&mut self, at: Cell);
}

/// Evenly spread numbers from 0 up to 1, which is never one of them.
type Random<'a> = &'a mut dyn FnMut() -> f64;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Rule {
    #[default]
    None,
    Cane,
    Cactus,
    Bamboo,
    Kelp,
    TwistingVines,
    WeepingVines,
    CaveVines,
    Vine,
    Propagule,
    Crop,
    Fruit,
    Berries,
    Cocoa,
    Wart,
    Farmland,
    Grass,
    Mycelium,
    Nylium,
}

/// What the rules know of a block state.
#[derive(Debug, Clone, Copy, Default)]
struct Traits {
    rule: Rule,
    air: bool,
    water: bool,
    /// It is water or holds some.
    wet: bool,
    /// The same with lava.
    fluid: bool,
    /// Snow that lies on a block.
    snow: bool,
    smothers_grass: bool,
    smothers_nylium: bool,
    /// No cactus stands beside it.
    hurts_cactus: bool,
    stops_rain: bool,
    /// In the block tag `dirt`.
    dirt: bool,
    /// Dry farmland below it stays farmland.
    keeps_farmland: bool,
    soil: Soil,
    crop: Option<Crop>,
    age: u8,
    /// The faces of a vine, and the faces of vines around it that it carries.
    faces: u8,
    holds_vines: u8,
    /// What it becomes with the next step. Kelp and its like grow a new end: this one.
    next: BlockState,
    /// The new end with glow berries.
    berried: BlockState,
    /// What kelp and its like leave behind.
    stem: BlockState,
}

impl Traits {
    /// `grass` is a grass block. There is none when the light of these blocks is not known.
    fn of(
        registry: &BlockRegistry,
        physics: &BlockPhysicsTable,
        tags: Option<&RegistryLookups>,
        grass: Option<BlockState>,
        state: BlockState,
    ) -> Self {
        let Some(name) = registry.short_name(state) else {
            return Self::default();
        };
        let number = |key: &str| registry.property(state, key)?.parse::<u8>().ok();
        let age = number("age").unwrap_or(0);
        let with = |key: &str, value: u8| registry.with_property(state, key, &value.to_string());
        let older = with("age", age + 1);
        let block = |name: &str| registry.default_state(name);
        let younger = || with("age", 0);
        let on = |key: &str| registry.property(state, key) == Some("true");
        let mut stem = None;
        let mut berried = None;
        let mut moves_on = |rule: Rule, left_behind: &str| {
            let left_behind = block(left_behind);
            stem = left_behind.and_then(|stem| match registry.property(state, "berries") {
                Some(berries) => registry.with_property(stem, "berries", berries),
                None => Some(stem),
            });
            (rule, older.filter(|_| stem.is_some()))
        };
        let (rule, next) = match name {
            "sugar_cane" => (Rule::Cane, older.or_else(younger)),
            "cactus" => (Rule::Cactus, older.or_else(younger)),
            "bamboo_sapling" => (Rule::Bamboo, Some(state)),
            "bamboo" if registry.property(state, "stage") == Some("0") => {
                (Rule::Bamboo, Some(state))
            }
            "kelp" => moves_on(Rule::Kelp, "kelp_plant"),
            "twisting_vines" => moves_on(Rule::TwistingVines, "twisting_vines_plant"),
            "weeping_vines" => moves_on(Rule::WeepingVines, "weeping_vines_plant"),
            "cave_vines" => {
                let (rule, end) = moves_on(Rule::CaveVines, "cave_vines_plant");
                let end = |berries| registry.with_property(end?, "berries", berries);
                berried = end("true");
                (rule, end("false"))
            }
            "vine" => (Rule::Vine, Some(state)),
            "mangrove_propagule" if on("hanging") => (Rule::Propagule, older),
            "grass_block" if grass.is_some() => (Rule::Grass, block("dirt")),
            "mycelium" if grass.is_some() => (Rule::Mycelium, block("dirt")),
            "crimson_nylium" | "warped_nylium" if grass.is_some() => {
                (Rule::Nylium, block("netherrack"))
            }
            "torchflower_crop" => (Rule::Crop, older.or_else(|| block("torchflower"))),
            "melon_stem" | "pumpkin_stem" if older.is_none() => (Rule::Fruit, Some(state)),
            "pitcher_crop" if registry.property(state, "half") != Some("lower") => {
                (Rule::None, None)
            }
            "wheat" | "carrots" | "potatoes" | "beetroots" | "pitcher_crop" | "melon_stem"
            | "pumpkin_stem" => (Rule::Crop, older),
            "sweet_berry_bush" => (Rule::Berries, older),
            "cocoa" => (Rule::Cocoa, older),
            "nether_wart" => (Rule::Wart, older),
            "farmland" => {
                let drier = number("moisture").and_then(|moisture| moisture.checked_sub(1));
                let next = drier.map_or_else(|| block("dirt"), |drier| with("moisture", drier));
                (Rule::Farmland, next)
            }
            _ => (Rule::None, None),
        };
        let wet = is_wet(registry, state);
        let air = registry.is_air(state);
        let cover = grass.map_or_else(Cover::default, |grass| Cover::of(registry, grass, state));
        let carries = [
            Direction::South,
            Direction::West,
            Direction::North,
            Direction::East,
            Direction::Down,
        ]
        .map(|face| !air && is_covered(registry, state, face));
        let bits = |faces: [bool; 5]| {
            let bits = faces.into_iter().zip(0..);
            bits.fold(0, |bits, (face, bit)| bits | u8::from(face) << bit)
        };
        Self {
            // Without the state it would become, a block stays as it is.
            rule: next.map_or(Rule::None, |_| rule),
            air,
            water: name == "water",
            wet,
            fluid: wet || name == "lava",
            snow: name == "snow",
            smothers_grass: cover.smothers_grass,
            smothers_nylium: cover.smothers_nylium,
            hurts_cactus: !air && is_solid(registry, state) || name == "lava",
            stops_rain: stops_rain(registry, physics, state),
            dirt: is_tagged(registry, tags, state, "dirt"),
            keeps_farmland: is_tagged(registry, tags, state, "maintains_farmland"),
            soil: match number("moisture").filter(|_| name == "farmland") {
                None => Soil::None,
                Some(0) => Soil::Dry,
                Some(_) => Soil::Wet,
            },
            crop: Crop::named(name),
            age,
            faces: if name == "vine" {
                bits(
                    [
                        WALL_NAMES[0],
                        WALL_NAMES[1],
                        WALL_NAMES[2],
                        WALL_NAMES[3],
                        "up",
                    ]
                    .map(on),
                )
            } else {
                0
            },
            holds_vines: bits(carries),
            next: next.unwrap_or(state),
            berried: berried.unwrap_or(state),
            stem: stem.unwrap_or(state),
        }
    }
}

/// The blocks of a world by the number of their state, so that a tick has to look up no names.
pub(super) struct GrowthBlocks {
    states: Box<[Traits]>,
    dirt: BlockState,
    wet_farmland: BlockState,
    /// The upper halves of a pitcher plant at the ages of [`TALL_PITCHER`].
    pitcher_tops: [BlockState; 2],
    /// What melon and pumpkin stems make.
    fruits: [Fruit; 2],
    /// Grass and mycelium, bare and below snow.
    turf: [[BlockState; 2]; 2],
    cactus_flower: BlockState,
    bamboo: BambooLooks,
    vines: Vines,
}

impl GrowthBlocks {
    /// `tags` are those of the player's own game. Without them the blocks count that it ships with.
    pub(super) fn new(
        registry: &BlockRegistry,
        physics: &BlockPhysicsTable,
        tags: Option<&RegistryLookups>,
    ) -> Self {
        // A registry without one of these has no block whose rule asks for it.
        let state = |name: &str, properties: &[(&str, &str)]| {
            let state = registry.default_state(name);
            let state = state.and_then(|state| registry.with_properties(state, properties));
            state.unwrap_or(AIR)
        };
        let states = 0..registry.state_count() as BlockState;
        let lit = LightTable::get().covers(registry.state_count());
        let grass = registry.default_state("grass_block").filter(|_| lit);
        let flag = |bit: bool| if bit { "true" } else { "false" };
        Self {
            states: states
                .map(|id| Traits::of(registry, physics, tags, grass, id))
                .collect(),
            dirt: state("dirt", &[]),
            wet_farmland: state("farmland", &[("moisture", "7")]),
            pitcher_tops: TALL_PITCHER.map(|age| {
                state(
                    "pitcher_crop",
                    &[("age", &age.to_string()), ("half", "upper")],
                )
            }),
            fruits: ["melon", "pumpkin"].map(|fruit| Fruit {
                fruit: state(fruit, &[]),
                attached: WALL_NAMES
                    .map(|side| state(&format!("attached_{fruit}_stem"), &[("facing", side)])),
            }),
            turf: ["grass_block", "mycelium"]
                .map(|name| [false, true].map(|snowy| state(name, &[("snowy", flag(snowy))]))),
            cactus_flower: state("cactus_flower", &[]),
            bamboo: ["0", "1"].map(|age| {
                ["none", "small", "large"].map(|leaves| {
                    ["0", "1"].map(|stage| {
                        let looks = [("age", age), ("leaves", leaves), ("stage", stage)];
                        state("bamboo", &looks)
                    })
                })
            }),
            vines: std::array::from_fn(|faces| {
                let face = |bit: usize| flag(faces >> bit & 1 == 1);
                let walls = [0, 1, 2, 3].map(|bit| (WALL_NAMES[bit], face(bit)));
                let [north, east, south, west] = walls;
                state("vine", &[north, east, south, west, ("up", face(CEILING))])
            }),
        }
    }

    fn of(&self, state: BlockState) -> Traits {
        self.states.get(state as usize).copied().unwrap_or_default()
    }

    fn reacts(&self, state: BlockState) -> bool {
        self.states
            .get(state as usize)
            .is_some_and(|traits| traits.rule != Rule::None)
    }

    /// Whether the section can hold a block with a rule.
    fn may_react(&self, section: &Section) -> bool {
        match section {
            Section::Uniform(state) => self.reacts(*state),
            Section::Palette { palette, .. } => palette.iter().any(|&state| self.reacts(state)),
            Section::Direct(_) => true,
        }
    }
}

/// Does to the block at `at` what one random tick does.
pub(super) fn random_tick(
    blocks: &GrowthBlocks,
    ground: &mut dyn Ground,
    at: Cell,
    state: BlockState,
    random: Random<'_>,
) {
    let here = blocks.of(state);
    // `None` also stands for a neighbour that is not loaded: nothing happens this time.
    let _ = match here.rule {
        Rule::None => None,
        Rule::Cane => climbers::cane(blocks, ground, at, here),
        Rule::Cactus => climbers::cactus(blocks, ground, at, here, random),
        Rule::Bamboo => climbers::bamboo(blocks, ground, at, random),
        Rule::Kelp | Rule::TwistingVines | Rule::WeepingVines | Rule::CaveVines => {
            climbers::tip(blocks, ground, at, here, random)
        }
        Rule::Vine => climbers::vine(blocks, ground, at, here, random),
        Rule::Propagule => {
            ground.set(at, here.next);
            Some(())
        }
        Rule::Crop => crops::crop(blocks, ground, at, here, random),
        Rule::Fruit => crops::fruit(blocks, ground, at, here, random),
        Rule::Berries => crops::berries(ground, at, here, random),
        Rule::Cocoa => crops::cocoa(ground, at, here, random),
        Rule::Wart => crops::wart(ground, at, here, random),
        Rule::Farmland => farmland::farmland(blocks, ground, at, here),
        Rule::Grass | Rule::Mycelium => grass::grass(blocks, ground, at, here, random),
        Rule::Nylium => grass::nylium(blocks, ground, at, here),
    };
}
