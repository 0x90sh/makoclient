use mako_protocol::v774::configuration::{Registry, RegistryEntry};
use mako_protocol::v774::nbt::Nbt;
use std::collections::HashMap;

use mako_world_v774::{AIR, BlockRegistry, Dimension, ItemRegistry, placed_block_name};

use super::game_data::{EntityIds, GameData};

pub const OVERWORLD: &str = "minecraft:overworld";
pub const REGISTRY_DIMENSION_TYPE: &str = "minecraft:dimension_type";
pub const REGISTRY_BIOME: &str = "minecraft:worldgen/biome";
pub const REGISTRY_ENTITY_TYPE: &str = "minecraft:entity_type";
pub const PLAYER: &str = "minecraft:player";
pub const ITEM: &str = "minecraft:item";
pub const EXPERIENCE_ORB: &str = "minecraft:experience_orb";
pub const ARROW: &str = "minecraft:arrow";
pub const LIGHTNING_BOLT: &str = "minecraft:lightning_bolt";
pub const FALLING_BLOCK: &str = "minecraft:falling_block";

fn flag(value: bool) -> Nbt {
    Nbt::Byte(i8::from(value))
}

pub fn overworld_dimension_type(dimension: Dimension) -> Nbt {
    Nbt::Compound(vec![
        ("has_skylight".into(), flag(true)),
        ("has_ceiling".into(), flag(false)),
        ("coordinate_scale".into(), Nbt::Double(1.0)),
        ("ambient_light".into(), Nbt::Float(0.0)),
        ("min_y".into(), Nbt::Int(dimension.min_y)),
        ("height".into(), Nbt::Int(dimension.height as i32)),
        ("logical_height".into(), Nbt::Int(dimension.height as i32)),
        (
            "infiniburn".into(),
            Nbt::String("#minecraft:infiniburn_overworld".into()),
        ),
        ("effects".into(), Nbt::String("minecraft:overworld".into())),
        ("natural".into(), flag(true)),
        ("ultrawarm".into(), flag(false)),
        ("bed_works".into(), flag(true)),
        ("respawn_anchor_works".into(), flag(false)),
        ("piglin_safe".into(), flag(false)),
        ("has_raids".into(), flag(true)),
        ("monster_spawn_light_level".into(), Nbt::Int(7)),
        ("monster_spawn_block_light_limit".into(), Nbt::Int(0)),
    ])
}

/// Every biome of 1.21.11 (names only: the client has the data), plains first because the
/// generated chunks use biome 0. A shot scene that fills biomes names any of them.
pub const BIOME_NAMES: [&str; 65] = [
    "minecraft:plains",
    "minecraft:badlands",
    "minecraft:bamboo_jungle",
    "minecraft:basalt_deltas",
    "minecraft:beach",
    "minecraft:birch_forest",
    "minecraft:cherry_grove",
    "minecraft:cold_ocean",
    "minecraft:crimson_forest",
    "minecraft:dark_forest",
    "minecraft:deep_cold_ocean",
    "minecraft:deep_dark",
    "minecraft:deep_frozen_ocean",
    "minecraft:deep_lukewarm_ocean",
    "minecraft:deep_ocean",
    "minecraft:desert",
    "minecraft:dripstone_caves",
    "minecraft:end_barrens",
    "minecraft:end_highlands",
    "minecraft:end_midlands",
    "minecraft:eroded_badlands",
    "minecraft:flower_forest",
    "minecraft:forest",
    "minecraft:frozen_ocean",
    "minecraft:frozen_peaks",
    "minecraft:frozen_river",
    "minecraft:grove",
    "minecraft:ice_spikes",
    "minecraft:jagged_peaks",
    "minecraft:jungle",
    "minecraft:lukewarm_ocean",
    "minecraft:lush_caves",
    "minecraft:mangrove_swamp",
    "minecraft:meadow",
    "minecraft:mushroom_fields",
    "minecraft:nether_wastes",
    "minecraft:ocean",
    "minecraft:old_growth_birch_forest",
    "minecraft:old_growth_pine_taiga",
    "minecraft:old_growth_spruce_taiga",
    "minecraft:pale_garden",
    "minecraft:river",
    "minecraft:savanna",
    "minecraft:savanna_plateau",
    "minecraft:small_end_islands",
    "minecraft:snowy_beach",
    "minecraft:snowy_plains",
    "minecraft:snowy_slopes",
    "minecraft:snowy_taiga",
    "minecraft:soul_sand_valley",
    "minecraft:sparse_jungle",
    "minecraft:stony_peaks",
    "minecraft:stony_shore",
    "minecraft:sunflower_plains",
    "minecraft:swamp",
    "minecraft:taiga",
    "minecraft:the_end",
    "minecraft:the_void",
    "minecraft:warm_ocean",
    "minecraft:warped_forest",
    "minecraft:windswept_forest",
    "minecraft:windswept_gravelly_hills",
    "minecraft:windswept_hills",
    "minecraft:windswept_savanna",
    "minecraft:wooded_badlands",
];

/// The registries a client gets before it joins. With the game's data they are the ones of a real
/// host; without it, only what our own client needs.
pub(super) fn registries(dimension: Dimension, data: Option<&GameData>) -> Vec<Registry> {
    let overworld = || RegistryEntry {
        id: OVERWORLD.into(),
        data: Some(overworld_dimension_type(dimension)),
    };
    if let Some(data) = data {
        let mut registries = data.registries.clone();
        if dimension != Dimension::OVERWORLD {
            // Not the height the game's own data names.
            let types = registries
                .iter_mut()
                .find(|registry| registry.id == REGISTRY_DIMENSION_TYPE);
            let entries = types.into_iter().flat_map(|types| &mut types.entries);
            for entry in entries.filter(|entry| entry.id == OVERWORLD) {
                *entry = overworld();
            }
        }
        return registries;
    }
    let named = |names: &mut dyn Iterator<Item = &str>| {
        names
            .map(|name| RegistryEntry {
                id: name.into(),
                data: None,
            })
            .collect()
    };
    vec![
        Registry {
            id: REGISTRY_DIMENSION_TYPE.into(),
            entries: vec![overworld()],
        },
        Registry {
            id: REGISTRY_BIOME.into(),
            entries: named(&mut BIOME_NAMES.into_iter()),
        },
        Registry {
            id: REGISTRY_ENTITY_TYPE.into(),
            entries: named(&mut EntityIds::own_names()),
        },
    ]
}

pub fn item_blocks(items: &ItemRegistry, blocks: &BlockRegistry) -> HashMap<i32, u32> {
    let mut map = HashMap::new();
    for index in 0..items.item_count() {
        let Ok(index) = u16::try_from(index) else {
            break;
        };
        let Some(entry) = items.item(index) else {
            continue;
        };
        if !entry.is_block_item() {
            continue;
        }
        if let Some(state) = blocks.default_state(placed_block_name(&entry.name))
            && state != AIR
        {
            map.insert(i32::from(index), state);
        }
    }
    map
}
