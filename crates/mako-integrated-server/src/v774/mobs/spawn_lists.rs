//! Which mobs appear in which biome, and how dark the sky is for monsters.

use serde_json::Value;

use super::MobKind;
use crate::v774::commands::Sky;
use crate::v774::registries::BIOME_NAMES;

/// How often a new chunk gets another herd where its biome says nothing else (Wiki: Mob spawning).
const HERD_CHANCE: f64 = 0.1;
/// The largest pack a file can ask for; the game's own largest is 8.
const MOST: u32 = 64;

/// A mob of a biome's list, with its weight and how many appear together.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Entry {
    /// `None` for a mob this world does not have: nothing appears when it is drawn.
    pub kind: Option<MobKind>,
    pub weight: u32,
    pub pack: (u32, u32),
}

#[derive(Debug, Clone, PartialEq)]
struct Biome {
    monsters: Vec<Entry>,
    animals: Vec<Entry>,
    herd_chance: f64,
}

/// The mobs of every biome, in the order of [`BIOME_NAMES`].
#[derive(Debug, Clone)]
pub struct SpawnLists(Vec<Biome>);

impl Default for SpawnLists {
    /// The mobs of the plains everywhere, for a world without the game's files.
    fn default() -> Self {
        let list = |mobs: &[(MobKind, u32)]| {
            let entry = |&(kind, weight): &(MobKind, u32)| Entry {
                kind: Some(kind),
                weight,
                pack: (4, 4),
            };
            mobs.iter().map(entry).collect()
        };
        let plains = Biome {
            monsters: list(&[
                (MobKind::Spider, 100),
                (MobKind::Zombie, 95),
                (MobKind::Skeleton, 100),
                (MobKind::Creeper, 100),
            ]),
            animals: list(&[
                (MobKind::Sheep, 12),
                (MobKind::Pig, 10),
                (MobKind::Chicken, 10),
                (MobKind::Cow, 8),
            ]),
            herd_chance: HERD_CHANCE,
        };
        Self(vec![plains; BIOME_NAMES.len()])
    }
}

impl SpawnLists {
    /// From the biome files of the player's own game, each with its name (`plains`). A biome
    /// without a readable file keeps the mobs of the plains.
    pub fn read<'a>(files: impl IntoIterator<Item = (&'a str, &'a [u8])>) -> Self {
        let mut lists = Self::default();
        for (name, file) in files {
            let Some(index) = BIOME_NAMES
                .iter()
                .position(|biome| biome.strip_prefix("minecraft:") == Some(name))
            else {
                continue;
            };
            match serde_json::from_slice(file) {
                Ok(json) => lists.0[index] = Biome::read(&json),
                Err(error) => log::warn!("the biome {name} cannot be read: {error}"),
            }
        }
        lists
    }

    pub(super) fn of(&self, biome: u8, monsters: bool) -> &[Entry] {
        self.0.get(usize::from(biome)).map_or(&[], |biome| {
            if monsters {
                &biome.monsters
            } else {
                &biome.animals
            }
        })
    }

    pub(super) fn herd_chance(&self, biome: u8) -> f64 {
        let biome = self.0.get(usize::from(biome));
        biome.map_or(0.0, |biome| biome.herd_chance)
    }
}

impl Biome {
    fn read(json: &Value) -> Self {
        let list = |key: &str| {
            let entries = json["spawners"][key].as_array();
            entries.into_iter().flatten().filter_map(entry).collect()
        };
        Self {
            monsters: list("monster"),
            animals: list("creature"),
            herd_chance: json["creature_spawn_probability"]
                .as_f64()
                .unwrap_or(HERD_CHANCE),
        }
    }
}

fn entry(json: &Value) -> Option<Entry> {
    let number = |key: &str| json[key].as_u64().and_then(|n| u32::try_from(n).ok());
    let least = number("minCount")?.clamp(1, MOST);
    Some(Entry {
        kind: MobKind::from_name(json["type"].as_str()?),
        weight: number("weight")?,
        pack: (least, number("maxCount")?.clamp(least, MOST)),
    })
}

/// Draws one of `list` by its weight; `roll` from 0 to 1.
pub(super) fn draw(list: &[Entry], roll: f64) -> Option<Entry> {
    let total: u64 = list.iter().map(|entry| u64::from(entry.weight)).sum();
    let mut left = (roll * total as f64) as u64;
    for entry in list {
        let weight = u64::from(entry.weight);
        if left < weight {
            return Some(*entry);
        }
        left -= weight;
    }
    None
}

/// The first ticks of the day at which the open sky is darker by one level, and lighter again:
/// from 15 down to 4 in clear weather, from 12 in rain (Wiki: Light, "Internal sky light").
const CLEAR_DUSK: [i64; 11] = [
    12_041, 12_210, 12_377, 12_542, 12_705, 12_867, 13_027, 13_188, 13_348, 13_509, 13_670,
];
const CLEAR_DAWN: [i64; 11] = [
    22_331, 22_492, 22_653, 22_813, 22_974, 23_135, 23_297, 23_460, 23_624, 23_791, 23_961,
];
const RAIN_DUSK: [i64; 8] = [
    12_010, 12_256, 12_497, 12_734, 12_969, 13_203, 13_436, 13_670,
];
const RAIN_DAWN: [i64; 8] = [
    22_331, 22_566, 22_799, 23_032, 23_267, 23_505, 23_746, 23_992,
];
/// In a thunderstorm monsters come as if the open sky had level 5, at any hour (Wiki: Light).
const STORM_DARKENING: i32 = 10;

/// By how many levels the hour and the weather darken the sky for monsters.
pub(in crate::v774) fn darkening(time_of_day: i64, sky: Sky) -> i32 {
    let (dusk, dawn, by_day) = match sky {
        Sky::Clear => (&CLEAR_DUSK[..], &CLEAR_DAWN[..], 0),
        Sky::Rain => (&RAIN_DUSK[..], &RAIN_DAWN[..], 3),
        Sky::Thunder => return STORM_DARKENING,
    };
    let time = time_of_day.rem_euclid(super::DAY_LENGTH);
    let past = |ticks: &[i64]| ticks.partition_point(|tick| *tick <= time) as i32;
    by_day + past(dusk) - past(dawn)
}

#[cfg(test)]
mod tests {
    use super::super::tests::{Fixture, quiet};
    use super::*;

    #[test]
    fn a_biome_file_gives_its_own_mobs() {
        let file = br#"{"creature_spawn_probability": 0.07, "spawners": {
            "monster": [
                {"type": "minecraft:zombie", "weight": 19, "minCount": 4, "maxCount": 4},
                {"type": "minecraft:husk", "weight": 80, "minCount": 4, "maxCount": 4}],
            "creature": [{"type": "minecraft:cow", "weight": 1, "minCount": 0, "maxCount": 4000000000},
                {"type": "minecraft:cow", "weight": -1, "minCount": 1, "maxCount": 1}]}}"#;
        let lists = SpawnLists::read([("desert", &file[..]), ("nowhere", b"{}"), ("river", b"?")]);
        let desert = BIOME_NAMES
            .iter()
            .position(|n| *n == "minecraft:desert")
            .unwrap() as u8;
        let monsters = lists.of(desert, true);
        assert_eq!(monsters[0].kind, Some(MobKind::Zombie));
        assert_eq!((monsters[1].kind, monsters[1].weight), (None, 80));
        assert_eq!(lists.of(desert, false)[0].pack, (1, MOST));
        assert_eq!(lists.of(desert, false).len(), 1);
        assert_eq!(lists.herd_chance(desert), 0.07);
        let plains = SpawnLists::default();
        let river = BIOME_NAMES
            .iter()
            .position(|n| *n == "minecraft:river")
            .unwrap() as u8;
        assert_eq!(lists.of(river, true), plains.of(river, true));
        assert_eq!(lists.of(u8::MAX, true), []);
    }

    #[test]
    fn a_draw_follows_the_weights() {
        let lists = SpawnLists::default();
        let animals = lists.of(0, false);
        let kinds = [0.0, 0.29, 0.3, 0.54, 0.56, 0.81, 0.99].map(|roll| draw(animals, roll));
        let kinds = kinds.map(|entry| entry.unwrap().kind.unwrap());
        use MobKind::{Chicken, Cow, Pig, Sheep};
        assert_eq!(kinds, [Sheep, Sheep, Pig, Pig, Chicken, Cow, Cow]);
        assert_eq!(draw(&[], 0.5), None);
    }

    /// Run 52342585443, monsters coming in 100 ticks: 81 at night, 62 in a thunderstorm at night and 60 at noon, 23 at 13250,
    /// none at 13100, at noon and in rain.
    #[test]
    fn monsters_come_as_often_as_recorded() {
        let mut fx = Fixture::new();
        let at = [8.5, fx.surface(), 8.5];
        let mut mobs = quiet();
        let mut share = |sky, time| {
            mobs.set_sky(sky);
            let mut ctx = fx.ctx();
            let tries = 0..8000;
            tries
                .filter(|_| mobs.can_spawn(&mut ctx, MobKind::Creeper, at, Some(time)))
                .count() as f64
        };
        let night = share(Sky::Clear, 18_000);
        for (sky, time, recorded) in [
            (Sky::Thunder, 6000, 60.0),
            (Sky::Thunder, 18_000, 62.0),
            (Sky::Clear, 13_250, 23.0),
            (Sky::Clear, 13_100, 0.0),
            (Sky::Clear, 6000, 0.0),
            (Sky::Rain, 6000, 0.0),
        ] {
            let ours = 81.0 * share(sky, time) / night;
            assert!((ours - recorded).abs() < 8.0, "{sky:?} {time}: {ours}");
        }
    }

    #[test]
    fn the_sky_darkens_as_in_the_table_of_the_wiki() {
        for (time, clear, rain) in [
            (0, 15, 12),
            (6000, 15, 12),
            (12_040, 15, 11),
            (12_041, 14, 11),
            (12_704, 11, 9),
            (13_187, 8, 7),
            (13_188, 7, 7),
            (13_669, 5, 5),
            (13_670, 4, 4),
            (18_000, 4, 4),
            (22_330, 4, 4),
            (22_812, 7, 7),
            (22_813, 8, 7),
            (23_992, 15, 12),
            (24_000 * 5 + 18_000, 4, 4),
        ] {
            assert_eq!(15 - darkening(time, Sky::Clear), clear, "clear, {time}");
            assert_eq!(15 - darkening(time, Sky::Rain), rain, "rain, {time}");
            assert_eq!(15 - darkening(time, Sky::Thunder), 5);
        }
    }
}
