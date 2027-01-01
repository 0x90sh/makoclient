//! What a survival player gets for breaking a block, from the Minecraft Wiki
//! drop tables. Random counts use the lowest count of their range; chance
//! drops (saplings, seeds, flint) are left out. Tools with Silk Touch or
//! Fortune are not handled yet.

use mako_world_v774::{BlockRegistry, BlockState};

/// What a block in this state drops. One item is a whole door, bed or tall plant: it comes from the lower half
/// or the head, whichever half goes first (`1.21.11-supports`, `two_halves`). The part of a pale moss carpet that
/// climbs a wall has none either (`looks`).
pub(super) fn drop_of(registry: &BlockRegistry, state: BlockState) -> Option<(String, i32)> {
    let nothing = is_second_half(registry, state)
        || registry.short_name(state) == Some("pale_moss_carpet")
            && registry.property(state, "bottom") == Some("false");
    let name = registry.short_name(state).filter(|_| !nothing);
    name.and_then(harvest_drop)
}

/// The half that has no item of its own.
pub(super) fn is_second_half(registry: &BlockRegistry, state: BlockState) -> bool {
    registry.property(state, "half") == Some("upper")
        || registry.property(state, "part") == Some("foot")
}

/// The item and count a block drops when harvested with a fitting tool,
/// `None` when it drops nothing. Blocks not listed drop themselves.
fn harvest_drop(short_name: &str) -> Option<(String, i32)> {
    let item = |name: &str, count: i32| Some((format!("minecraft:{name}"), count));
    match short_name {
        "grass_block" | "dirt_path" | "farmland" | "mycelium" | "podzol" => item("dirt", 1),
        "stone" => item("cobblestone", 1),
        "deepslate" => item("cobbled_deepslate", 1),
        "coal_ore" | "deepslate_coal_ore" => item("coal", 1),
        "iron_ore" | "deepslate_iron_ore" => item("raw_iron", 1),
        "gold_ore" | "deepslate_gold_ore" => item("raw_gold", 1),
        "copper_ore" | "deepslate_copper_ore" => item("raw_copper", 2),
        "diamond_ore" | "deepslate_diamond_ore" => item("diamond", 1),
        "emerald_ore" | "deepslate_emerald_ore" => item("emerald", 1),
        "lapis_ore" | "deepslate_lapis_ore" => item("lapis_lazuli", 4),
        "redstone_ore" | "deepslate_redstone_ore" => item("redstone", 4),
        "nether_quartz_ore" => item("quartz", 1),
        "nether_gold_ore" => item("gold_nugget", 2),
        "bookshelf" => item("book", 3),
        "clay" => item("clay_ball", 4),
        "snow_block" => item("snowball", 4),
        "glowstone" => item("glowstone_dust", 2),
        "melon" => item("melon_slice", 3),
        "wall_torch" => item("torch", 1),
        "soul_wall_torch" => item("soul_torch", 1),
        "redstone_wall_torch" => item("redstone_torch", 1),
        "redstone_wire" => item("redstone", 1),
        "tripwire" => item("string", 1),
        "potatoes" => item("potato", 1),
        "carrots" => item("carrot", 1),
        "beetroots" => item("beetroot_seeds", 1),
        "wheat" => item("wheat_seeds", 1),
        "cocoa" => item("cocoa_beans", 1),
        "sweet_berry_bush" => item("sweet_berries", 1),
        "pumpkin_stem" | "attached_pumpkin_stem" => item("pumpkin_seeds", 1),
        "melon_stem" | "attached_melon_stem" => item("melon_seeds", 1),
        "short_grass" | "tall_grass" | "fern" | "large_fern" | "dead_bush" | "seagrass"
        | "tall_seagrass" | "glass" | "glass_pane" | "ice" | "packed_ice" | "blue_ice"
        | "spawner" | "budding_amethyst" | "bedrock" | "fire" | "soul_fire" => None,
        name if name.starts_with("potted_") => item("flower_pot", 1),
        name if name.ends_with("_wall_sign") => item(&name.replace("_wall_sign", "_sign"), 1),
        name if name.ends_with("_wall_hanging_sign") => {
            item(&name.replace("_wall_hanging_sign", "_hanging_sign"), 1)
        }
        name if name.ends_with("_wall_banner") => item(&name.replace("_wall_banner", "_banner"), 1),
        name if name.ends_with("_wall_head") || name.ends_with("_wall_skull") => {
            item(&name.replace("_wall_", "_"), 1)
        }
        name if name.ends_with("_leaves")
            || name.ends_with("_stained_glass")
            || name.ends_with("_stained_glass_pane")
            || name.starts_with("infested_") =>
        {
            None
        }
        name => item(name, 1),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn common_blocks_drop_what_vanilla_drops() {
        assert_eq!(
            harvest_drop("grass_block"),
            Some(("minecraft:dirt".into(), 1))
        );
        assert_eq!(
            harvest_drop("stone"),
            Some(("minecraft:cobblestone".into(), 1))
        );
        assert_eq!(
            harvest_drop("diamond_ore"),
            Some(("minecraft:diamond".into(), 1))
        );
        assert_eq!(
            harvest_drop("lapis_ore"),
            Some(("minecraft:lapis_lazuli".into(), 4))
        );
        assert_eq!(
            harvest_drop("oak_log"),
            Some(("minecraft:oak_log".into(), 1))
        );
        assert_eq!(harvest_drop("dirt"), Some(("minecraft:dirt".into(), 1)));
        assert_eq!(
            harvest_drop("wall_torch"),
            Some(("minecraft:torch".into(), 1))
        );
        assert_eq!(
            harvest_drop("redstone_wire"),
            Some(("minecraft:redstone".into(), 1))
        );
        assert_eq!(
            harvest_drop("carrots"),
            Some(("minecraft:carrot".into(), 1))
        );
        assert_eq!(
            harvest_drop("oak_wall_sign"),
            Some(("minecraft:oak_sign".into(), 1))
        );
        assert_eq!(
            harvest_drop("potted_poppy"),
            Some(("minecraft:flower_pot".into(), 1))
        );
    }

    #[test]
    fn glass_leaves_and_plants_drop_nothing() {
        for name in [
            "glass",
            "oak_leaves",
            "red_stained_glass",
            "short_grass",
            "infested_stone",
        ] {
            assert_eq!(harvest_drop(name), None, "{name}");
        }
    }
}
