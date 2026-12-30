//! What the server's biome and dimension type registries say about a place:
//! its climate and the environment attributes the client acts on.

use mako_protocol::v774::nbt::Nbt;

const BACKGROUND_MUSIC: &str = "minecraft:audio/background_music";
const MUSIC_VOLUME: &str = "minecraft:audio/music_volume";
const AMBIENT_SOUNDS: &str = "minecraft:audio/ambient_sounds";
const MAX_SOUND_NAME: usize = 256;
const MAX_ADDITIONS: usize = 8;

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

/// A sound that now and then plays in dark places.
#[derive(Debug, Clone, PartialEq)]
pub struct Mood {
    pub sound: Box<str>,
    /// Ticks in the dark until it plays.
    pub tick_delay: i32,
    /// How many blocks away the dark is looked for, along each axis.
    pub extent: i32,
    /// How much farther away than the dark block it sounds.
    pub offset: f64,
}

/// A sound that plays by chance.
#[derive(Debug, Clone, PartialEq)]
pub struct Addition {
    pub sound: Box<str>,
    pub tick_chance: f64,
}

/// The `audio/ambient_sounds` attribute.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PlaceAmbience {
    pub looped: Option<Box<str>>,
    pub mood: Option<Mood>,
    pub additions: Vec<Addition>,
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
    pub ambience: Option<PlaceAmbience>,
}

/// What a biome does to the colours in it. `None` leaves the colour to the game's maps, or for the
/// sky and the fog to the dimension.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct BiomeLook {
    pub downfall: f32,
    pub grass: Option<[u8; 3]>,
    pub grass_modifier: GrassModifier,
    pub foliage: Option<[u8; 3]>,
    pub dry_foliage: Option<[u8; 3]>,
    pub water: Option<[u8; 3]>,
    pub water_fog: Option<[u8; 3]>,
    pub water_fog_end: Option<FogEnd>,
    pub sky: Option<[u8; 3]>,
    pub fog: Option<[u8; 3]>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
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

/// A number that an `f32` can hold: neither NaN nor infinite.
fn finite(value: &Nbt) -> Option<f32> {
    number(value)
        .map(|number| number as f32)
        .filter(|number| number.is_finite())
}

/// A colour: `#rrggbb`, a number, or its three parts from 0 to 1, which the real client cuts off to
/// whole bytes (`lobby:parts` of `1.21.11-shots-canopy`, oracle run 52821173911).
fn colour(value: &Nbt) -> Option<[u8; 3]> {
    let rgb = match value {
        Nbt::String(text) => {
            let digits = text.strip_prefix('#').filter(|digits| digits.len() == 6)?;
            u32::from_str_radix(digits, 16).ok()?
        }
        Nbt::List(parts) => {
            let [r, g, b] = parts.as_slice() else {
                return None;
            };
            let byte = |part| Some((number(part)?.clamp(0.0, 1.0) * 255.0) as u8);
            return Some([byte(r)?, byte(g)?, byte(b)?]);
        }
        _ => number(value)? as i64 as u32,
    };
    let [_, r, g, b] = rgb.to_be_bytes();
    Some([r, g, b])
}

/// A sound event by its name or written out, without the `minecraft:` namespace.
fn sound_name(value: &Nbt) -> Option<&str> {
    let sound = match value {
        Nbt::String(name) => name.as_str(),
        other => other.get("sound_id")?.as_str()?,
    };
    let sound = sound.strip_prefix("minecraft:").unwrap_or(sound);
    (sound.len() <= MAX_SOUND_NAME).then_some(sound)
}

fn ambience(value: &Nbt) -> PlaceAmbience {
    let addition = |value: &Nbt| {
        Some(Addition {
            sound: sound_name(value.get("sound")?)?.into(),
            tick_chance: number(value.get("tick_chance")?)?,
        })
    };
    let additions = match value.get("additions") {
        Some(Nbt::List(list)) => list
            .iter()
            .take(MAX_ADDITIONS)
            .filter_map(addition)
            .collect(),
        Some(one) => addition(one).into_iter().collect(),
        None => Vec::new(),
    };
    let mood = value.get("mood").and_then(|mood| {
        let whole = |key| mood.get(key).and_then(number).map(|v| v as i32);
        Some(Mood {
            sound: sound_name(mood.get("sound")?)?.into(),
            tick_delay: whole("tick_delay")?.max(1),
            extent: whole("block_search_extent")?.clamp(0, 64),
            offset: number(mood.get("offset")?)?,
        })
    });
    PlaceAmbience {
        looped: value.get("loop").and_then(sound_name).map(Into::into),
        mood,
        additions,
    }
}

fn music_entry(value: &Nbt) -> Option<MusicEntry> {
    let sound = sound_name(value.get("sound")?)?;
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
    let ambience = map.get(AMBIENT_SOUNDS).map(|value| {
        let (_, value) = modified(value);
        ambience(value)
    });
    Attributes {
        music,
        music_volume,
        ambience,
    }
}

fn biome_look(data: &Nbt) -> BiomeLook {
    let effect = |key: &str| data.get("effects")?.get(key);
    let attribute = |key: &str| data.get("attributes")?.get(key).map(modified);
    // A colour that only changes the one below it is left out.
    let own = |key: &str| match attribute(key)? {
        ("override", value) => colour(value),
        _ => None,
    };
    let water_fog_end =
        attribute("minecraft:visual/water_fog_end_distance").and_then(|(modifier, value)| {
            let distance = finite(value)?.max(0.0);
            match modifier {
                "override" => Some(FogEnd::Blocks(distance)),
                "multiply" => Some(FogEnd::Times(distance)),
                _ => None,
            }
        });
    BiomeLook {
        downfall: data.get("downfall").and_then(finite).unwrap_or(0.0),
        grass: effect("grass_color").and_then(colour),
        grass_modifier: match effect("grass_color_modifier").and_then(Nbt::as_str) {
            Some("dark_forest") => GrassModifier::DarkForest,
            Some("swamp") => GrassModifier::Swamp,
            _ => GrassModifier::None,
        },
        foliage: effect("foliage_color").and_then(colour),
        dry_foliage: effect("dry_foliage_color").and_then(colour),
        water: effect("water_color").and_then(colour),
        water_fog: own("minecraft:visual/water_fog_color"),
        water_fog_end,
        sky: own("minecraft:visual/sky_color"),
        fog: own("minecraft:visual/fog_color"),
    }
}

/// A biome from a data pack's file.
pub fn biome_file(json: &[u8]) -> Option<BiomeInfo> {
    biome_info(&Nbt::from_json(&serde_json::from_slice(json).ok()?)?)
}

pub fn biome_info(data: &Nbt) -> Option<BiomeInfo> {
    Some(BiomeInfo {
        temperature: finite(data.get("temperature")?)?,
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

    /// The biomes of `1.21.11-shots-canopy` as its pack writes them, in the three forms of a colour.
    #[test]
    fn a_biomes_colours_are_read_in_every_form() {
        let read = |json| biome_info(&Nbt::from_json(&json).unwrap()).unwrap();
        let numbers = read(serde_json::json!({
            "temperature": 0.5, "downfall": 0.25,
            "effects": {"water_color": 0x20_C0A0, "foliage_color": 0xC0_4020},
            "attributes": {"minecraft:visual/sky_color": 0x30_C060}
        }));
        let look = numbers.look;
        assert_eq!((numbers.temperature, look.downfall), (0.5, 0.25));
        assert_eq!(look.water, Some([0x20, 0xC0, 0xA0]));
        assert_eq!(look.foliage, Some([0xC0, 0x40, 0x20]));
        assert_eq!(look.sky, Some([0x30, 0xC0, 0x60]));
        assert_eq!((look.grass, look.dry_foliage, look.fog), (None, None, None));
        // What the real client made of them.
        let parts = read(serde_json::json!({
            "temperature": 0.5, "downfall": 0.5,
            "effects": {
                "water_color": [0.9, 0.5, 0.1], "foliage_color": [0.2, 0.4, 0.9],
                "grass_color": [0.9, 0.2, 0.6], "dry_foliage_color": [0.1, 0.9, 0.3]
            },
            "attributes": {
                "minecraft:visual/sky_color": [0.8, 0.7, 0.2],
                "minecraft:visual/fog_color": [0.5, 0.2, 0.7]
            }
        }));
        let look = parts.look;
        assert_eq!(look.water, Some([0xE5, 0x7F, 0x19]));
        assert_eq!(look.foliage, Some([0x33, 0x66, 0xE5]));
        assert_eq!(look.grass, Some([0xE5, 0x33, 0x99]));
        assert_eq!(look.dry_foliage, Some([0x19, 0xE5, 0x4C]));
        assert_eq!(look.sky, Some([0xCC, 0xB2, 0x33]));
        assert_eq!(look.fog, Some([0x7F, 0x33, 0xB2]));
        let text = read(serde_json::json!({
            "temperature": 0.8,
            "effects": {"grass_color": "#ff8040", "grass_color_modifier": "swamp"},
            "attributes": {
                "minecraft:visual/water_fog_end_distance": {"modifier": "multiply", "argument": 0.85},
                "minecraft:visual/fog_color": {"modifier": "multiply", "argument": "#808080"}
            }
        }));
        let look = text.look;
        assert_eq!(look.grass, Some([0xFF, 0x80, 0x40]));
        assert_eq!(look.grass_modifier, GrassModifier::Swamp);
        assert_eq!(look.water_fog_end, Some(FogEnd::Times(0.85)));
        assert_eq!(look.fog, None);
        for odd in [
            serde_json::json!("#\u{e9}\u{e9}\u{e9}"),
            serde_json::json!("red"),
            serde_json::json!([0.5, 0.5]),
            serde_json::json!(["a", 1, 2]),
            serde_json::json!({}),
        ] {
            let info = read(serde_json::json!({
                "temperature": 0.8, "effects": {"foliage_color": odd, "water_color": odd}
            }));
            assert_eq!((info.look.foliage, info.look.water), (None, None));
        }
    }

    #[test]
    fn hostile_values_do_not_panic() {
        assert!(biome_info(&Nbt::Int(1)).is_none());
        let data = compound(vec![("attributes", Nbt::List(Vec::new()))]);
        assert_eq!(attributes(&data), Attributes::default());
        // A number no `f32` can hold counts as missing.
        for odd in [
            Nbt::Float(f32::NAN),
            Nbt::Float(f32::INFINITY),
            Nbt::Double(f64::NEG_INFINITY),
            Nbt::Double(1e300),
        ] {
            let fog_end = compound(vec![(
                "minecraft:visual/water_fog_end_distance",
                odd.clone(),
            )]);
            let data = compound(vec![
                ("temperature", Nbt::Float(0.5)),
                ("downfall", odd.clone()),
                ("attributes", fog_end),
            ]);
            let look = biome_info(&data).unwrap().look;
            assert_eq!((look.downfall, look.water_fog_end), (0.0, None), "{odd:?}");
            assert!(biome_info(&compound(vec![("temperature", odd)])).is_none());
        }
    }
}
