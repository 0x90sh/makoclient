//! Whose hat a villager wears, that of its biome or that of its profession.
//!
//! The metadata files of the clothes say how much of the head they cover, and the rule comes from oracle run
//! 52340469462 (`1.21.11-shots-villagers`): all biomes with all professions, for villagers, zombie villagers and
//! the young of both.

use mako_assets::VersionJar;
use serde_json::Value;

use super::{
    VILLAGER_PROFESSIONS, VILLAGER_TYPES, ZOMBIE_VILLAGER_PROFESSIONS, ZOMBIE_VILLAGER_TYPES,
};

/// How much of the head a texture covers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Hat {
    #[default]
    None,
    Partial,
    Full,
}

impl Hat {
    fn of(file: &[u8]) -> Self {
        let meta: Value = serde_json::from_slice(file).unwrap_or_default();
        match meta["villager"]["hat"].as_str() {
            Some("partial") => Self::Partial,
            Some("full") => Self::Full,
            _ => Self::None,
        }
    }
}

/// The hats of one kind of villager.
#[derive(Debug, Clone, Copy, Default)]
struct Hats {
    types: [Hat; VILLAGER_TYPES.len()],
    professions: [Hat; VILLAGER_PROFESSIONS.len()],
}

impl Hats {
    fn read(
        types: &[&str; VILLAGER_TYPES.len()],
        professions: &[&str; VILLAGER_PROFESSIONS.len()],
        read: &mut impl FnMut(&str) -> Option<Vec<u8>>,
    ) -> Self {
        let mut hat =
            |path: &str| read(&format!("{path}.mcmeta")).map_or(Hat::None, |file| Hat::of(&file));
        Self {
            types: types.map(&mut hat),
            professions: professions.map(&mut hat),
        }
    }

    /// Whether the head of the biome's clothes is drawn under those of the profession.
    fn biome_shows(&self, kind: i32, profession: i32) -> bool {
        let at = |hats: &[Hat], index: i32| {
            usize::try_from(index)
                .ok()
                .and_then(|index| hats.get(index))
                .copied()
                .unwrap_or_default()
        };
        match at(&self.professions, profession.saturating_sub(1)) {
            Hat::None => true,
            Hat::Partial => at(&self.types, kind) != Hat::Full,
            Hat::Full => false,
        }
    }
}

/// The hats of villagers and zombie villagers.
#[derive(Debug, Clone, Copy, Default)]
pub struct VillagerHats {
    alive: Hats,
    zombie: Hats,
}

impl VillagerHats {
    pub fn read(jar: &mut VersionJar) -> Self {
        Self::read_with(&mut |path: &str| jar.read(path).ok())
    }

    fn read_with(read: &mut impl FnMut(&str) -> Option<Vec<u8>>) -> Self {
        Self {
            alive: Hats::read(&VILLAGER_TYPES, &VILLAGER_PROFESSIONS, read),
            zombie: Hats::read(&ZOMBIE_VILLAGER_TYPES, &ZOMBIE_VILLAGER_PROFESSIONS, read),
        }
    }

    pub fn biome_shows(&self, zombie: bool, kind: i32, profession: i32) -> bool {
        let hats = if zombie { &self.zombie } else { &self.alive };
        hats.biome_shows(kind, profession)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DESERT: i32 = 0;
    const SNOW: i32 = 4;
    const SWAMP: i32 = 5;
    const BUTCHER: i32 = 2;
    const FARMER: i32 = 5;
    const MASON: i32 = 10;

    /// The files of the game that say something.
    fn game(path: &str) -> Option<Vec<u8>> {
        let hat = match path.strip_prefix("assets/minecraft/textures/entity/")? {
            "villager/type/desert.png.mcmeta" | "villager/type/snow.png.mcmeta" => "full",
            other => match other.split_once("/profession/")?.1 {
                "butcher.png.mcmeta" => "partial",
                "farmer.png.mcmeta" | "fisherman.png.mcmeta" => "full",
                _ => return None,
            },
        };
        Some(format!("{{\"villager\": {{\"hat\": \"{hat}\"}}}}").into_bytes())
    }

    #[test]
    fn a_professions_hat_takes_the_place_of_the_biomes_like_the_real_one() {
        let hats = VillagerHats::read_with(&mut game);
        for (zombie, kind, profession, shows) in [
            (false, DESERT, 0, true),
            (false, DESERT, MASON, true),
            (false, DESERT, FARMER, false),
            (false, SWAMP, FARMER, false),
            // The butcher's band leaves a hat only to a biome that does not fill the head.
            (false, DESERT, BUTCHER, false),
            (false, SNOW, BUTCHER, false),
            (false, SWAMP, BUTCHER, true),
            // No biome's clothes fill a zombie villager's head.
            (true, DESERT, BUTCHER, true),
            (true, SNOW, BUTCHER, true),
            (true, DESERT, FARMER, false),
            // What no server should send.
            (false, -1, i32::MIN, true),
            (false, 99, BUTCHER, true),
            (false, DESERT, 99, true),
        ] {
            assert_eq!(
                hats.biome_shows(zombie, kind, profession),
                shows,
                "zombie {zombie}, biome {kind}, profession {profession}"
            );
        }
    }

    #[test]
    fn a_broken_file_of_a_pack_says_nothing() {
        for file in [
            &b""[..],
            b"[]",
            b"{\"villager\": 3}",
            b"{\"villager\": {\"hat\": 1}}",
        ] {
            assert_eq!(Hat::of(file), Hat::None);
        }
    }
}
