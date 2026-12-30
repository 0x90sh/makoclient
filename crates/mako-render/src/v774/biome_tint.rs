//! 1.21.11 biome colours: grass, foliage, dry foliage and water, the sky and the fog.
//!
//! The three colour maps (`textures/colormap/{grass,foliage,dry_foliage}.png`) come from the player's
//! own install, read once at start. What a biome is like (temperature, downfall, the colour overrides,
//! the grass modifier and the sky colour) is what the server says; where it only names a biome, the
//! install's own definition counts (`data/minecraft/worldgen/biome/*.json`). Nothing of it is committed.
//!
//! The colour of a block is the average over the square around it that the Biome Blend option
//! sets (5x5 by default), taken at the block's own height.

use std::collections::HashMap;
use std::sync::OnceLock;

use mako_assets::{Image, VersionJar};
pub use mako_world_v774::environment::GrassModifier;
use mako_world_v774::environment::{BiomeInfo, FogEnd, biome_file};
use mako_world_v774::{BiomeId, World};

use super::fog::{WATER_COLOR, WATER_END};

/// The biome registry of the configuration phase.
pub const BIOME_REGISTRY_NAME: &str = "minecraft:worldgen/biome";
const MAP_SIDE: usize = 256;
const BIOME_DIR: &str = "data/minecraft/worldgen/biome/";
const SWAMP_LIGHT: [u8; 3] = [0x6A, 0x70, 0x39];
const SWAMP_DARK: [u8; 3] = [0x4C, 0x76, 0x3C];
const SWAMP_SPLIT: f64 = -0.1;
const DARK_FOREST_ADD: u32 = 0x28_340A;

/// What a block tint is read from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    Grass,
    Foliage,
    DryFoliage,
    Water,
}

/// The parts of a biome definition that decide colours.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BiomeVisual {
    pub temperature: f32,
    pub downfall: f32,
    pub grass: Option<[u8; 3]>,
    pub foliage: Option<[u8; 3]>,
    pub dry_foliage: Option<[u8; 3]>,
    pub water: [u8; 3],
    pub water_fog: Option<[u8; 3]>,
    /// Where the water fog is thickest.
    pub water_fog_end: f32,
    pub sky: Option<[u8; 3]>,
    pub fog: Option<[u8; 3]>,
    pub modifier: GrassModifier,
}

impl BiomeVisual {
    /// The sky colour as floats (the plains one when the biome has none).
    pub fn sky_rgb(&self) -> [f32; 3] {
        self.sky
            .unwrap_or(Self::plains().sky.unwrap_or([0x78, 0xA7, 0xFF]))
            .map(|c| f32::from(c) / 255.0)
    }

    /// The fog colour as floats: the biome's own, or the overworld default.
    pub fn fog_rgb(&self) -> [f32; 3] {
        self.fog
            .unwrap_or([0xC0, 0xD8, 0xFF])
            .map(|c| f32::from(c) / 255.0)
    }

    /// The water fog colour as floats: the biome's own, or the default.
    pub fn water_fog_rgb(&self) -> [f32; 3] {
        self.water_fog
            .unwrap_or(WATER_COLOR)
            .map(|c| f32::from(c) / 255.0)
    }

    /// The plains values, used for biome names the install does not define.
    pub fn plains() -> Self {
        Self {
            temperature: 0.8,
            downfall: 0.4,
            grass: None,
            foliage: None,
            dry_foliage: None,
            water: [0x3F, 0x76, 0xE4],
            water_fog: None,
            water_fog_end: WATER_END,
            sky: Some([0x78, 0xA7, 0xFF]),
            fog: None,
            modifier: GrassModifier::None,
        }
    }

    /// A biome as a data pack or the server describes it.
    fn of(info: &BiomeInfo) -> Self {
        let look = &info.look;
        Self {
            temperature: info.temperature,
            downfall: look.downfall,
            grass: look.grass,
            foliage: look.foliage,
            dry_foliage: look.dry_foliage,
            water: look.water.unwrap_or(Self::plains().water),
            water_fog: look.water_fog,
            water_fog_end: match look.water_fog_end {
                Some(FogEnd::Blocks(blocks)) => blocks,
                Some(FogEnd::Times(part)) => (WATER_END * part).min(f32::MAX),
                None => WATER_END,
            },
            sky: look.sky,
            fog: look.fog,
            modifier: look.grass_modifier,
        }
    }
}

/// The colour maps and every biome of the install.
#[derive(Debug)]
pub struct BiomeTints {
    biomes: HashMap<String, BiomeVisual>,
    plains: BiomeVisual,
    maps: [Vec<[u8; 3]>; 3],
}

static TINTS: OnceLock<BiomeTints> = OnceLock::new();

/// The installed tables, or `None` before [`install_from_jar`] (tests, checker atlas).
pub fn installed() -> Option<&'static BiomeTints> {
    TINTS.get()
}

pub fn install(tints: BiomeTints) -> bool {
    TINTS.set(tints).is_ok()
}

/// Reads the colour maps and the biome definitions from the jar and installs them.
pub fn install_from_jar(jar: &mut VersionJar) {
    match BiomeTints::from_jar(jar) {
        Some(tints) => {
            log::info!("1.21.11 biome colours: {} biomes", tints.biomes.len());
            install(tints);
        }
        None => log::warn!("cannot read the 1.21.11 biome colours, plains colours are used"),
    }
}

fn map_lookup(map: &Image) -> Option<Vec<[u8; 3]>> {
    if map.width == 0
        || map.width != map.height
        || !(map.width as usize).is_multiple_of(MAP_SIDE)
        || map.rgba.len() != (map.width * map.height * 4) as usize
    {
        return None;
    }
    let scale = map.width as usize / MAP_SIDE;
    let mut out = vec![[0xFF; 3]; MAP_SIDE * MAP_SIDE];
    for (index, texel) in out.iter_mut().enumerate() {
        let (x, y) = (index % MAP_SIDE, index / MAP_SIDE);
        let i = ((y * scale) * map.width as usize + x * scale) * 4;
        if let Some(&[r, g, b]) = map.rgba.get(i..i + 3) {
            *texel = [r, g, b];
        }
    }
    Some(out)
}

impl BiomeTints {
    pub fn from_jar(jar: &mut VersionJar) -> Option<Self> {
        let mut read_map = |name: &str| {
            let bytes = jar
                .read(&format!("assets/minecraft/textures/colormap/{name}.png"))
                .ok()?;
            map_lookup(&mako_assets::decode_png(&bytes).ok()?)
        };
        let grass = read_map("grass")?;
        let foliage = read_map("foliage")?;
        let dry = read_map("dry_foliage").unwrap_or_else(|| foliage.clone());
        let mut biomes = HashMap::new();
        for path in jar.names_with(BIOME_DIR, ".json") {
            let Some(name) = path
                .strip_prefix(BIOME_DIR)
                .and_then(|n| n.strip_suffix(".json"))
            else {
                continue;
            };
            let Ok(bytes) = jar.read(&path) else { continue };
            if let Some(info) = biome_file(&bytes) {
                biomes.insert(name.to_string(), BiomeVisual::of(&info));
            }
        }
        if biomes.is_empty() {
            return None;
        }
        Some(Self {
            biomes,
            plains: BiomeVisual::plains(),
            maps: [grass, foliage, dry],
        })
    }

    #[cfg(test)]
    pub(crate) fn from_parts(
        maps: [Vec<[u8; 3]>; 3],
        biomes: HashMap<String, BiomeVisual>,
    ) -> Self {
        Self {
            biomes,
            plains: BiomeVisual::plains(),
            maps,
        }
    }

    /// The biome with this registry id: as the server describes it, else the install's own of that
    /// name.
    pub fn biome(&self, world: &World, id: BiomeId) -> BiomeVisual {
        let (registries, id) = (&world.registries, id as i32);
        match registries.biome_info(id) {
            Some(info) => BiomeVisual::of(info),
            None => *self.visual(registries.name(BIOME_REGISTRY_NAME, id).unwrap_or_default()),
        }
    }

    /// The definition of a registry name such as `minecraft:swamp`; plains for unknown names.
    pub fn visual(&self, name: &str) -> &BiomeVisual {
        let short = name.strip_prefix("minecraft:").unwrap_or(name);
        self.biomes.get(short).unwrap_or(&self.plains)
    }

    fn map(&self, index: usize, temperature: f32, downfall: f32) -> [u8; 3] {
        let temperature = f64::from(temperature.clamp(0.0, 1.0));
        let downfall = f64::from(downfall.clamp(0.0, 1.0)) * temperature;
        let x = ((1.0 - temperature) * 255.0) as usize;
        let y = ((1.0 - downfall) * 255.0) as usize;
        self.maps[index][y * MAP_SIDE + x]
    }

    /// The colour of one block column of this biome, before blending.
    pub fn colour(&self, visual: &BiomeVisual, source: Source, x: i32, z: i32) -> [u8; 3] {
        let (t, d) = (visual.temperature, visual.downfall);
        match source {
            Source::Water => visual.water,
            Source::Foliage => visual.foliage.unwrap_or_else(|| self.map(1, t, d)),
            Source::DryFoliage => visual.dry_foliage.unwrap_or_else(|| self.map(2, t, d)),
            Source::Grass => {
                let base = visual.grass.unwrap_or_else(|| self.map(0, t, d));
                match visual.modifier {
                    GrassModifier::None => base,
                    GrassModifier::DarkForest => dark_forest(base),
                    GrassModifier::Swamp => swamp_grass(x, z),
                }
            }
        }
    }
}

/// The grass of a swamp, the only colour that differs within a biome.
pub(super) fn swamp_grass(x: i32, z: i32) -> [u8; 3] {
    if crate::biome_colors::swamp_noise_at(x, z) < SWAMP_SPLIT {
        SWAMP_DARK
    } else {
        SWAMP_LIGHT
    }
}

fn dark_forest(colour: [u8; 3]) -> [u8; 3] {
    let packed = u32::from(colour[0]) << 16 | u32::from(colour[1]) << 8 | u32::from(colour[2]);
    let mixed = ((packed & 0xFE_FEFE) + DARK_FOREST_ADD) >> 1;
    [(mixed >> 16) as u8, (mixed >> 8) as u8, mixed as u8]
}

/// Weights of the six biome cells the sky and fog blend over, per axis.
const KERNEL: [f64; 7] = [0.0, 1.0, 4.0, 6.0, 4.0, 1.0, 0.0];

/// A colour that depends on the biome (sky, fog), smoothed over the cells around `pos` with
/// the Gaussian kernel the client uses, so it fades across biome borders. `value` gets each
/// cell's biome; cells outside the loaded world count as plains.
pub fn blend_around(
    world: &World,
    tints: &BiomeTints,
    pos: [f64; 3],
    value: impl Fn(&BiomeVisual) -> [f32; 3],
) -> [f32; 3] {
    let cell = [
        (pos[0] - 2.0) * 0.25,
        (pos[1] - 2.0) * 0.25,
        (pos[2] - 2.0) * 0.25,
    ];
    let base = cell.map(|c| c.floor());
    let frac = [cell[0] - base[0], cell[1] - base[1], cell[2] - base[2]];
    let weights = |axis: usize| -> [f64; 6] {
        std::array::from_fn(|i| KERNEL[i + 1] * (1.0 - frac[axis]) + KERNEL[i] * frac[axis])
    };
    let (wx, wy, wz) = (weights(0), weights(1), weights(2));
    let mut sum = [0.0f64; 3];
    let mut total = 0.0f64;
    // Nearly always all of the cells are of one biome.
    let mut last: Option<(Option<BiomeId>, [f32; 3])> = None;
    for (i, wx) in wx.iter().enumerate() {
        for (j, wy) in wy.iter().enumerate() {
            for (k, wz) in wz.iter().enumerate() {
                let w = wx * wy * wz;
                if w == 0.0 {
                    continue;
                }
                // The cell's position in blocks.
                let bx = (base[0] as i32 - 2 + i as i32) * 4;
                let by = (base[1] as i32 - 2 + j as i32) * 4;
                let bz = (base[2] as i32 - 2 + k as i32) * 4;
                let by = by.clamp(
                    world.dimension.min_y,
                    world.dimension.min_y + world.dimension.height as i32 - 1,
                );
                let biome = world.biome(bx, by, bz);
                let colour = match last {
                    Some((known, colour)) if known == biome => colour,
                    _ => value(&biome.map_or(tints.plains, |id| tints.biome(world, id))),
                };
                last = Some((biome, colour));
                for (acc, channel) in sum.iter_mut().zip(colour) {
                    *acc += w * f64::from(channel);
                }
                total += w;
            }
        }
    }
    if total <= 0.0 {
        return value(&tints.plains);
    }
    sum.map(|acc| (acc / total) as f32)
}

/// `0xRRGGBB` of a colour.
pub fn pack_rgb(colour: [u8; 3]) -> u32 {
    u32::from(colour[0]) << 16 | u32::from(colour[1]) << 8 | u32::from(colour[2])
}

#[cfg(test)]
mod tests {
    use mako_protocol::v774::configuration::{Registry, RegistryEntry};
    use mako_protocol::v774::nbt::Nbt;
    use mako_world_v774::{Dimension, RegistryLookups};
    use serde_json::Value;

    use super::*;

    fn gradient_map() -> Vec<[u8; 3]> {
        (0..MAP_SIDE * MAP_SIDE)
            .map(|i| [(i % MAP_SIDE) as u8, (i / MAP_SIDE) as u8, 7])
            .collect()
    }

    fn tints() -> BiomeTints {
        let mut biomes = HashMap::new();
        biomes.insert(
            "swamp".to_string(),
            BiomeVisual {
                modifier: GrassModifier::Swamp,
                foliage: Some([0x6A, 0x70, 0x39]),
                ..BiomeVisual::plains()
            },
        );
        biomes.insert(
            "dark_forest".to_string(),
            BiomeVisual {
                modifier: GrassModifier::DarkForest,
                temperature: 0.7,
                downfall: 0.8,
                ..BiomeVisual::plains()
            },
        );
        BiomeTints::from_parts([gradient_map(), gradient_map(), gradient_map()], biomes)
    }

    #[test]
    fn the_map_is_read_at_temperature_and_downfall_times_temperature() {
        let t = tints();
        let plains = t.visual("minecraft:plains");
        // x = (1 - 0.8) * 255 = 50.99999 (the f32 0.8 is a hair above 0.8), y = (1 - 0.4 * 0.8) * 255 = 173.
        assert_eq!(t.colour(plains, Source::Grass, 0, 0), [50, 173, 7]);
        assert_eq!(t.colour(plains, Source::Foliage, 0, 0), [50, 173, 7]);
    }

    #[test]
    fn unknown_names_get_plains() {
        let t = tints();
        assert_eq!(t.visual("some_mod:odd"), &BiomeVisual::plains());
    }

    /// `lobby:winter`, `lobby:cold` and the forest of `1.21.11-shots-canopy` (oracle run 52821173911):
    /// the server's own word counts, also for a name the game has.
    #[test]
    fn a_biome_looks_as_the_server_describes_it() {
        let entry = |id: &str, data: Option<Value>| RegistryEntry {
            id: id.into(),
            data: data.and_then(|json| Nbt::from_json(&json)),
        };
        let biomes = Registry {
            id: BIOME_REGISTRY_NAME.into(),
            entries: vec![
                entry(
                    "lobby:winter",
                    Some(serde_json::json!({
                        "temperature": 0.0, "downfall": 0.5,
                        "effects": {"water_color": "#90c0ff", "foliage_color": "#a8aca8"},
                        "attributes": {"minecraft:visual/sky_color": "#d0d8e0"}
                    })),
                ),
                entry(
                    "lobby:cold",
                    Some(serde_json::json!({
                        "temperature": -0.5, "downfall": 0.9, "effects": {"water_color": "#3f76e4"}
                    })),
                ),
                entry(
                    "minecraft:swamp",
                    Some(serde_json::json!({
                        "temperature": 0.7, "downfall": 0.8,
                        "effects": {"water_color": "#c02060", "foliage_color": "#ff3030"}
                    })),
                ),
                entry("minecraft:swamp", None),
                entry("lobby:unknown", None),
            ],
        };
        let mut world = World::new(Dimension::OVERWORLD);
        world.registries = RegistryLookups::from_registries(&[biomes], &[]).unwrap();
        let t = tints();
        let foliage = |id| t.colour(&t.biome(&world, id), Source::Foliage, 0, 0);
        assert_eq!(foliage(0), [0xA8, 0xAC, 0xA8]);
        assert_eq!(t.biome(&world, 0).sky, Some([0xD0, 0xD8, 0xE0]));
        // Below zero counts as zero: the corner of the map.
        assert_eq!(foliage(1), [255, 255, 7]);
        assert_eq!(foliage(2), [0xFF, 0x30, 0x30]);
        assert_eq!(t.biome(&world, 2).modifier, GrassModifier::None);
        assert_eq!(t.biome(&world, 3), *t.visual("minecraft:swamp"));
        for nowhere in [4, 5, BiomeId::MAX] {
            assert_eq!(t.biome(&world, nowhere), BiomeVisual::plains());
        }
    }

    #[test]
    fn hostile_numbers_stay_inside_the_maps_and_leave_the_fog_finite() {
        let t = tints();
        for temperature in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, f32::MAX, 0.5] {
            for downfall in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, f32::MIN, 0.5] {
                let visual = BiomeVisual {
                    temperature,
                    downfall,
                    ..BiomeVisual::plains()
                };
                for source in [Source::Grass, Source::Foliage, Source::DryFoliage] {
                    t.colour(&visual, source, 0, 0);
                }
            }
        }
        let fog = |value: Value| {
            serde_json::json!({
                "temperature": 0.5, "downfall": 0.5,
                "attributes": {"minecraft:visual/water_fog_end_distance": value}
            })
        };
        for value in [
            serde_json::json!(1e300),
            serde_json::json!(3e38),
            serde_json::json!({"modifier": "multiply", "argument": 3e38}),
        ] {
            let biomes = Registry {
                id: BIOME_REGISTRY_NAME.into(),
                entries: vec![RegistryEntry {
                    id: "lobby:odd".into(),
                    data: Nbt::from_json(&fog(value.clone())),
                }],
            };
            let mut world = World::new(Dimension::OVERWORLD);
            world.registries = RegistryLookups::from_registries(&[biomes], &[]).unwrap();
            let visual = t.biome(&world, 0);
            assert!(visual.water_fog_end.is_finite(), "{value}");
            // Between two cells, where some weights are 0.
            for at in [2.0, 3.0] {
                let end = blend_around(&world, &t, [at; 3], |_| [visual.water_fog_end; 3])[0];
                assert!(end.is_finite(), "{value} at {at}");
            }
        }
    }

    #[test]
    fn overrides_win_over_the_map() {
        let t = tints();
        let swamp = t.visual("minecraft:swamp");
        assert_eq!(t.colour(swamp, Source::Foliage, 0, 0), [0x6A, 0x70, 0x39]);
        assert_eq!(t.colour(swamp, Source::Water, 0, 0), [0x3F, 0x76, 0xE4]);
    }

    #[test]
    fn swamp_grass_is_one_of_two_fixed_colours() {
        let t = tints();
        let swamp = t.visual("minecraft:swamp");
        let mut seen = std::collections::HashSet::new();
        for x in (-400..400).step_by(7) {
            seen.insert(t.colour(swamp, Source::Grass, x, 13));
        }
        assert_eq!(seen, [SWAMP_LIGHT, SWAMP_DARK].into_iter().collect());
    }

    #[test]
    fn dark_forest_halves_the_map_colour_plus_the_add() {
        let t = tints();
        let forest = t.visual("minecraft:dark_forest");
        // map colour at t 0.7, d 0.8: x = 76, y = (1 - 0.56) * 255 = 112.
        let base = [76u32, 112, 7];
        let expect = [
            ((base[0] & 0xFE) + 0x28) >> 1,
            ((base[1] & 0xFE) + 0x34) >> 1,
            ((base[2] & 0xFE) + 0x0A) >> 1,
        ];
        let got = t.colour(forest, Source::Grass, 0, 0);
        assert_eq!(got.map(u32::from), expect);
    }

    #[test]
    fn biome_json_is_parsed() {
        let info = biome_file(
            br##"{"temperature":0.8,"downfall":0.9,"effects":{"water_color":"#617b64","grass_color_modifier":"swamp","foliage_color":"#6a7039"},"attributes":{"minecraft:visual/sky_color":"#78a7ff","minecraft:visual/water_fog_color":"#232317","minecraft:visual/water_fog_end_distance":{"argument":0.85,"modifier":"multiply"}}}"##,
        )
        .unwrap();
        let v = BiomeVisual::of(&info);
        assert_eq!(v.water, [0x61, 0x7B, 0x64]);
        assert_eq!(v.foliage, Some([0x6A, 0x70, 0x39]));
        assert_eq!(v.sky, Some([0x78, 0xA7, 0xFF]));
        assert_eq!(v.water_fog, Some([0x23, 0x23, 0x17]));
        assert!((v.water_fog_end - 81.6).abs() < 1e-4);
        assert_eq!(v.modifier, GrassModifier::Swamp);
        assert_eq!(v.fog, None);
    }
}
