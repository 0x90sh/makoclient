//! Which kinds of damage belong together. The game's own data files say it (`tags/damage_type`), and
//! the kinds are numbered by the names of its files. A server without them goes by the same lists as
//! they were recorded.

use super::game_data::GameData;

const REGISTRY: &str = "minecraft:damage_type";
/// Campfire, fireball, hot floor, in fire, lava, on fire and a fireball of nobody: the scene
/// `damage_fire_resistance` of `1.21.11-own-effects`, the fireballs from `1.21.11-server-wear`.
const FIRE: [i32; 7] = [3, 14, 20, 21, 24, 31, 46];
/// Generic kill, out of world and starve: the scenes `damage_resistance_*`.
const UNRESISTED: [i32; 3] = [19, 32, 40];

/// Kinds of damage, a bit for each number.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DamageTypes(u64);

impl DamageTypes {
    pub fn fire(data: Option<&GameData>) -> Self {
        Self::tagged(data, &["minecraft:is_fire"], &FIRE)
    }

    /// What Resistance does nothing against.
    pub fn unresisted(data: Option<&GameData>) -> Self {
        let tags = [
            "minecraft:bypasses_resistance",
            "minecraft:bypasses_effects",
        ];
        Self::tagged(data, &tags, &UNRESISTED)
    }

    fn tagged(data: Option<&GameData>, names: &[&str], recorded: &[i32]) -> Self {
        let registries = data.into_iter().flat_map(|data| &data.tags);
        let sets = registries
            .filter(|tags| tags.registry == REGISTRY)
            .flat_map(|tags| &tags.tags)
            .filter(|set| names.contains(&set.name.as_str()));
        let recorded = if crate::v774::effects::m(53) && recorded.len() == 7 { &recorded[1..] } else { recorded };
        let found = Self::of(sets.flat_map(|set| &set.entries));
        if found == Self::default() {
            return Self::of(recorded);
        }
        found
    }

    fn of<'a>(ids: impl IntoIterator<Item = &'a i32>) -> Self {
        let bit = |id: &i32| 1u64.checked_shl(u32::try_from(*id).ok()?);
        Self(
            ids.into_iter()
                .filter_map(bit)
                .fold(0, |all, bit| all | bit),
        )
    }

    pub fn contains(self, damage_type: i32) -> bool {
        self.0 & Self::of([&damage_type]).0 != 0
    }
}

#[cfg(test)]
mod tests {
    use mako_protocol::v774::configuration::{RegistryTags, TagSet};

    use super::*;

    #[test]
    fn the_files_of_the_player_come_first() {
        let recorded = DamageTypes::fire(None);
        let held: Vec<i32> = (-5..200).filter(|id| recorded.contains(*id)).collect();
        assert_eq!(held, FIRE);
        let tag = |name: &str, entries: &[i32]| TagSet {
            name: name.into(),
            entries: entries.to_vec(),
        };
        let data = GameData {
            registries: Vec::new(),
            tags: vec![
                RegistryTags {
                    registry: "minecraft:block".into(),
                    tags: vec![tag("minecraft:is_fire", &[9])],
                },
                RegistryTags {
                    registry: REGISTRY.into(),
                    tags: vec![
                        tag("minecraft:bypasses_effects", &[7]),
                        tag("minecraft:bypasses_resistance", &[8, 5]),
                        tag("minecraft:is_fire", &[1, 2, -1, 64]),
                    ],
                },
            ],
            entity_ids: Default::default(),
        };
        assert_eq!(DamageTypes::fire(Some(&data)), DamageTypes::of(&[1, 2]));
        let unresisted = DamageTypes::unresisted(Some(&data));
        assert_eq!(unresisted, DamageTypes::of(&[5, 7, 8]));
    }
}
