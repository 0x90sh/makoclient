//! Weather in a 1.21.11 world: the rain and thunder levels the server sends in
//! Game Event packets, rain and snow streaks over the loaded columns, rain
//! splashes and rain sounds around the player, and lightning bolts.
//!
//! The levels and the sky darkening run on the shared `WeatherState` and
//! renderer of the 1.8.9 client, the bolts are in `v774_lightning`. What differs here is the
//! world: heights come from the 1.21.11 block states, and whether a column
//! gets rain, snow or nothing comes from the name of its biome.

use mako_physics_v774::collision::push_block_boxes;
use mako_physics_v774::{Aabb, BlockKind, BlockPhysicsTable, is_wet};
use mako_render::v774::fog::rain_haze;
use mako_render::{RainColumn, WeatherState, WeatherView};
use mako_world_v774::{BlockRegistry, BlockState, Section, World};

use crate::v774_lightning::Lightning;

const REGISTRY_BIOME: &str = "minecraft:worldgen/biome";
const REFRESH_SECONDS: f32 = 0.4;
/// Highest temperature at which precipitation falls as snow.
const SNOW_BELOW: f32 = 0.15;
/// Temperature falls 0.05 for every 40 blocks above this many blocks over the sea.
const COLD_ABOVE_SEA: i32 = 17;
/// The overworld's sea level, until the server names the one of its world.
const SEA_LEVEL: i32 = 63;
/// Raindrops that a tick of full rain tries for each block column of the weather's square. Fitted
/// to 99 splashes a tick in 21 by 21 columns, at every step of the rain's level, and to 27 tries in
/// 11 by 11 (oracle run 52339212615).
const DROPS_PER_COLUMN: f32 = 0.225;
/// Rain levels above this count as raining.
const RAINING_ABOVE: f32 = 0.2;
const HEIGHT_BAND: i32 = 10;
const SOUND_UNDER: (&str, f32, f32) = ("weather.rain", 0.2, 1.0);
const SOUND_ABOVE: (&str, f32, f32) = ("weather.rain.above", 0.1, 0.5);
const LIGHTNING_BOLT: &str = "minecraft:lightning_bolt";

/// Game Event reasons that carry weather.
const EVENT_BEGIN_RAINING: u8 = 1;
const EVENT_END_RAINING: u8 = 2;
const EVENT_RAIN_LEVEL: u8 = 7;
const EVENT_THUNDER_LEVEL: u8 = 8;

#[derive(Debug, Clone, Copy, PartialEq)]
struct Climate {
    temperature: f32,
    precipitation: bool,
}

const fn climate(temperature: f32) -> Climate {
    Climate {
        temperature,
        precipitation: true,
    }
}

const DRY: Climate = Climate {
    temperature: 2.0,
    precipitation: false,
};

/// Temperature and precipitation of a vanilla 1.21.11 biome by registry name,
/// for a server that sends no biome data. Unknown names get the plains climate.
fn biome_climate(name: &str) -> Climate {
    let name = name.strip_prefix("minecraft:").unwrap_or(name);
    match name {
        "desert" | "savanna" | "savanna_plateau" | "windswept_savanna" | "badlands"
        | "eroded_badlands" | "wooded_badlands" | "the_void" | "nether_wastes"
        | "soul_sand_valley" | "crimson_forest" | "warped_forest" | "basalt_deltas" | "the_end"
        | "small_end_islands" | "end_midlands" | "end_highlands" | "end_barrens" => DRY,
        "snowy_plains" | "ice_spikes" | "frozen_river" | "frozen_ocean" => climate(0.0),
        "snowy_taiga" => climate(-0.5),
        "grove" => climate(-0.2),
        "snowy_slopes" => climate(-0.3),
        "frozen_peaks" | "jagged_peaks" => climate(-0.7),
        "snowy_beach" => climate(0.05),
        "old_growth_spruce_taiga" | "taiga" => climate(0.25),
        "old_growth_pine_taiga" => climate(0.3),
        "windswept_hills" | "windswept_gravelly_hills" | "windswept_forest" | "stony_shore" => {
            climate(0.2)
        }
        "meadow"
        | "cherry_grove"
        | "river"
        | "warm_ocean"
        | "lukewarm_ocean"
        | "deep_lukewarm_ocean"
        | "ocean"
        | "deep_ocean"
        | "cold_ocean"
        | "deep_frozen_ocean"
        | "deep_cold_ocean"
        | "lush_caves" => climate(0.5),
        "birch_forest" | "old_growth_birch_forest" => climate(0.6),
        "forest" | "flower_forest" | "dark_forest" | "pale_garden" => climate(0.7),
        "mushroom_fields" => climate(0.9),
        "jungle" | "sparse_jungle" | "bamboo_jungle" => climate(0.95),
        "stony_peaks" => climate(1.0),
        _ => climate(0.8),
    }
}

/// The climate the server's registry gives the biome with this id, or the
/// built-in one of its name when the server sends no data.
fn registry_climate(world: &World, id: i32) -> Climate {
    if let Some(info) = world.registries.biome_info(id) {
        return Climate {
            temperature: info.temperature,
            precipitation: info.precipitation,
        };
    }
    world
        .registries
        .name(REGISTRY_BIOME, id)
        .map_or(climate(0.8), biome_climate)
}

/// Whether the block stops falling rain. Read off drops on 1198 blocks (`rain_blocks_1211`): most
/// blocks that stop a mob or hold a fluid do, and the ones named here differ from that.
pub(crate) fn stops_rain(
    registry: &BlockRegistry,
    physics: &BlockPhysicsTable,
    state: BlockState,
) -> bool {
    let kind = physics.get(registry, state).kind;
    if kind == BlockKind::Air {
        return false;
    }
    if is_wet(registry, state) {
        return true;
    }
    let name = registry.short_name(state).unwrap_or_default();
    let ends = |suffixes: &[&str]| suffixes.iter().any(|suffix| name.ends_with(suffix));
    if matches!(
        name,
        "amethyst_cluster" | "pointed_dripstone" | "sculk_vein"
    ) || ends(&["_amethyst_bud"])
    {
        return true;
    }
    if matches!(
        name,
        "azalea"
            | "flowering_azalea"
            | "candle"
            | "chorus_flower"
            | "cocoa"
            | "comparator"
            | "end_rod"
            | "flower_pot"
            | "heavy_core"
            | "pitcher_plant"
            | "repeater"
            | "sea_pickle"
            | "snow"
    ) || ends(&["_candle", "_skull", "copper_golem_statue"])
        || (name != "piston_head" && ends(&["_head"]))
    {
        return false;
    }
    !matches!(
        kind,
        BlockKind::Air
            | BlockKind::Cobweb
            | BlockKind::PowderSnow
            | BlockKind::SweetBerryBush
            | BlockKind::Climbable
            | BlockKind::Scaffolding { .. }
            | BlockKind::Dripstone(_)
            | BlockKind::LadderNorth
            | BlockKind::LadderSouth
            | BlockKind::LadderEast
            | BlockKind::LadderWest
            | BlockKind::Passable
            | BlockKind::Outlined {
                blocks_motion: false,
                ..
            }
            | BlockKind::Boxes {
                blocks_motion: false,
                ..
            }
    )
}

/// Whether precipitation at height `y` in this climate falls as snow in a world with this sea level.
fn snows_at(climate: Climate, y: i32, sea_level: i32) -> bool {
    let above = y.saturating_sub(sea_level).saturating_sub(COLD_ABOVE_SEA);
    let cold = climate.temperature - above.max(0) as f32 * 0.05 / 40.0;
    cold < SNOW_BELOW
}

/// Biome names that only exist outside the overworld, where the sky does not
/// follow the weather.
fn overworld_biome(name: &str) -> bool {
    let name = name.strip_prefix("minecraft:").unwrap_or(name);
    !matches!(
        name,
        "nether_wastes"
            | "soul_sand_valley"
            | "crimson_forest"
            | "warped_forest"
            | "basalt_deltas"
            | "the_end"
            | "small_end_islands"
            | "end_midlands"
            | "end_highlands"
            | "end_barrens"
    )
}

/// The y one above the highest block that stops rain, or the world floor for
/// an empty column. `None` while the column is not loaded.
pub fn precipitation_height(
    world: &World,
    registry: &BlockRegistry,
    physics: &BlockPhysicsTable,
    x: i32,
    z: i32,
) -> Option<i32> {
    let column = world.column(x >> 4, z >> 4)?;
    let min_y = world.dimension.min_y;
    let (lx, lz) = ((x & 15) as usize, (z & 15) as usize);
    let stops = |state| stops_rain(registry, physics, state);
    for (index, section) in column.sections.iter().enumerate().rev() {
        let base = min_y + index as i32 * 16;
        if let Section::Uniform(state) = section {
            if stops(*state) {
                return Some(base + 16);
            }
            continue;
        }
        for ly in (0..16).rev() {
            if stops(section.get(lx, ly, lz)) {
                return Some(base + ly as i32 + 1);
            }
        }
    }
    Some(min_y)
}

/// What a drop of rain makes where it lands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Drop {
    Splash,
    /// On hot blocks.
    Smoke,
}

#[derive(Debug)]
pub struct Weather {
    state: WeatherState,
    pub lightning: Lightning,
    columns: Vec<RainColumn>,
    cell: Option<[i32; 3]>,
    radius: i32,
    age: f32,
    wet: bool,
    /// Climate by biome registry id, filled as ids turn up.
    climates: Vec<Option<Climate>>,
    rain_counter: i32,
    /// The sea level the server names. Flat worlds have theirs near the bottom, so it snows in more
    /// places there.
    sea_level: i32,
    boxes: Vec<Aabb>,
    /// How much of the rain is in the air's fog.
    haze: f32,
    rng: u64,
}

impl Default for Weather {
    fn default() -> Self {
        Self {
            state: WeatherState::default(),
            lightning: Lightning::default(),
            columns: Vec::new(),
            cell: None,
            radius: 0,
            age: 0.0,
            wet: false,
            climates: Vec::new(),
            rain_counter: 0,
            sea_level: SEA_LEVEL,
            boxes: Vec::new(),
            haze: 0.0,
            rng: 0x2545_F491_4F6C_DD1D,
        }
    }
}

/// One rain sound to play.
#[derive(Debug, Clone, PartialEq)]
pub struct RainSound {
    pub event: &'static str,
    pub at: [f64; 3],
    pub volume: f32,
    pub pitch: f32,
}

impl Weather {
    /// Forgets everything: a new world, or a new dimension.
    pub fn clear(&mut self) {
        self.state.clear();
        self.lightning.clear();
        self.columns.clear();
        self.cell = None;
        self.age = 0.0;
        self.wet = false;
        self.rain_counter = 0;
    }

    /// The biome registry changed: ids may name other biomes now.
    pub fn forget_biomes(&mut self) {
        self.climates.clear();
        self.cell = None;
    }

    pub fn state(&self) -> &WeatherState {
        &self.state
    }

    /// Applies a Game Event packet. Returns whether it was about weather. A level stays until the
    /// next packet: Paper sends begin and end of rain the other way round, so what they are called
    /// must not move it.
    pub fn on_game_event(&mut self, reason: u8, value: f32) -> bool {
        if !matches!(
            reason,
            EVENT_BEGIN_RAINING | EVENT_END_RAINING | EVENT_RAIN_LEVEL | EVENT_THUNDER_LEVEL
        ) {
            return false;
        }
        self.state.apply_server_game_state(reason, value);
        true
    }

    /// What the renderer draws the sky and the light with.
    pub fn view(&self) -> WeatherView {
        WeatherView {
            sky_flash: self.lightning.flash(),
            lit: self.lightning.lit(),
            ..self.state.view_combined()
        }
    }

    pub fn advance(&mut self, seconds: f32) {
        self.state.advance(seconds);
        self.lightning.advance(seconds);
    }

    pub fn columns(&self) -> &[RainColumn] {
        &self.columns
    }

    pub fn is_lightning(kind_name: Option<&str>) -> bool {
        kind_name == Some(LIGHTNING_BOLT)
    }

    /// Whether the sky follows the weather where the player is: false in the
    /// nether and the end.
    pub fn sky_follows(world: &World, eye: [f32; 3]) -> bool {
        let (x, y, z) = (
            eye[0].floor() as i32,
            eye[1].floor() as i32,
            eye[2].floor() as i32,
        );
        world
            .biome(x, y, z)
            .and_then(|id| world.registries.name(REGISTRY_BIOME, id as i32))
            .is_none_or(overworld_biome)
    }

    /// One game tick of the rain's haze around the eye.
    pub fn tick_haze(&mut self, world: &World, eye: [f64; 3]) {
        let [x, y, z] = eye.map(|v| v.floor() as i32);
        let rains = world
            .biome(x, y, z)
            .is_none_or(|biome| self.climate(world, biome).precipitation);
        let light = world.sky_light(x, y, z).unwrap_or(15);
        self.haze = rain_haze(self.haze, self.state.view().rain, light, rains);
    }

    pub fn haze(&self) -> f32 {
        self.haze
    }

    fn climate(&mut self, world: &World, id: u32) -> Climate {
        let index = id as usize;
        if let Some(Some(known)) = self.climates.get(index) {
            return *known;
        }
        let found = registry_climate(world, id as i32);
        if index < 4096 {
            if self.climates.len() <= index {
                self.climates.resize(index + 1, None);
            }
            self.climates[index] = Some(found);
        }
        found
    }

    /// Whether rain (not snow) falls on the block at `(x, y, z)`: it is raining, the sky is open
    /// above the block and the biome rains there.
    pub fn rains_on(
        &mut self,
        world: &World,
        registry: &BlockRegistry,
        physics: &BlockPhysicsTable,
        [x, y, z]: [i32; 3],
    ) -> bool {
        let view = self.state.view();
        if view.rain <= RAINING_ABOVE || !Self::sky_follows(world, [x as f32, y as f32, z as f32]) {
            return false;
        }
        let Some(top) = precipitation_height(world, registry, physics, x, z) else {
            return false;
        };
        if y < top {
            return false;
        }
        let min_y = world.dimension.min_y;
        let max_y = min_y + world.dimension.height as i32 - 1;
        let Some(biome) = world.biome(x, y.clamp(min_y, max_y), z) else {
            return false;
        };
        let climate = self.climate(world, biome);
        climate.precipitation && !snows_at(climate, y, self.sea_level)
    }

    fn collect(
        &mut self,
        world: &World,
        registry: &BlockRegistry,
        physics: &BlockPhysicsTable,
        eye: [f32; 3],
    ) {
        self.columns.clear();
        let [cx, cy, cz] = eye.map(|v| v.floor() as i32);
        let radius = self.radius;
        let min_y = world.dimension.min_y;
        let max_y = min_y + world.dimension.height as i32 - 1;
        for z in cz - radius..=cz + radius {
            for x in cx - radius..=cx + radius {
                let Some(top) = precipitation_height(world, registry, physics, x, z) else {
                    continue;
                };
                // What falls and its light are asked at the height of the eye, over a higher roof at
                // the roof's (oracle runs 52339212615 and 52346044609; the light 52357288405).
                let height = cy.max(top).clamp(min_y, max_y);
                let Some(biome) = world.biome(x, height, z) else {
                    continue;
                };
                let climate = self.climate(world, biome);
                if !climate.precipitation {
                    continue;
                }
                self.columns.push(RainColumn {
                    x,
                    z,
                    top,
                    snow: snows_at(climate, height, self.sea_level),
                    sky: world.sky_light(x, height, z).unwrap_or(15),
                    block: world.block_light(x, height, z).unwrap_or(0),
                });
            }
        }
    }

    /// The sea level of the world the server has put the player in.
    pub fn set_sea_level(&mut self, sea_level: i32) {
        self.sea_level = sea_level;
    }

    /// Rebuilds the rain columns around `eye` about every 0.4 seconds, or at
    /// once when the eye moves into another block. Returns whether the columns
    /// changed and the renderer needs them again.
    #[allow(clippy::too_many_arguments)]
    pub fn refresh(
        &mut self,
        world: &World,
        registry: &BlockRegistry,
        physics: &BlockPhysicsTable,
        eye: [f32; 3],
        radius: i32,
        raining: bool,
        dt: f32,
    ) -> bool {
        if !raining {
            let changed = self.wet;
            self.columns.clear();
            self.cell = None;
            self.age = 0.0;
            self.wet = false;
            return changed;
        }
        let cell = eye.map(|v| v.floor() as i32);
        self.age += dt;
        if self.wet
            && self.cell == Some(cell)
            && self.radius == radius
            && self.age < REFRESH_SECONDS
        {
            return false;
        }
        self.radius = radius;
        self.cell = Some(cell);
        self.age = 0.0;
        self.wet = true;
        self.collect(world, registry, physics, eye);
        true
    }

    fn roll(&mut self) -> u32 {
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 7;
        self.rng ^= self.rng << 17;
        (self.rng >> 32) as u32
    }

    fn unit(&mut self) -> f64 {
        f64::from(self.roll() >> 8) / f64::from(1u32 << 24)
    }

    /// How high a drop lands on the block at `at`, `within` it seen from above, and what it makes
    /// there: on the block's shape or its fluid, whichever is higher at that point
    /// (`1.21.11-rain-splashes`, `r4_tops`).
    fn landing(
        &mut self,
        world: &World,
        registry: &BlockRegistry,
        physics: &BlockPhysicsTable,
        at: [i32; 3],
        within: [f64; 2],
    ) -> (f64, Drop) {
        let [x, y, z] = at;
        let state = world.block(x, y, z).unwrap_or_default();
        let [px, pz] = [f64::from(x) + within[0], f64::from(z) + within[1]];
        self.boxes.clear();
        push_block_boxes(physics.get(registry, state), x, y, z, &mut self.boxes);
        let fluids = [
            physics.fluid(registry, state),
            physics.lava(registry, state),
        ];
        let fluid = f64::from(y) + f64::from(fluids[0].own_height().max(fluids[1].own_height()));
        let height = self
            .boxes
            .iter()
            .filter(|b| (b.min_x..b.max_x).contains(&px) && (b.min_z..b.max_z).contains(&pz))
            .map(|b| b.max_y)
            .fold(fluid, f64::max);
        let hot = match registry.short_name(state) {
            Some("magma_block" | "lava") => true,
            Some("campfire" | "soul_campfire") => registry.property(state, "lit") == Some("true"),
            _ => false,
        };
        (height, if hot { Drop::Smoke } else { Drop::Splash })
    }

    /// Whether rain, not snow, reaches the ground at `[x, y, z]`.
    fn wets(&mut self, world: &World, [x, y, z]: [i32; 3]) -> bool {
        let min_y = world.dimension.min_y;
        let max_y = min_y + world.dimension.height as i32 - 1;
        let Some(biome) = world.biome(x, y.clamp(min_y, max_y), z) else {
            return false;
        };
        let climate = self.climate(world, biome);
        climate.precipitation && !snows_at(climate, y, self.sea_level)
    }

    /// One game tick of rain on the ground around the camera: `splash` gets the places where drops
    /// land and what they make there, and the block under the last of them can make the rain's
    /// sound. With `fewer` (the Particles option on Decreased) half as many drops are tried.
    #[allow(clippy::too_many_arguments)]
    pub fn drops(
        &mut self,
        world: &World,
        registry: &BlockRegistry,
        physics: &BlockPhysicsTable,
        eye: [f64; 3],
        radius: i32,
        rain: f32,
        fewer: bool,
        mut splash: impl FnMut([f64; 3], Drop),
    ) -> Option<RainSound> {
        let [cx, cy, cz] = eye.map(|v| v.floor() as i32);
        let side = 2 * radius.max(0) as u32 + 1;
        let tries = (DROPS_PER_COLUMN * (side * side) as f32 * rain * rain) as u32;
        let tries = if fewer { tries / 2 } else { tries };
        let mut last = None;
        for _ in 0..tries {
            let x = cx + (self.roll() % side) as i32 - radius;
            let z = cz + (self.roll() % side) as i32 - radius;
            let Some(top) = precipitation_height(world, registry, physics, x, z) else {
                continue;
            };
            if (top - cy).abs() > HEIGHT_BAND || !self.wets(world, [x, top, z]) {
                continue;
            }
            let within = [self.unit(), self.unit()];
            let (height, drop) = self.landing(world, registry, physics, [x, top - 1, z], within);
            let [dx, dz] = within;
            splash([f64::from(x) + dx, height, f64::from(z) + dz], drop);
            last = Some([x, top, z]);
        }
        let [x, top, z] = last?;
        let roll = (self.roll() % 3) as i32;
        let counter = self.rain_counter;
        self.rain_counter += 1;
        if roll >= counter {
            return None;
        }
        self.rain_counter = 0;
        let at = [x, top - 1, z].map(|v| f64::from(v) + 0.5);
        let sheltered =
            precipitation_height(world, registry, physics, cx, cz).is_some_and(|roof| roof > cy);
        let (event, volume, pitch) = if at[1] > eye[1] + 1.0 && sheltered {
            SOUND_ABOVE
        } else {
            SOUND_UNDER
        };
        Some(RainSound {
            event,
            at,
            volume,
            pitch,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mako_world_v774::{Dimension, LightSection};

    /// Stone at y 3 under one biome below y 32 and another from there on, 64 blocks wide.
    fn two_biomes(low: &str, high: &str) -> (World, BlockRegistry, BlockPhysicsTable) {
        let registry = BlockRegistry::from_blocks_report(
            br#"{"minecraft:air": {"states": [{"id": 0, "default": true}]},
                 "minecraft:stone": {"states": [{"id": 1, "default": true}]}}"#,
        )
        .unwrap();
        let physics = BlockPhysicsTable::new(&registry);
        let dimension = Dimension::OVERWORLD;
        let mut world = World::new(dimension);
        let names = [low.to_string(), high.to_string()];
        world.registries.set_names(REGISTRY_BIOME, &names);
        let biome = |i: usize| u32::from(dimension.min_y + i as i32 * 16 >= 32);
        for (x, z) in (-2..2).flat_map(|x| (-2..2).map(move |z| (x, z))) {
            world.insert_column(
                x,
                z,
                mako_world_v774::Column {
                    sections: vec![Section::Uniform(0); dimension.sections()],
                    biomes: (0..dimension.sections())
                        .map(|i| mako_world_v774::BiomeSection::Uniform(biome(i)))
                        .collect(),
                    sky_light: Vec::new(),
                    block_light: Vec::new(),
                    block_entities: Default::default(),
                },
            );
        }
        for (x, z) in (-32..32).flat_map(|x| (-32..32).map(move |z| (x, z))) {
            world.set_block(x, 3, z, 1);
        }
        (world, registry, physics)
    }

    #[test]
    fn the_built_in_climates_are_the_real_clients() {
        let data: serde_json::Value = serde_json::from_str(include_str!(
            "../../mako-difftest/traces/1.21.11-sound-music3/registry.json"
        ))
        .unwrap();
        let biomes = data["minecraft:worldgen/biome"].as_object().unwrap();
        assert_eq!(biomes.len(), 65);
        for (name, entry) in biomes {
            let ours = biome_climate(name);
            let rains = entry["has_precipitation"].as_bool().unwrap();
            assert_eq!(ours.precipitation, rains, "{name}");
            if rains {
                let real = entry["temperature"].as_f64().unwrap() as f32;
                assert_eq!(ours.temperature, real, "{name}");
            }
        }
    }

    #[test]
    fn biomes_pick_rain_snow_or_nothing() {
        assert!(!biome_climate("minecraft:desert").precipitation);
        assert!(!biome_climate("minecraft:nether_wastes").precipitation);
        assert!(biome_climate("minecraft:plains").precipitation);
        assert!(biome_climate("minecraft:plains").temperature >= SNOW_BELOW);
        assert!(biome_climate("minecraft:snowy_plains").temperature < SNOW_BELOW);
        assert!(biome_climate("minecraft:frozen_peaks").temperature < SNOW_BELOW);
        // deep_frozen_ocean is 0.5 in the biome data (only the frozen modifier makes ice), so it rains.
        assert!(biome_climate("minecraft:deep_frozen_ocean").temperature >= SNOW_BELOW);
        assert!(biome_climate("some_mod:odd").temperature >= SNOW_BELOW);
    }

    #[test]
    fn snow_starts_below_the_cold_line_and_higher_up() {
        assert!(!snows_at(biome_climate("minecraft:plains"), 64, SEA_LEVEL));
        assert!(snows_at(
            biome_climate("minecraft:snowy_plains"),
            64,
            SEA_LEVEL
        ));
        assert!(!snows_at(climate(0.2), 80, SEA_LEVEL));
        assert!(snows_at(climate(0.2), 200, SEA_LEVEL));
    }

    #[test]
    fn only_overworld_biomes_darken_the_sky() {
        assert!(overworld_biome("minecraft:desert"));
        assert!(!overworld_biome("minecraft:the_end"));
        assert!(!overworld_biome("minecraft:basalt_deltas"));
    }

    #[test]
    fn weather_game_events_set_the_levels_and_others_are_ignored() {
        let mut weather = Weather::default();
        assert!(!weather.on_game_event(3, 1.0));
        assert!(weather.on_game_event(EVENT_BEGIN_RAINING, 0.0));
        assert!(weather.on_game_event(EVENT_RAIN_LEVEL, 0.6));
        assert!(weather.on_game_event(EVENT_THUNDER_LEVEL, 0.4));
        let view = weather.state().view();
        assert_eq!((view.rain, view.thunder), (0.6, 0.4));
        assert!(weather.on_game_event(EVENT_END_RAINING, 0.0));
        assert!(weather.on_game_event(EVENT_RAIN_LEVEL, 0.0));
        weather.advance(1.0);
        assert_eq!(weather.state().view().rain, 0.0);
    }

    /// `weather rain` and `weather clear` on a Paper server: past a level of 0.2 it sends END where
    /// a vanilla server sends BEGIN, and the other way round when the rain stops.
    #[test]
    fn rain_on_a_paper_server_stays_until_the_server_ends_it() {
        let mut weather = Weather::default();
        let mut rain = |events: &[(u8, f32)], seconds: usize| {
            for &(reason, value) in events {
                assert!(weather.on_game_event(reason, value));
            }
            for _ in 0..seconds * 20 {
                weather.advance(0.05);
            }
            weather.state().view().rain
        };
        for step in 1..=100u8 {
            let level = f32::from(step) / 100.0;
            if step == 21 {
                rain(&[(EVENT_END_RAINING, 0.0)], 0);
            }
            assert_eq!(rain(&[(EVENT_RAIN_LEVEL, level)], 0), level);
        }
        assert_eq!(
            rain(&[], 60),
            1.0,
            "the server sends nothing while it rains"
        );
        for step in (0..100u8).rev() {
            let level = f32::from(step) / 100.0;
            if step == 20 {
                rain(&[(EVENT_BEGIN_RAINING, 0.0)], 0);
            }
            assert_eq!(rain(&[(EVENT_RAIN_LEVEL, level)], 0), level);
        }
        assert_eq!(rain(&[], 60), 0.0);
    }

    fn game_event(hex: &str) -> (u8, f32) {
        let bytes = u64::from_str_radix(hex, 16).unwrap();
        ((bytes >> 32) as u8, f32::from_bits(bytes as u32))
    }

    /// A vanilla server sends the level every tick while it changes, so it alone decides there too.
    #[test]
    fn rain_and_thunder_on_a_vanilla_server_are_the_last_level_it_sent() {
        let trace: serde_json::Value = serde_json::from_str(include_str!(
            "../../mako-difftest/traces/1.21.11-survival-loop/30_weather.json"
        ))
        .unwrap();
        let events: Vec<(u64, u8, f32)> = trace["traffic"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|p| p["name"] == "minecraft:game_event")
            .map(|p| {
                let (reason, value) = game_event(p["wire"].as_str().unwrap());
                (p["tick"].as_u64().unwrap(), reason, value)
            })
            .collect();
        for named in [EVENT_BEGIN_RAINING, EVENT_END_RAINING] {
            assert!(events.iter().any(|&(_, reason, _)| reason == named));
        }
        let mut weather = Weather::default();
        let (mut rain, mut thunder, mut most) = (0.0, 0.0, 0.0f32);
        for tick in 0..=400 {
            for &(_, reason, value) in events.iter().filter(|event| event.0 == tick) {
                assert!(weather.on_game_event(reason, value));
                match reason {
                    EVENT_RAIN_LEVEL => rain = value,
                    EVENT_THUNDER_LEVEL => thunder = value,
                    _ => {}
                }
            }
            weather.advance(0.05);
            let shown = weather.state().view();
            assert_eq!((shown.rain, shown.thunder), (rain, thunder), "tick {tick}");
            most = most.max(rain);
        }
        assert_eq!((rain, most), (0.0, 1.0));
    }

    /// Begin and end without a level behind them, and levels with silence after them, against what
    /// the real client had (`weather_levels`, oracle run 52882696499).
    #[test]
    fn rain_without_a_level_every_tick_is_the_real_clients() {
        let read = |text: &str| serde_json::from_str::<serde_json::Value>(text).unwrap();
        let scenarios = read(include_str!(
            "../../mako-difftest/scenarios/1.21.11-network/weather.json"
        ));
        let shown = read(include_str!(
            "../../mako-difftest/traces/1.21.11-network/weather-shown.json"
        ));
        let script = scenarios
            .as_array()
            .unwrap()
            .iter()
            .find(|scenario| scenario["name"] == "weather_levels")
            .map(|scenario| scenario["script"].as_array().unwrap())
            .unwrap();
        let mut sent = script.iter().peekable();
        let mut weather = Weather::default();
        let mut clock = 0;
        let mut probes = 0;
        for probe in shown.as_array().unwrap() {
            let Some(real) = probe["rain"].as_f64() else {
                continue;
            };
            let tick = probe["levelTicks"].as_u64().unwrap();
            while let Some(entry) = sent.next_if(|e| e["at"].as_u64().unwrap() < tick * 50) {
                let events = entry["events"].as_array();
                for event in events.map_or(std::slice::from_ref(entry), Vec::as_slice) {
                    let (reason, value) = game_event(event["hex"].as_str().unwrap());
                    assert!(weather.on_game_event(reason, value));
                }
            }
            for _ in clock..tick {
                weather.advance(0.05);
            }
            clock = tick;
            let ours = weather.state().view().rain;
            assert_eq!(f64::from(ours), real, "tick {tick}");
            probes += 1;
        }
        assert_eq!((probes, sent.count()), (15, 0));
    }

    #[test]
    fn a_lightning_strike_lights_the_world_and_a_little_of_the_sky() {
        let mut weather = Weather::default();
        weather.lightning.strike(4, [1.0, 64.0, 2.0]);
        assert_eq!(weather.view(), WeatherView::default());
        weather.advance(0.075);
        let view = weather.view();
        assert!(view.lit);
        assert!((view.sky_flash - 0.5).abs() < 1e-3);
        weather.clear();
        assert_eq!(weather.view(), WeatherView::default());
        assert!(Weather::is_lightning(Some("minecraft:lightning_bolt")));
        assert!(!Weather::is_lightning(Some("minecraft:zombie")));
    }

    /// What falls in the air goes by the biome at the height of the eye (oracle run 52339212615):
    /// rain below y 32 and none above, the other way round, and snow in place of none.
    #[test]
    fn the_air_shows_what_falls_at_the_height_of_the_eye() {
        for (low, high, below, above) in [
            ("minecraft:plains", "minecraft:desert", Some(false), None),
            ("minecraft:desert", "minecraft:plains", None, Some(false)),
            (
                "minecraft:snowy_plains",
                "minecraft:plains",
                Some(true),
                Some(false),
            ),
            (
                "minecraft:plains",
                "minecraft:snowy_plains",
                Some(false),
                Some(true),
            ),
        ] {
            let (world, registry, physics) = two_biomes(low, high);
            let mut weather = Weather::default();
            for (eye, falls) in [
                (5.62, below),
                (29.62, below),
                (35.62, above),
                (57.62, above),
            ] {
                let eye_at = [0.5, eye, 0.5];
                let new = weather.refresh(&world, &registry, &physics, eye_at, 10, true, 0.0);
                assert!(new, "the eye is in another block");
                let columns = weather.columns();
                assert_eq!(
                    columns.len(),
                    if falls.is_some() { 441 } else { 0 },
                    "{eye}"
                );
                assert!(columns.iter().all(|c| Some(c.snow) == falls && c.top == 4));
            }
        }
    }

    /// High over a floor of sea lanterns the rain is as dark as over smooth stone, on the ground it
    /// is bright (oracle run 52357288405, `l0_bright` and `l1_dark`).
    #[test]
    fn falling_rain_has_the_light_at_the_height_of_the_eye() {
        let (mut world, registry, physics) = two_biomes("minecraft:plains", "minecraft:plains");
        let min_y = Dimension::OVERWORLD.min_y;
        for (x, z) in (-2..2).flat_map(|x| (-2..2).map(move |z| (x, z))) {
            let mut column = world.column(x, z).unwrap().clone();
            column.block_light = (0..Dimension::OVERWORLD.light_sections() as i32)
                .map(|i| LightSection::Uniform(if min_y + (i - 1) * 16 < 16 { 14 } else { 0 }))
                .collect();
            world.insert_column(x, z, column);
        }
        for x in -10..=10 {
            world.set_block(x, 40, 5, 1);
        }
        let mut weather = Weather::default();
        for (eye, expected) in [(5.62, 14), (15.62, 14), (16.62, 0)] {
            weather.refresh(&world, &registry, &physics, [0.5, eye, 0.5], 10, true, 0.0);
            for column in weather.columns() {
                let roofed = column.z == 5;
                assert_eq!(column.top, if roofed { 41 } else { 4 });
                assert_eq!(column.block, if roofed { 0 } else { expected }, "{eye}");
            }
        }
    }

    /// Over a roof higher than the eye it is the roof's height that counts (oracle run 52346044609,
    /// `r2_roof_rain_above` and `r3_roof_snow_above`).
    #[test]
    fn over_a_roof_falls_what_belongs_to_its_height() {
        for (low, over_the_ground) in [("minecraft:desert", 0), ("minecraft:plains", 14 * 21)] {
            let (mut world, registry, physics) = two_biomes(low, "minecraft:snowy_plains");
            for (x, z) in (4..=10).flat_map(|x| (-10..=10).map(move |z| (x, z))) {
                world.set_block(x, 36, z, 1);
            }
            let mut weather = Weather::default();
            let eye = [0.5, 27.62, 0.5];
            weather.refresh(&world, &registry, &physics, eye, 10, true, 0.0);
            let under = |snow| weather.columns().iter().filter(move |c| c.snow == snow);
            assert_eq!(under(false).count(), over_the_ground);
            assert_eq!(under(true).count(), 7 * 21);
            assert!(under(true).all(|c| c.x >= 4 && c.top == 37));
        }
    }

    /// Splashes and the sound ask at the ground: 99 a tick below the border, also while the eye is
    /// above it, and none on a dry ground under rain. Above ten blocks they end.
    #[test]
    fn splashes_and_their_sound_go_by_the_ground() {
        let mut heard = Vec::new();
        let mut count = |low, high, eye: f64, radius, rain, fewer| {
            let (world, registry, physics) = two_biomes(low, high);
            let mut weather = Weather::default();
            let mut splashes = 0;
            for _ in 0..43 {
                let at = [0.5, eye, 0.5];
                let sound = weather.drops(
                    &world,
                    &registry,
                    &physics,
                    at,
                    radius,
                    rain,
                    fewer,
                    |[x, y, z], drop| {
                        assert_eq!((y, drop), (4.0, Drop::Splash));
                        let far = f64::from(radius);
                        assert!((-far..far + 1.0).contains(&x) && (-far..far + 1.0).contains(&z));
                        splashes += 1;
                    },
                );
                heard.extend(sound.map(|sound| (eye, sound)));
            }
            splashes as f32 / 43.0
        };
        let (plains, desert) = ("minecraft:plains", "minecraft:desert");
        assert_eq!(count(plains, desert, 5.62, 10, 1.0, false), 99.0);
        assert_eq!(count(plains, desert, 14.62, 10, 1.0, false), 99.0);
        assert_eq!(count(plains, desert, 15.62, 10, 1.0, false), 0.0);
        assert_eq!(count(desert, plains, 5.62, 10, 1.0, false), 0.0);
        assert_eq!(
            count("minecraft:snowy_plains", plains, 5.62, 10, 1.0, false),
            0.0
        );
        assert_eq!(count(plains, desert, 5.62, 5, 1.0, false), 27.0);
        assert_eq!(count(plains, desert, 5.62, 3, 1.0, false), 11.0);
        // The Particles option on Decreased; two in three of them are then made.
        assert_eq!(count(plains, desert, 5.62, 10, 1.0, true), 49.0);
        // The recorded ramp: 0.98, 0.92, 0.84, 0.71 and 0.6 of the full level.
        for (rain, splashes) in [(0.98, 95.0), (0.92, 83.0), (0.84, 70.0), (0.71, 50.0)] {
            assert_eq!(
                count(plains, desert, 5.62, 10, rain, false),
                splashes,
                "{rain}"
            );
        }
        assert_eq!(count(plains, desert, 5.62, 10, 0.0, false), 0.0);
        assert!(
            heard.len() > 80,
            "one in about three ticks: {}",
            heard.len()
        );
        for (_, sound) in heard {
            assert_eq!(sound.event, "weather.rain");
            // The middle of the block under the last splash.
            assert_eq!(sound.at.map(f64::fract).map(f64::abs), [0.5; 3]);
            assert_eq!(sound.at[1], 3.5);
        }
    }

    /// Where 20 kinds of ground stop the drops, and on how much of the block, in run 52342146405
    /// (`1.21.11-rain-splashes`, `r4_tops`); lava and the soul campfire in 52348848430 (`5_lava`).
    #[test]
    fn drops_land_on_the_shape_of_the_block() {
        let report = br#"{
            "minecraft:air": {"states": [{"id": 0, "default": true}]},
            "minecraft:smooth_stone_slab": {"states": [
                {"id": 1, "default": true, "properties": {"type": "bottom", "waterlogged": "false"}},
                {"id": 2, "properties": {"type": "top", "waterlogged": "false"}}]},
            "minecraft:water": {"states": [{"id": 3, "default": true, "properties": {"level": "0"}}]},
            "minecraft:magma_block": {"states": [{"id": 4, "default": true}]},
            "minecraft:campfire": {"states": [
                {"id": 5, "default": true, "properties": {"facing": "north", "lit": "true",
                    "signal_fire": "false", "waterlogged": "false"}},
                {"id": 6, "properties": {"facing": "north", "lit": "false",
                    "signal_fire": "false", "waterlogged": "false"}}]},
            "minecraft:oak_fence": {"states": [{"id": 7, "default": true, "properties": {
                "east": "true", "north": "true", "south": "true", "waterlogged": "false",
                "west": "false"}}]},
            "minecraft:farmland": {"states": [
                {"id": 8, "default": true, "properties": {"moisture": "0"}}]},
            "minecraft:chest": {"states": [{"id": 9, "default": true, "properties": {
                "facing": "north", "type": "single", "waterlogged": "false"}}]},
            "minecraft:iron_bars": {"states": [{"id": 10, "default": true, "properties": {
                "east": "false", "north": "true", "south": "true", "waterlogged": "false",
                "west": "false"}}]},
            "minecraft:oak_stairs": {"states": [{"id": 11, "default": true, "properties": {
                "facing": "north", "half": "bottom", "shape": "straight",
                "waterlogged": "false"}}]},
            "minecraft:oak_leaves": {"states": [{"id": 12, "default": true, "properties": {
                "distance": "7", "persistent": "true", "waterlogged": "false"}}]},
            "minecraft:white_carpet": {"states": [{"id": 13, "default": true}]},
            "minecraft:lava": {"states": [{"id": 14, "default": true, "properties": {"level": "0"}}]},
            "minecraft:soul_campfire": {"states": [
                {"id": 15, "default": true, "properties": {"facing": "north", "lit": "true",
                    "signal_fire": "false", "waterlogged": "false"}}]}
        }"#;
        let registry = BlockRegistry::from_blocks_report(report).unwrap();
        let physics = BlockPhysicsTable::new(&registry);
        let mut weather = Weather::default();
        // The state, what the drops make, and the share of them at each height.
        type Heights = [(f64, f32); 2];
        let cases: [(u32, Drop, Heights); 15] = [
            (1, Drop::Splash, [(0.5, 1.0), (0.0, 0.0)]),
            (2, Drop::Splash, [(1.0, 1.0), (0.0, 0.0)]),
            (3, Drop::Splash, [(8.0 / 9.0, 1.0), (0.0, 0.0)]),
            (4, Drop::Smoke, [(1.0, 1.0), (0.0, 0.0)]),
            (5, Drop::Smoke, [(0.4375, 1.0), (0.0, 0.0)]),
            (6, Drop::Splash, [(0.4375, 1.0), (0.0, 0.0)]),
            (7, Drop::Splash, [(1.5, 0.344), (0.0, 0.656)]),
            (8, Drop::Splash, [(0.9375, 1.0), (0.0, 0.0)]),
            (9, Drop::Splash, [(0.875, 0.764), (0.0, 0.236)]),
            (10, Drop::Splash, [(1.0, 0.124), (0.0, 0.876)]),
            (11, Drop::Splash, [(1.0, 0.524), (0.5, 0.476)]),
            (12, Drop::Splash, [(1.0, 1.0), (0.0, 0.0)]),
            (0, Drop::Splash, [(0.0, 1.0), (0.0, 0.0)]),
            (14, Drop::Smoke, [(8.0 / 9.0, 1.0), (0.0, 0.0)]),
            (15, Drop::Smoke, [(0.4375, 1.0), (0.0, 0.0)]),
        ];
        for (state, expected, heights) in cases {
            let mut world = two_biomes("minecraft:plains", "minecraft:plains").0;
            world.set_block(3, 4, 5, state);
            let mut seen = [0u32; 2];
            for i in 0..64 * 64 {
                let within = [i % 64, i / 64].map(|v| (f64::from(v) + 0.5) / 64.0);
                let (y, drop) = weather.landing(&world, &registry, &physics, [3, 4, 5], within);
                assert_eq!(drop, expected, "{state}");
                let known = heights.iter().position(|(h, _)| (y - 4.0 - h).abs() < 1e-6);
                seen[known.unwrap_or_else(|| panic!("{state} at {y}"))] += 1;
            }
            for (count, (height, share)) in seen.into_iter().zip(heights) {
                let ours = count as f32 / (64.0 * 64.0);
                assert!(
                    (ours - share).abs() < 0.03,
                    "{state} at {height}: {ours}, not {share}"
                );
            }
        }
        // Rain falls past a carpet: the drops land on what it lies on.
        assert!(!stops_rain(&registry, &physics, 13));
    }

    /// Under a roof rain on it is quieter and lower (`weather.rain.above`, same run).
    #[test]
    fn rain_on_the_roof_sounds_from_above() {
        let (mut world, registry, physics) = two_biomes("minecraft:plains", "minecraft:plains");
        for (x, z) in (-11..=11).flat_map(|x| (-11..=11).map(move |z| (x, z))) {
            world.set_block(x, 10, z, 1);
        }
        let mut weather = Weather::default();
        let sound = (0..20).find_map(|_| {
            let eye = [0.5, 5.62, 0.5];
            weather.drops(&world, &registry, &physics, eye, 10, 1.0, false, |_, _| {})
        });
        let sound = sound.unwrap();
        assert_eq!(sound.event, "weather.rain.above");
        assert_eq!((sound.volume, sound.pitch, sound.at[1]), (0.1, 0.5, 10.5));
    }

    #[test]
    fn an_unloaded_column_has_no_height() {
        let world = World::new(Dimension::OVERWORLD);
        let registry = BlockRegistry::empty();
        let physics = BlockPhysicsTable::new(&registry);
        assert_eq!(
            precipitation_height(&world, &registry, &physics, 3, 3),
            None
        );
    }

    #[test]
    fn refresh_only_rebuilds_when_it_rains_and_it_is_time() {
        let world = World::new(Dimension::OVERWORLD);
        let registry = BlockRegistry::empty();
        let physics = BlockPhysicsTable::new(&registry);
        let mut weather = Weather::default();
        let eye = [0.0, 70.0, 0.0];
        assert!(!weather.refresh(&world, &registry, &physics, eye, 3, false, 0.1));
        assert!(weather.refresh(&world, &registry, &physics, eye, 3, true, 0.1));
        assert!(!weather.refresh(&world, &registry, &physics, eye, 3, true, 0.1));
        assert!(weather.refresh(&world, &registry, &physics, [20.0, 70.0, 0.0], 3, true, 0.1));
        assert!(weather.refresh(
            &world,
            &registry,
            &physics,
            [20.0, 70.0, 0.0],
            3,
            false,
            0.1
        ));
    }
}
