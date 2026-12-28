use mako_protocol::v774::configuration::{Registry, RegistryEntry, RegistryTags};
use mako_protocol::v774::nbt::Nbt;
use std::collections::HashMap;

use mako_world_v774::{AIR, BlockRegistry, Dimension, ItemRegistry, placed_block_name};

pub const OVERWORLD: &str = "minecraft:overworld";
pub const REGISTRY_DIMENSION_TYPE: &str = "minecraft:dimension_type";
pub const REGISTRY_BIOME: &str = "minecraft:worldgen/biome";
pub const REGISTRY_ENTITY_TYPE: &str = "minecraft:entity_type";
pub const PLAYER: &str = "minecraft:player";
pub const PLAYER_KIND: i32 = 0;
pub const ITEM: &str = "minecraft:item";
pub const ITEM_KIND: i32 = 1;
pub const EXPERIENCE_ORB: &str = "minecraft:experience_orb";
pub const EXPERIENCE_ORB_KIND: i32 = 2;
pub const ARROW: &str = "minecraft:arrow";
pub const ARROW_KIND: i32 = 3;
/// The first mob in the entity type registry; the rest follow in `MobKind::ALL` order.
pub const MOB_KIND_BASE: i32 = 4;
pub const LIGHTNING_BOLT: &str = "minecraft:lightning_bolt";
/// Behind the mobs.
pub const LIGHTNING_KIND: i32 = MOB_KIND_BASE + super::mobs::MobKind::ALL.len() as i32;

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

/// Every banner pattern of 1.21.11 in the order of the real server's Registry Data (names only: the
/// client has the data). Items name a pattern by its place in here, also in saved worlds.
pub const BANNER_PATTERNS: [&str; 43] = [
    "minecraft:base",
    "minecraft:border",
    "minecraft:bricks",
    "minecraft:circle",
    "minecraft:creeper",
    "minecraft:cross",
    "minecraft:curly_border",
    "minecraft:diagonal_left",
    "minecraft:diagonal_right",
    "minecraft:diagonal_up_left",
    "minecraft:diagonal_up_right",
    "minecraft:flow",
    "minecraft:flower",
    "minecraft:globe",
    "minecraft:gradient",
    "minecraft:gradient_up",
    "minecraft:guster",
    "minecraft:half_horizontal",
    "minecraft:half_horizontal_bottom",
    "minecraft:half_vertical",
    "minecraft:half_vertical_right",
    "minecraft:mojang",
    "minecraft:piglin",
    "minecraft:rhombus",
    "minecraft:skull",
    "minecraft:small_stripes",
    "minecraft:square_bottom_left",
    "minecraft:square_bottom_right",
    "minecraft:square_top_left",
    "minecraft:square_top_right",
    "minecraft:straight_cross",
    "minecraft:stripe_bottom",
    "minecraft:stripe_center",
    "minecraft:stripe_downleft",
    "minecraft:stripe_downright",
    "minecraft:stripe_left",
    "minecraft:stripe_middle",
    "minecraft:stripe_right",
    "minecraft:stripe_top",
    "minecraft:triangle_bottom",
    "minecraft:triangle_top",
    "minecraft:triangles_bottom",
    "minecraft:triangles_top",
];
const REGISTRY_BANNER_PATTERN: &str = "minecraft:banner_pattern";

pub fn registries(dimension: Dimension) -> Vec<Registry> {
    vec![
        Registry {
            id: REGISTRY_DIMENSION_TYPE.into(),
            entries: vec![RegistryEntry {
                id: OVERWORLD.into(),
                data: Some(overworld_dimension_type(dimension)),
            }],
        },
        Registry {
            id: REGISTRY_BIOME.into(),
            entries: BIOME_NAMES
                .iter()
                .map(|name| RegistryEntry {
                    id: (*name).into(),
                    data: None,
                })
                .collect(),
        },
        Registry {
            id: REGISTRY_BANNER_PATTERN.into(),
            entries: BANNER_PATTERNS
                .iter()
                .map(|name| RegistryEntry {
                    id: (*name).into(),
                    data: None,
                })
                .collect(),
        },
        Registry {
            id: REGISTRY_ENTITY_TYPE.into(),
            entries: vec![
                RegistryEntry {
                    id: PLAYER.into(),
                    data: None,
                },
                RegistryEntry {
                    id: ITEM.into(),
                    data: None,
                },
                RegistryEntry {
                    id: EXPERIENCE_ORB.into(),
                    data: None,
                },
                RegistryEntry {
                    id: ARROW.into(),
                    data: None,
                },
            ]
            .into_iter()
            .chain(super::mobs::MobKind::ALL.iter().map(|kind| RegistryEntry {
                id: kind.name().into(),
                data: None,
            }))
            .chain([RegistryEntry {
                id: LIGHTNING_BOLT.into(),
                data: None,
            }])
            .collect(),
        },
    ]
}

pub fn tags() -> Vec<RegistryTags> {
    Vec::new()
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
