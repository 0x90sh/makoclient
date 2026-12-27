//! What the server's biome and dimension type registries say about a place:
//! its climate and the environment attributes the client acts on.

use mako_protocol::v774::nbt::Nbt;

const BACKGROUND_MUSIC: &str = "minecraft:audio/background_music";
const MUSIC_VOLUME: &str = "minecraft:audio/music_volume";
const MAX_SOUND_NAME: usize = 256;

/// One music entry: the sound event and the delays in ticks around it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MusicEntry {
    /// Without the `minecraft:` namespace.
    pub sound: Box<str>,
    pub min_delay: i32,
    pub max_delay: i32,
    pub replace_current: bool,
}

/// The `audio/background_music` attribute: an empty value means silence.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PlaceMusic {
    pub default: Option<MusicEntry>,
    pub creative: Option<MusicEntry>,
    pub underwater: Option<MusicEntry>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum VolumeChange {
    Set(f32),
    Add(f32),
    Multiply(f32),
    Minimum(f32),
    Maximum(f32),
}

impl VolumeChange {
    pub fn apply(self, below: f32) -> f32 {
        match self {
            Self::Set(v) => v,
            Self::Add(v) => below + v,
            Self::Multiply(v) => below * v,
            Self::Minimum(v) => below.min(v),
            Self::Maximum(v) => below.max(v),
        }
        .clamp(0.0, 1.0)
    }
}

/// The environment attributes of a biome or a dimension type. `None` leaves
/// the value of the layer below.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Attributes {
    pub music: Option<PlaceMusic>,
    pub music_volume: Option<VolumeChange>,
}

/// What a biome does to the colours in it. `None` leaves the colour to the layer below: the maps of
/// the game for plants, the dimension type for the sky and the fog.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct BiomeLook {
    pub downfall: f32,
    pub grass: Option<[u8; 3]>,
    pub foliage: Option<[u8; 3]>,
    pub dry_foliage: Option<[u8; 3]>,
    pub water: Option<[u8; 3]>,
    pub water_fog: Option<[u8; 3]>,
    pub water_fog_end: Option<FogEnd>,
    pub sky: Option<[u8; 3]>,
    pub fog: Option<[u8; 3]>,
    pub grass_modifier: GrassModifier,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum GrassModifier {
    #[default]
    None,
    DarkForest,
    Swamp,
}

/// Where the water fog of a biome is thickest.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum FogEnd {
    Blocks(f32),
    /// A part of the usual distance.
    Times(f32),
}

/// A colour of the registries: a number or `#rrggbb`.
pub fn colour(value: &Nbt) -> Option<[u8; 3]> {
    let rgb = match value.as_str() {
        Some(text) => {
            let digits = text.strip_prefix('#').filter(|digits| digits.len() == 6)?;
            u32::from_str_radix(digits, 16).ok()?
        }
        None => number(value)? as i64 as u32,
    };
    let [_, r, g, b] = rgb.to_be_bytes();
    Some([r, g, b])
}

fn biome_look(data: &Nbt) -> BiomeLook {
    let effect = |key: &str| data.get("effects")?.get(key);
    let attribute = |key: &str| data.get("attributes")?.get(key);
    // A colour that only changes the one below it is left alone.
    let plain = |key: &str| match modified(attribute(key)?) {
        ("override", value) => colour(value),
        _ => None,
    };
    let water_fog_end = attribute("minecraft:visual/water_fog_end_distance").and_then(|value| {
        let (modifier, argument) = modified(value);
        let distance = (number(argument)? as f32).max(0.0);
        match modifier {
            "override" => Some(FogEnd::Blocks(distance)),
            "multiply" => Some(FogEnd::Times(distance)),
            _ => None,
        }
    });
    BiomeLook {
        downfall: data.get("downfall").and_then(number).unwrap_or(0.0) as f32,
        grass: effect("grass_color").and_then(colour),
        foliage: effect("foliage_color").and_then(colour),
        dry_foliage: effect("dry_foliage_color").and_then(colour),
        water: effect("water_color").and_then(colour),
        water_fog: plain("minecraft:visual/water_fog_color"),
        water_fog_end,
        sky: plain("minecraft:visual/sky_color"),
        fog: plain("minecraft:visual/fog_color"),
        grass_modifier: match effect("grass_color_modifier").and_then(Nbt::as_str) {
            Some("dark_forest") => GrassModifier::DarkForest,
            Some("swamp") => GrassModifier::Swamp,
            _ => GrassModifier::None,
        },
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct BiomeInfo {
    pub temperature: f32,
    /// The `frozen` temperature modifier of the frozen oceans.
    pub frozen: bool,
    pub precipitation: bool,
    pub attributes: Attributes,
    pub look: BiomeLook,
}

fn number(value: &Nbt) -> Option<f64> {
    Some(match value {
        Nbt::Byte(v) => f64::from(*v),
        Nbt::Short(v) => f64::from(*v),
        Nbt::Int(v) => f64::from(*v),
        Nbt::Long(v) => *v as f64,
        Nbt::Float(v) => f64::from(*v),
        Nbt::Double(v) => *v,
        _ => return None,
    })
}

fn music_entry(value: &Nbt) -> Option<MusicEntry> {
    let sound = value.get("sound")?;
    let sound = match sound {
        Nbt::String(name) => name.as_str(),
        other => other.get("sound_id")?.as_str()?,
    };
    let sound = sound.strip_prefix("minecraft:").unwrap_or(sound);
    if sound.len() > MAX_SOUND_NAME {
        return None;
    }
    let delay = |key| {
        value
            .get(key)
            .and_then(number)
            .map_or(0, |v| v as i32)
            .max(0)
    };
    let min_delay = delay("min_delay");
    Some(MusicEntry {
        sound: sound.into(),
        min_delay,
        max_delay: delay("max_delay").max(min_delay),
        replace_current: value
            .get("replace_current_music")
            .and_then(number)
            .is_some_and(|v| v != 0.0),
    })
}

/// The value of an attribute given either plainly or as a modifier and its argument.
fn modified(value: &Nbt) -> (&str, &Nbt) {
    match (
        value.get("modifier").and_then(Nbt::as_str),
        value.get("argument"),
    ) {
        (Some(modifier), Some(argument)) => (modifier, argument),
        _ => ("override", value),
    }
}

pub fn attributes(data: &Nbt) -> Attributes {
    let Some(map) = data.get("attributes") else {
        return Attributes::default();
    };
    let music = map.get(BACKGROUND_MUSIC).map(|value| {
        let (_, value) = modified(value);
        PlaceMusic {
            default: value.get("default").and_then(music_entry),
            creative: value.get("creative").and_then(music_entry),
            underwater: value.get("underwater").and_then(music_entry),
        }
    });
    let music_volume = map.get(MUSIC_VOLUME).and_then(|value| {
        let (modifier, argument) = modified(value);
        let v = number(argument)? as f32;
        Some(match modifier {
            "override" => VolumeChange::Set(v),
            "add" => VolumeChange::Add(v),
            "subtract" => VolumeChange::Add(-v),
            "multiply" => VolumeChange::Multiply(v),
            "minimum" => VolumeChange::Minimum(v),
            "maximum" => VolumeChange::Maximum(v),
            _ => return None,
        })
    });
    Attributes {
        music,
        music_volume,
    }
}

pub fn biome_info(data: &Nbt) -> Option<BiomeInfo> {
    Some(BiomeInfo {
        temperature: number(data.get("temperature")?)? as f32,
        frozen: data.get("temperature_modifier").and_then(Nbt::as_str) == Some("frozen"),
        precipitation: data
            .get("has_precipitation")
            .and_then(number)
            .is_none_or(|v| v != 0.0),
        attributes: attributes(data),
        look: biome_look(data),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn compound(entries: Vec<(&str, Nbt)>) -> Nbt {
        Nbt::Compound(
            entries
                .into_iter()
                .map(|(k, v)| (k.to_string(), v))
                .collect(),
        )
    }

    #[test]
    fn reads_climate_music_and_volume() {
        let entry = compound(vec![
            ("sound", Nbt::String("minecraft:music.x".into())),
            ("min_delay", Nbt::Int(10)),
            ("max_delay", Nbt::Int(20)),
        ]);
        let data = compound(vec![
            ("temperature", Nbt::Float(0.25)),
            ("has_precipitation", Nbt::Byte(1)),
            ("temperature_modifier", Nbt::String("frozen".into())),
            (
                "attributes",
                compound(vec![
                    (BACKGROUND_MUSIC, compound(vec![("default", entry)])),
                    (MUSIC_VOLUME, Nbt::Float(0.0)),
                ]),
            ),
        ]);
        let info = biome_info(&data).unwrap();
        assert!(info.frozen && info.precipitation);
        let music = info.attributes.music.unwrap();
        assert_eq!(&*music.default.unwrap().sound, "music.x");
        assert!(music.creative.is_none());
        assert_eq!(info.attributes.music_volume, Some(VolumeChange::Set(0.0)));
    }

    #[test]
    fn a_biomes_colours_are_read_as_numbers_and_as_text() {
        let text = |text: &str| Nbt::String(text.into());
        let half = compound(vec![
            ("modifier", text("multiply")),
            ("argument", Nbt::Float(0.5)),
        ]);
        let dimmed = compound(vec![
            ("modifier", text("multiply")),
            ("argument", text("#808080")),
        ]);
        let data = compound(vec![
            ("temperature", Nbt::Double(0.5)),
            ("downfall", Nbt::Double(0.25)),
            (
                "effects",
                compound(vec![
                    ("water_color", Nbt::Int(0xE0_A010)),
                    ("grass_color", text("#4060ff")),
                    ("foliage_color", text("#\u{e9}\u{e9}\u{e9}")),
                    ("grass_color_modifier", text("swamp")),
                ]),
            ),
            (
                "attributes",
                compound(vec![
                    ("minecraft:visual/sky_color", text("#30c060")),
                    ("minecraft:visual/fog_color", dimmed),
                    ("minecraft:visual/water_fog_end_distance", half),
                ]),
            ),
        ]);
        let look = biome_info(&data).unwrap().look;
        assert_eq!(look.water, Some([0xE0, 0xA0, 0x10]));
        assert_eq!(look.grass, Some([0x40, 0x60, 0xFF]));
        assert_eq!((look.foliage, look.dry_foliage), (None, None));
        assert_eq!(look.sky, Some([0x30, 0xC0, 0x60]));
        assert_eq!(look.fog, None);
        assert_eq!(look.water_fog_end, Some(FogEnd::Times(0.5)));
        assert_eq!(look.grass_modifier, GrassModifier::Swamp);
    }

    #[test]
    fn hostile_values_do_not_panic() {
        assert!(biome_info(&Nbt::Int(1)).is_none());
        let data = compound(vec![("attributes", Nbt::List(Vec::new()))]);
        assert_eq!(attributes(&data), Attributes::default());
    }
}
