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

use mako_physics_v774::{BlockPhysicsTable, is_tagged, is_wet, stops_rain};
use mako_world_v774::light::LightTable;
use mako_world_v774::{AIR, BlockRegistry, BlockState, RegistryLookups, Section};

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
}

/// Evenly spread numbers from 0 up to 1, which is never one of them.
type Random<'a> = &'a mut dyn FnMut() -> f64;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Rule {
    #[default]
    None,
    Cane,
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
    /// It is water or holds some.
    wet: bool,
    /// The same with lava.
    fluid: bool,
    /// Snow that lies on a block.
    snow: bool,
    smothers_grass: bool,
    smothers_nylium: bool,
    stops_rain: bool,
    /// In the block tag `dirt`.
    dirt: bool,
    /// Dry farmland below it stays farmland.
    keeps_farmland: bool,
    soil: Soil,
    crop: Option<Crop>,
    age: u8,
    /// What it becomes with the next step.
    next: BlockState,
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
        let (rule, next) = match name {
            "sugar_cane" => (Rule::Cane, older.or_else(|| with("age", 0))),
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
        Self {
            // Without the state it would become, a block stays as it is.
            rule: next.map_or(Rule::None, |_| rule),
            air,
            wet,
            fluid: wet || name == "lava",
            snow: name == "snow",
            smothers_grass: cover.smothers_grass,
            smothers_nylium: cover.smothers_nylium,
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
            next: next.unwrap_or(state),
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
