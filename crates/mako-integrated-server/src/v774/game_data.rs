//! What a client expects to hear of the game's own data before it joins: registries, tags and the
//! numbers of the entity types. A real host reads the same files out of its jar and sends the
//! registries as names only (recorded: `traces/1.21.11-sound/join.json`, `update-tags-1211.hex`).

use std::collections::HashMap;
use std::sync::Arc;

use mako_protocol::v774::configuration::{Registry, RegistryEntry, RegistryTags, TagSet};
use mako_protocol::v774::nbt::Nbt;
use mako_world_v774::RegistryLookups;
use serde_json::Value;

use super::mobs::MobKind;
use super::registries::{
    ARROW, BIOME_NAMES, EXPERIENCE_ORB, FALLING_BLOCK, ITEM, LIGHTNING_BOLT, PLAYER,
    REGISTRY_BIOME, REGISTRY_ENTITY_TYPE,
};

/// Where the game's own data pack lies in its jar.
pub const DATA_DIR: &str = "data/minecraft/";
const TAG_DIR: &str = "data/minecraft/tags/";
const ENCHANTMENT: &str = "minecraft:enchantment";
const ENCHANTMENT_DIR: &str = "data/minecraft/enchantment/";
const SUFFIX: &str = ".json";

/// The registries a real host sends, in its order.
const SENT: [&str; 23] = [
    REGISTRY_BIOME,
    "minecraft:chat_type",
    "minecraft:trim_pattern",
    "minecraft:trim_material",
    "minecraft:wolf_variant",
    "minecraft:wolf_sound_variant",
    "minecraft:pig_variant",
    "minecraft:frog_variant",
    "minecraft:cat_variant",
    "minecraft:cow_variant",
    "minecraft:chicken_variant",
    "minecraft:zombie_nautilus_variant",
    "minecraft:painting_variant",
    "minecraft:dimension_type",
    "minecraft:damage_type",
    "minecraft:banner_pattern",
    "minecraft:enchantment",
    "minecraft:jukebox_song",
    "minecraft:instrument",
    "minecraft:test_environment",
    "minecraft:test_instance",
    "minecraft:dialog",
    "minecraft:timeline",
];

/// The registries whose tags a real host sends, in its order.
const TAGGED: [&str; 14] = [
    "minecraft:banner_pattern",
    "minecraft:fluid",
    "minecraft:game_event",
    "minecraft:item",
    "minecraft:timeline",
    "minecraft:enchantment",
    "minecraft:painting_variant",
    "minecraft:block",
    "minecraft:instrument",
    REGISTRY_ENTITY_TYPE,
    REGISTRY_BIOME,
    "minecraft:point_of_interest_type",
    "minecraft:damage_type",
    "minecraft:dialog",
];

/// The tagged registries that every client has built in. Their numbers come from the game's
/// registries report.
pub const BUILT_IN: [&str; 6] = [
    "minecraft:fluid",
    "minecraft:game_event",
    "minecraft:item",
    "minecraft:block",
    REGISTRY_ENTITY_TYPE,
    "minecraft:point_of_interest_type",
];

/// Tags name each other. The game's own are at most a few deep.
const MAX_DEPTH: u8 = 16;

fn path_of(registry: &str) -> &str {
    registry.strip_prefix("minecraft:").unwrap_or(registry)
}

/// The numbers of the entities our worlds have, as Add Entity names them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EntityIds {
    pub player: i32,
    pub item: i32,
    pub experience_orb: i32,
    pub arrow: i32,
    pub lightning_bolt: i32,
    pub falling_block: i32,
    mobs: [i32; MobKind::ALL.len()],
}

impl EntityIds {
    fn named(id: impl Fn(&str) -> Option<i32>) -> Option<Self> {
        let mut mobs = [0; MobKind::ALL.len()];
        for (slot, kind) in mobs.iter_mut().zip(MobKind::ALL) {
            *slot = id(kind.name())?;
        }
        Some(Self {
            player: id(PLAYER)?,
            item: id(ITEM)?,
            experience_orb: id(EXPERIENCE_ORB)?,
            arrow: id(ARROW)?,
            lightning_bolt: id(LIGHTNING_BOLT)?,
            falling_block: id(FALLING_BLOCK)?,
            mobs,
        })
    }

    pub fn mob(&self, kind: MobKind) -> i32 {
        self.mobs[kind as usize]
    }

    /// The entities of a world without the game's data, which sends a registry of its own.
    pub(super) fn own_names() -> impl Iterator<Item = &'static str> {
        [PLAYER, ITEM, EXPERIENCE_ORB, ARROW]
            .into_iter()
            .chain(MobKind::ALL.map(MobKind::name))
            .chain([LIGHTNING_BOLT, FALLING_BLOCK])
    }
}

/// The numbers in [`EntityIds::own_names`].
impl Default for EntityIds {
    fn default() -> Self {
        Self {
            player: 0,
            item: 1,
            experience_orb: 2,
            arrow: 3,
            mobs: std::array::from_fn(|index| 4 + index as i32),
            lightning_bolt: 4 + MobKind::ALL.len() as i32,
            falling_block: 5 + MobKind::ALL.len() as i32,
        }
    }
}

/// The part of the game's own data that a host sends, and what its own rules need of it.
#[derive(Debug, Clone)]
pub struct GameData {
    pub(super) registries: Vec<Registry>,
    pub(super) tags: Vec<RegistryTags>,
    pub(super) entity_ids: EntityIds,
    /// The same numbers and tags to look things up in, with what the files say of the enchantments.
    pub(super) lookups: Arc<RegistryLookups>,
}

impl GameData {
    /// The files whose contents [`GameData::read`] wants, out of all names in the jar.
    pub fn wants(path: &str) -> bool {
        if !path.ends_with(SUFFIX) {
            return false;
        }
        if path.starts_with(ENCHANTMENT_DIR) {
            return true;
        }
        path.strip_prefix(TAG_DIR).is_some_and(|tag| {
            TAGGED.iter().any(|registry| {
                let name = tag.strip_prefix(path_of(registry));
                name.is_some_and(|name| name.starts_with('/'))
            })
        })
    }

    /// `names` are the jar's entries below [`DATA_DIR`], `files` the wanted ones among them, and
    /// `built_in` the names of each of [`BUILT_IN`] in the order of their numbers. `None` when
    /// something is missing: half of the data would only confuse a client.
    pub fn read(
        names: &[String],
        files: &HashMap<String, Vec<u8>>,
        built_in: &[Vec<String>],
    ) -> Option<Self> {
        let registries: Vec<Registry> = SENT
            .iter()
            .map(|registry| {
                let mut entries = entries_of(registry, names);
                if *registry == REGISTRY_BIOME {
                    // The chunks of our worlds count the biomes in this order.
                    entries = BIOME_NAMES.map(str::to_owned).to_vec();
                }
                (!entries.is_empty()).then(|| Registry {
                    id: (*registry).to_owned(),
                    entries: entries
                        .into_iter()
                        .map(|id| RegistryEntry { id, data: None })
                        .collect(),
                })
            })
            .collect::<Option<_>>()?;
        let mut numbers: HashMap<&str, HashMap<&str, i32>> = HashMap::new();
        for registry in &registries {
            let ids = registry.entries.iter().map(|entry| entry.id.as_str());
            numbers.insert(&registry.id, numbered(ids));
        }
        if built_in.len() != BUILT_IN.len() || built_in.iter().any(Vec::is_empty) {
            return None;
        }
        for (registry, names) in BUILT_IN.iter().zip(built_in) {
            numbers.insert(registry, numbered(names.iter().map(String::as_str)));
        }
        let entities = numbers.get(REGISTRY_ENTITY_TYPE)?;
        let entity_ids = EntityIds::named(|name| entities.get(name).copied())?;
        let tags: Vec<RegistryTags> = TAGGED
            .iter()
            .map(|registry| {
                Some(RegistryTags {
                    registry: (*registry).to_owned(),
                    tags: tags_of(registry, files, numbers.get(registry)?)?,
                })
            })
            .collect::<Option<_>>()?;
        let lookups = lookups(&registries, &tags, files, built_in)?;
        Some(Self {
            registries,
            tags,
            entity_ids,
            lookups: Arc::new(lookups),
        })
    }
}

fn lookups(
    sent: &[Registry],
    tags: &[RegistryTags],
    files: &HashMap<String, Vec<u8>>,
    built_in: &[Vec<String>],
) -> Option<RegistryLookups> {
    let mut registries = sent.to_vec();
    let enchantments = registries.iter_mut().find(|of| of.id == ENCHANTMENT)?;
    for entry in &mut enchantments.entries {
        let path = format!("{ENCHANTMENT_DIR}{}{SUFFIX}", path_of(&entry.id));
        if let Some(file) = files.get(&path) {
            entry.data = Nbt::from_json(&serde_json::from_slice(file).ok()?);
        }
    }
    registries.extend(BUILT_IN.iter().zip(built_in).map(|(registry, names)| {
        Registry {
            id: (*registry).to_owned(),
            entries: names
                .iter()
                .map(|name| RegistryEntry {
                    id: name.clone(),
                    data: None,
                })
                .collect(),
        }
    }));
    RegistryLookups::from_registries(&registries, tags).ok()
}

fn numbered<'a>(names: impl Iterator<Item = &'a str>) -> HashMap<&'a str, i32> {
    names.zip(0..).collect()
}

/// A registry's entries: the names of its files, sorted.
fn entries_of(registry: &str, names: &[String]) -> Vec<String> {
    let directory = format!("{DATA_DIR}{}/", path_of(registry));
    let mut entries: Vec<String> = names
        .iter()
        .filter_map(|path| path.strip_prefix(&directory)?.strip_suffix(SUFFIX))
        .map(|name| format!("minecraft:{name}"))
        .collect();
    entries.sort_unstable();
    entries
}

fn tags_of(
    registry: &str,
    files: &HashMap<String, Vec<u8>>,
    numbers: &HashMap<&str, i32>,
) -> Option<Vec<TagSet>> {
    let directory = format!("{TAG_DIR}{}/", path_of(registry));
    let mut lists: Vec<(String, Vec<String>)> = Vec::new();
    for (path, bytes) in files {
        let Some(name) = path
            .strip_prefix(&directory)
            .and_then(|name| name.strip_suffix(SUFFIX))
        else {
            continue;
        };
        let file: Value = serde_json::from_slice(bytes).ok()?;
        let values = file["values"].as_array()?.iter();
        let values = values.map(|value| value.as_str().map(str::to_owned));
        lists.push((format!("minecraft:{name}"), values.collect::<Option<_>>()?));
    }
    lists.sort_unstable();
    let lists_by_name: HashMap<&str, &[String]> = lists
        .iter()
        .map(|(name, values)| (name.as_str(), values.as_slice()))
        .collect();
    lists
        .iter()
        .map(|(name, _)| {
            let mut entries = Vec::new();
            expand(name, &lists_by_name, numbers, MAX_DEPTH, &mut entries)?;
            Some(TagSet {
                name: name.clone(),
                entries,
            })
        })
        .collect()
}

/// The members of a tag in the order of its file, a tag it names in the place where it names it.
fn expand(
    tag: &str,
    lists: &HashMap<&str, &[String]>,
    numbers: &HashMap<&str, i32>,
    depth: u8,
    out: &mut Vec<i32>,
) -> Option<()> {
    for value in *lists.get(tag)? {
        if let Some(inner) = value.strip_prefix('#') {
            expand(inner, lists, numbers, depth.checked_sub(1)?, out)?;
        } else {
            let id = *numbers.get(value.as_str())?;
            if !out.contains(&id) {
                out.push(id);
            }
        }
    }
    Some(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    type Files = (Vec<String>, HashMap<String, Vec<u8>>, Vec<Vec<String>>);

    /// One entry in every registry, and a few built in names in an order that is not ours.
    fn files() -> Files {
        let mut names: Vec<String> = SENT
            .iter()
            .map(|registry| format!("{DATA_DIR}{}/one.json", path_of(registry)))
            .collect();
        names.push(format!("{DATA_DIR}cat_variant/all_black.json"));
        let tags = [
            ("item/planks", r##"{"values":["minecraft:stone"]}"##),
            (
                "item/fuel/wood",
                r##"{"values":["minecraft:b","#minecraft:planks","minecraft:b","minecraft:a"]}"##,
            ),
            (
                "worldgen/biome/is_warm",
                r##"{"values":["minecraft:desert"]}"##,
            ),
        ];
        let tags = tags
            .map(|(name, text)| (format!("{TAG_DIR}{name}.json"), text.as_bytes().to_vec()))
            .into_iter()
            .collect();
        let built_in = BUILT_IN
            .iter()
            .map(|registry| match *registry {
                REGISTRY_ENTITY_TYPE => {
                    let mut names: Vec<_> = EntityIds::own_names().map(str::to_owned).collect();
                    names.reverse();
                    names
                }
                _ => ["a", "stone", "b"].map(|n| format!("minecraft:{n}")).into(),
            })
            .collect();
        (names, tags, built_in)
    }

    fn members<'a>(data: &'a GameData, registry: &str, tag: &str) -> &'a [i32] {
        let of = data.tags.iter().find(|tags| tags.registry == registry);
        let tag = of.unwrap().tags.iter().find(|set| set.name == tag);
        &tag.unwrap().entries
    }

    #[test]
    fn a_registry_is_the_sorted_names_of_its_files_without_data() {
        let (names, tags, built_in) = files();
        let data = GameData::read(&names, &tags, &built_in).unwrap();
        let sent: Vec<&str> = data.registries.iter().map(|r| r.id.as_str()).collect();
        assert_eq!(sent, SENT);
        let cats = data
            .registries
            .iter()
            .find(|r| r.id.ends_with("cat_variant"));
        let cats = &cats.unwrap().entries;
        let names: Vec<&str> = cats.iter().map(|entry| entry.id.as_str()).collect();
        assert_eq!(names, ["minecraft:all_black", "minecraft:one"]);
        assert!(cats.iter().all(|entry| entry.data.is_none()));
    }

    #[test]
    fn a_tag_holds_the_members_of_the_tags_it_names_once_each() {
        let (names, tags, built_in) = files();
        let data = GameData::read(&names, &tags, &built_in).unwrap();
        let wood = members(&data, "minecraft:item", "minecraft:fuel/wood");
        assert_eq!(wood, [2, 1, 0]);
        let desert = BIOME_NAMES
            .iter()
            .position(|name| *name == "minecraft:desert");
        let warm = members(&data, REGISTRY_BIOME, "minecraft:is_warm");
        assert_eq!(warm, [desert.unwrap() as i32], "counted as our chunks do");
    }

    #[test]
    fn entities_get_the_numbers_of_the_report() {
        let (names, tags, built_in) = files();
        let ids = GameData::read(&names, &tags, &built_in).unwrap().entity_ids;
        let last = EntityIds::own_names().count() as i32 - 1;
        assert_eq!(ids.player, last);
        assert_eq!(ids.item, last - 1);
        assert_eq!(ids.falling_block, 0);
        assert_eq!(ids.lightning_bolt, 1);
        assert_eq!(ids.mob(MobKind::Pig), last - 4);
        assert_eq!(ids.mob(MobKind::Spider), 2);
    }

    #[test]
    fn our_own_numbers_follow_our_own_names() {
        let names: HashMap<&str, i32> = numbered(EntityIds::own_names());
        let named = EntityIds::named(|name| names.get(name).copied());
        assert_eq!(named, Some(EntityIds::default()));
    }

    #[test]
    fn half_of_the_data_is_no_data() {
        let (names, tags, built_in) = files();
        assert!(
            GameData::read(&names[1..], &tags, &built_in).is_some(),
            "biomes are ours"
        );
        assert!(GameData::read(&names[2..], &tags, &built_in).is_none());
        assert!(GameData::read(&names, &tags, &built_in[1..]).is_none());

        let bad = |path: &str, text: &str| {
            let mut files = tags.clone();
            files.insert(format!("{DATA_DIR}{path}.json"), text.as_bytes().to_vec());
            GameData::read(&names, &files, &built_in).is_none()
        };
        assert!(bad("tags/item/x", "{"));
        assert!(bad("tags/item/x", r##"{"values":["minecraft:nothing"]}"##));
        assert!(bad("tags/item/x", r##"{"values":["#minecraft:nothing"]}"##));
        assert!(
            bad("tags/item/x", r##"{"values":["#minecraft:x"]}"##),
            "names itself"
        );
        assert!(bad("enchantment/one", "{"));
    }

    #[test]
    fn our_rules_know_the_enchantments_and_clients_get_only_their_names() {
        let (names, mut files, built_in) = files();
        let file = br##"{"anvil_cost":4,"supported_items":"#minecraft:planks"}"##;
        files.insert(format!("{ENCHANTMENT_DIR}one.json"), file.to_vec());
        let data = GameData::read(&names, &files, &built_in).unwrap();
        assert_eq!(data.lookups.enchantment_anvil_cost(0), 4);
        assert_eq!(data.lookups.item_name(1), Some("minecraft:stone"));
        assert!(data.lookups.enchantment_supports(0, 1));
        assert!(!data.lookups.enchantment_supports(0, 2));
        let mut sent = data.registries.iter().flat_map(|of| &of.entries);
        assert!(sent.all(|entry| entry.data.is_none()));
    }

    #[test]
    fn only_the_tags_of_sent_registries_and_enchantments_are_read() {
        assert!(GameData::wants("data/minecraft/tags/item/planks.json"));
        assert!(GameData::wants(
            "data/minecraft/tags/worldgen/biome/is_ocean.json"
        ));
        assert!(!GameData::wants(
            "data/minecraft/tags/worldgen/structure/village.json"
        ));
        assert!(!GameData::wants("data/minecraft/tags/item/planks.txt"));
        assert!(GameData::wants("data/minecraft/enchantment/mending.json"));
        assert!(!GameData::wants("data/minecraft/recipe/chest.json"));
    }
}
