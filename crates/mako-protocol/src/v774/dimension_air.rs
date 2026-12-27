//! The sky and the fog of a dimension type (the Minecraft Wiki's "Dimension type", the game's
//! `dimension_type` data files). They belong to the type: a server may call its worlds anything.

use super::configuration::{Registry, RegistryEntry};
use super::nbt::Nbt;
use super::play::SpawnInfo;

const OVERWORLD_FOG: [f32; 2] = [0.0, 1024.0];
const NETHER_FOG: [f32; 2] = [10.0, 96.0];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Skybox {
    #[default]
    Overworld,
    None,
    End,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DimensionAir {
    pub skybox: Skybox,
    /// Where the fog starts and where it is full, in blocks.
    pub fog_range: [f32; 2],
    /// The colours of the sky and the fog where the biome has none of its own.
    pub sky: Option<[u8; 3]>,
    pub fog: Option<[u8; 3]>,
    /// The colour of the clouds by day and the height of their underside.
    pub cloud_color: Option<[u8; 3]>,
    pub cloud_height: Option<f32>,
}

impl Default for DimensionAir {
    fn default() -> Self {
        Self {
            skybox: Skybox::Overworld,
            fog_range: OVERWORLD_FOG,
            sky: None,
            fog: None,
            cloud_color: None,
            cloud_height: None,
        }
    }
}

impl DimensionAir {
    /// The air of the vanilla dimension type `id`; the overworld's for any other.
    pub fn vanilla(id: &str) -> Self {
        match id {
            "minecraft:the_nether" => Self {
                skybox: Skybox::None,
                fog_range: NETHER_FOG,
                ..Self::default()
            },
            "minecraft:the_end" => Self {
                skybox: Skybox::End,
                ..Self::default()
            },
            _ => Self::default(),
        }
    }

    /// Whether the air is as thin as that of the overworld, so that rain is what thickens it.
    pub fn is_clear(&self) -> bool {
        self.skybox == Skybox::Overworld && self.fog_range == OVERWORLD_FOG
    }

    /// Whether the End's textured sky is drawn, on which its flashes glow. A player with Blindness or
    /// Darkness sees the flat fog instead.
    pub fn has_end_sky(&self, blind: bool) -> bool {
        self.skybox == Skybox::End && !blind
    }

    /// The air of the dimension type a player is sent to; `types` are the ones of the server.
    pub fn of(types: Option<&Registry>, spawn: &SpawnInfo) -> Self {
        types
            .zip(usize::try_from(spawn.dimension_type).ok())
            .and_then(|(types, index)| types.entries.get(index))
            .map_or_else(Self::default, Self::of_type)
    }

    /// A server leaves the data out for the types of the vanilla pack, which both sides know.
    fn of_type(entry: &RegistryEntry) -> Self {
        let Some(data) = &entry.data else {
            return Self::vanilla(&entry.id);
        };
        let attribute = |key: &str| data.get("attributes")?.get(key);
        let distance = |key: &str, default: f32| attribute(key).and_then(number).unwrap_or(default);
        let colour = |key: &str| attribute(key).and_then(rgb);
        let [start, end] = OVERWORLD_FOG;
        let start = distance("minecraft:visual/fog_start_distance", start);
        let end = distance("minecraft:visual/fog_end_distance", end);
        Self {
            skybox: match data.get("skybox").and_then(Nbt::as_str) {
                Some("none") => Skybox::None,
                Some("end") => Skybox::End,
                _ => Skybox::Overworld,
            },
            fog_range: [start, end.max(start + 0.001)],
            sky: colour("minecraft:visual/sky_color"),
            fog: colour("minecraft:visual/fog_color"),
            cloud_color: colour("minecraft:visual/cloud_color"),
            cloud_height: attribute("minecraft:visual/cloud_height").and_then(number),
        }
    }
}

/// A colour as a number or as `#rrggbb` or `#aarrggbb`, without its alpha.
fn rgb(tag: &Nbt) -> Option<[u8; 3]> {
    let value = match tag.as_str() {
        Some(text) => {
            let digits = text
                .strip_prefix('#')
                .filter(|d| matches!(d.len(), 6 | 8))?;
            u32::from_str_radix(digits, 16).ok()?
        }
        None => tag.as_f64()? as i64 as u32,
    };
    let [_, r, g, b] = value.to_be_bytes();
    Some([r, g, b])
}

fn number(tag: &Nbt) -> Option<f32> {
    let value = match tag {
        Nbt::Float(value) => *value,
        Nbt::Double(value) => *value as f32,
        Nbt::Int(value) => *value as f32,
        _ => return None,
    };
    // Beyond this a block more or less no longer counts in an f32.
    (value.abs() <= 1.0e6).then_some(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn types() -> Registry {
        let attributes = Nbt::Compound(vec![
            (
                "minecraft:visual/fog_start_distance".into(),
                Nbt::Float(3.0),
            ),
            (
                "minecraft:visual/fog_end_distance".into(),
                Nbt::Double(24.0),
            ),
        ]);
        let entry = |id: &str, data: Option<Vec<(String, Nbt)>>| RegistryEntry {
            id: id.into(),
            data: data.map(Nbt::Compound),
        };
        Registry {
            id: "minecraft:dimension_type".into(),
            entries: vec![
                entry("minecraft:overworld", None),
                entry("minecraft:the_nether", None),
                entry("minecraft:the_end", None),
                entry(
                    "server:caves",
                    Some(vec![
                        ("skybox".into(), Nbt::String("none".into())),
                        ("attributes".into(), attributes),
                    ]),
                ),
                entry(
                    "server:void",
                    Some(vec![("skybox".into(), Nbt::String("end".into()))]),
                ),
            ],
        }
    }

    fn air_of(dimension: &str, dimension_type: i32) -> DimensionAir {
        let spawn = SpawnInfo {
            dimension_type,
            dimension: dimension.into(),
            hashed_seed: 0,
            game_mode: 0,
            previous_game_mode: 0xff,
            debug: false,
            flat: false,
            death: None,
            portal_cooldown: 0,
            sea_level: 63,
        };
        DimensionAir::of(Some(&types()), &spawn)
    }

    #[test]
    fn a_renamed_world_has_the_air_of_its_type() {
        assert_eq!(air_of("minecraft:lobby", 0), DimensionAir::default());
        assert_eq!(
            air_of("minecraft:nether_resource", 1),
            DimensionAir::vanilla("minecraft:the_nether")
        );
        assert_eq!(
            air_of("minecraft:nether_resource", 1).fog_range,
            [10.0, 96.0]
        );
        assert_eq!(
            air_of("minecraft:end_resource", 2),
            DimensionAir::vanilla("minecraft:the_end")
        );
        assert_eq!(
            air_of("minecraft:the_nether", 0),
            DimensionAir::default(),
            "an overworld that is called the Nether"
        );
        assert!(air_of("minecraft:end_resource", 2).has_end_sky(false));
        assert!(!air_of("minecraft:end_resource", 2).has_end_sky(true));
        assert!(!air_of("minecraft:the_end", 0).has_end_sky(false));
    }

    #[test]
    fn a_type_of_the_servers_own_brings_its_sky_and_fog() {
        let caves = air_of("server:deep", 3);
        assert_eq!((caves.skybox, caves.fog_range), (Skybox::None, [3.0, 24.0]));
        let void = air_of("server:deep", 4);
        assert_eq!((void.skybox, void.fog_range), (Skybox::End, [0.0, 1024.0]));
        assert_eq!(air_of("server:deep", 99), DimensionAir::default());
        assert_eq!(air_of("server:deep", -1), DimensionAir::default());
    }

    /// `mako:strange` of `tools/server-stream`.
    #[test]
    fn a_type_of_the_servers_own_brings_its_colours() {
        let text = |text: &str| Nbt::String(text.into());
        let attributes = Nbt::Compound(vec![
            ("minecraft:visual/sky_color".into(), text("#30c060")),
            ("minecraft:visual/fog_color".into(), Nbt::Int(0xE0_7820)),
            ("minecraft:visual/cloud_color".into(), text("#ccff80ff")),
            ("minecraft:visual/cloud_height".into(), Nbt::Float(40.0)),
        ]);
        let entry = |attributes: Nbt| RegistryEntry {
            id: "mako:strange".into(),
            data: Some(Nbt::Compound(vec![("attributes".into(), attributes)])),
        };
        let air = DimensionAir::of_type(&entry(attributes));
        assert_eq!(air.sky, Some([0x30, 0xC0, 0x60]));
        assert_eq!(air.fog, Some([0xE0, 0x78, 0x20]));
        assert_eq!(air.cloud_color, Some([0xFF, 0x80, 0xFF]));
        assert_eq!(air.cloud_height, Some(40.0));
        assert!(air.is_clear());
        let odd = Nbt::Compound(vec![
            (
                "minecraft:visual/sky_color".into(),
                text("#\u{e9}\u{e9}\u{e9}"),
            ),
            ("minecraft:visual/cloud_height".into(), Nbt::Float(f32::NAN)),
        ]);
        let air = DimensionAir::of_type(&entry(odd));
        assert_eq!((air.sky, air.cloud_height), (None, None));
    }

    #[test]
    fn a_fog_that_makes_no_sense_stays_finite() {
        for (start, end) in [(f32::NAN, 5.0), (f32::INFINITY, f32::MIN), (50.0, 2.0)] {
            let attributes = Nbt::Compound(vec![
                (
                    "minecraft:visual/fog_start_distance".into(),
                    Nbt::Float(start),
                ),
                ("minecraft:visual/fog_end_distance".into(), Nbt::Float(end)),
            ]);
            let [start, end] = DimensionAir::of_type(&RegistryEntry {
                id: "server:odd".into(),
                data: Some(Nbt::Compound(vec![("attributes".into(), attributes)])),
            })
            .fog_range;
            assert!(start.is_finite() && end.is_finite() && end > start);
        }
    }
}
