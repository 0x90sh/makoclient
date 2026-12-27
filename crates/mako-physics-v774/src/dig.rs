//! Survival block breaking speed. The formula follows the Minecraft Wiki
//! "Breaking" page. Tool speeds come from the `minecraft:tool` item component
//! and block tags. Hardness is not in the data reports, so the table below is
//! typed by hand from the wiki's hardness values.

use std::sync::Mutex;

use mako_world_v774::{BlockSet, BlockState, RegistryLookups, Tool};
use rustc_hash::FxHashSet;

use crate::collision::WorldCollider;

// Five post-break ticks swing before the sixth tick can start the next block
// (`finish_delay_hand_dirt` ticks 15-20 in the 1.21.11 digging oracle traces).
pub const DESTROY_DELAY_TICKS: u8 = 5;
const CORRECT_TOOL_DIVISOR: f32 = 30.0;
const WRONG_TOOL_DIVISOR: f32 = 100.0;
const AIRBORNE_FACTOR: f32 = 0.2;
const HASTE_PER_LEVEL: f32 = 0.2;
const DEFAULT_SUBMERGED_MINING_SPEED: f32 = 0.2;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolKind {
    None,
    Pickaxe,
    Axe,
    Shovel,
    Hoe,
}

/// Lowest tool tier that harvests the block: 0 any, 1 stone, 2 iron, 3 diamond.
pub type Tier = u8;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Hardness {
    pub hardness: f32,
    pub requires_tool: bool,
    pub tool: ToolKind,
    pub tier: Tier,
}

const fn any(hardness: f32) -> Hardness {
    Hardness {
        hardness,
        requires_tool: false,
        tool: ToolKind::None,
        tier: 0,
    }
}

const fn soft(hardness: f32, tool: ToolKind) -> Hardness {
    Hardness {
        hardness,
        requires_tool: false,
        tool,
        tier: 0,
    }
}

const fn needs(hardness: f32, tool: ToolKind, tier: Tier) -> Hardness {
    Hardness {
        hardness,
        requires_tool: true,
        tool,
        tier,
    }
}

const fn pick(hardness: f32) -> Hardness {
    needs(hardness, ToolKind::Pickaxe, 0)
}

pub const UNBREAKABLE: Hardness = any(-1.0);
pub const INSTANT: Hardness = any(0.0);
pub const UNKNOWN: Hardness = any(2.0);

const PLANTS: &[&str] = &[
    "short_grass",
    "tall_grass",
    "fern",
    "large_fern",
    "dead_bush",
    "dandelion",
    "poppy",
    "blue_orchid",
    "allium",
    "azure_bluet",
    "oxeye_daisy",
    "cornflower",
    "lily_of_the_valley",
    "wither_rose",
    "torchflower",
    "sunflower",
    "lilac",
    "rose_bush",
    "peony",
    "pitcher_plant",
    "brown_mushroom",
    "red_mushroom",
    "crimson_fungus",
    "warped_fungus",
    "crimson_roots",
    "warped_roots",
    "nether_sprouts",
    "sugar_cane",
    "wheat",
    "carrots",
    "potatoes",
    "beetroots",
    "melon_stem",
    "pumpkin_stem",
    "sweet_berry_bush",
    "nether_wart",
    "seagrass",
    "tall_seagrass",
    "kelp",
    "kelp_plant",
    "sea_pickle",
    "lily_pad",
    "torch",
    "wall_torch",
    "soul_torch",
    "soul_wall_torch",
    "redstone_torch",
    "redstone_wall_torch",
    "redstone_wire",
    "repeater",
    "comparator",
    "tripwire",
    "tnt",
    "slime_block",
    "honey_block",
    "scaffolding",
    "flower_pot",
    "fire",
    "soul_fire",
    "spore_blossom",
    "pink_petals",
    "small_dripleaf",
    "frogspawn",
];

const UNBREAKABLES: &[&str] = &[
    "air",
    "cave_air",
    "void_air",
    "water",
    "lava",
    "bubble_column",
    "bedrock",
    "barrier",
    "light",
    "end_portal",
    "end_portal_frame",
    "end_gateway",
    "nether_portal",
    "command_block",
    "chain_command_block",
    "repeating_command_block",
    "structure_block",
    "structure_void",
    "jigsaw",
    "moving_piston",
    "reinforced_deepslate",
];

const COLORS: &[&str] = &[
    "white",
    "orange",
    "magenta",
    "light_blue",
    "yellow",
    "lime",
    "pink",
    "gray",
    "light_gray",
    "cyan",
    "purple",
    "blue",
    "brown",
    "green",
    "red",
    "black",
];

fn strip_color(short: &str) -> Option<&str> {
    COLORS
        .iter()
        .find_map(|color| short.strip_prefix(color)?.strip_prefix('_'))
}

fn ore(short: &str) -> Option<Hardness> {
    let (base, hardness) = match short.strip_prefix("deepslate_") {
        Some(base) => (base, 4.5),
        None => (short, 3.0),
    };
    let tier = match base {
        "coal_ore" | "nether_gold_ore" | "nether_quartz_ore" => 0,
        "iron_ore" | "copper_ore" | "lapis_ore" => 1,
        "gold_ore" | "redstone_ore" | "diamond_ore" | "emerald_ore" => 2,
        _ => return None,
    };
    Some(needs(hardness, ToolKind::Pickaxe, tier))
}

fn exact(short: &str) -> Option<Hardness> {
    use ToolKind::{Axe, Hoe, Pickaxe, Shovel};
    Some(match short {
        "stone"
        | "granite"
        | "polished_granite"
        | "diorite"
        | "polished_diorite"
        | "andesite"
        | "polished_andesite"
        | "stone_bricks"
        | "mossy_stone_bricks"
        | "cracked_stone_bricks"
        | "chiseled_stone_bricks"
        | "tuff"
        | "polished_tuff"
        | "tuff_bricks"
        | "chiseled_tuff"
        | "chiseled_tuff_bricks"
        | "dripstone_block"
        | "pointed_dripstone"
        | "blackstone"
        | "polished_blackstone_bricks"
        | "cracked_polished_blackstone_bricks"
        | "chiseled_polished_blackstone"
        | "gilded_blackstone"
        | "prismarine"
        | "prismarine_bricks"
        | "dark_prismarine"
        | "purpur_block"
        | "purpur_pillar"
        | "mud_bricks"
        | "amethyst_block"
        | "budding_amethyst"
        | "infested_stone" => pick(1.5),
        "cobblestone"
        | "mossy_cobblestone"
        | "smooth_stone"
        | "bricks"
        | "nether_bricks"
        | "red_nether_bricks"
        | "cracked_nether_bricks"
        | "chiseled_nether_bricks"
        | "polished_blackstone"
        | "smooth_sandstone"
        | "smooth_red_sandstone"
        | "smooth_quartz" => pick(2.0),
        "deepslate" | "end_stone" | "end_stone_bricks" => pick(3.0),
        "cobbled_deepslate"
        | "polished_deepslate"
        | "deepslate_bricks"
        | "cracked_deepslate_bricks"
        | "deepslate_tiles"
        | "cracked_deepslate_tiles"
        | "chiseled_deepslate" => pick(3.5),
        "calcite" => pick(0.75),
        "sandstone"
        | "cut_sandstone"
        | "chiseled_sandstone"
        | "red_sandstone"
        | "cut_red_sandstone"
        | "chiseled_red_sandstone"
        | "quartz_block"
        | "quartz_pillar"
        | "chiseled_quartz_block"
        | "quartz_bricks" => pick(0.8),
        "basalt" | "polished_basalt" | "smooth_basalt" | "terracotta" => pick(1.25),
        "netherrack" | "crimson_nylium" | "warped_nylium" => pick(0.4),
        "magma_block" => pick(0.5),
        "furnace" | "blast_furnace" | "smoker" | "dispenser" | "dropper" => pick(3.5),
        "coal_block" | "redstone_block" => pick(5.0),
        "iron_block" | "raw_iron_block" | "raw_copper_block" => needs(5.0, Pickaxe, 1),
        "copper_block" | "lapis_block" => needs(3.0, Pickaxe, 1),
        "gold_block" => needs(3.0, Pickaxe, 2),
        "raw_gold_block" | "diamond_block" | "emerald_block" => needs(5.0, Pickaxe, 2),
        "obsidian" | "crying_obsidian" | "netherite_block" | "respawn_anchor" => {
            needs(50.0, Pickaxe, 3)
        }
        "ancient_debris" => needs(30.0, Pickaxe, 3),
        "ice" | "packed_ice" => soft(0.5, Pickaxe),
        "blue_ice" => soft(2.8, Pickaxe),
        "glowstone" | "sea_lantern" | "glass" | "glass_pane" | "tinted_glass" => any(0.3),
        "dirt" | "coarse_dirt" | "podzol" | "rooted_dirt" | "mud" | "sand" | "red_sand"
        | "soul_sand" | "soul_soil" | "suspicious_sand" => soft(0.5, Shovel),
        "grass_block" | "mycelium" | "farmland" | "clay" | "gravel" | "suspicious_gravel" => {
            soft(0.6, Shovel)
        }
        "dirt_path" => soft(0.65, Shovel),
        "snow_block" => needs(0.2, Shovel, 0),
        "snow" => needs(0.1, Shovel, 0),
        "powder_snow" => soft(0.25, Shovel),
        "packed_mud" => soft(1.0, Pickaxe),
        "crafting_table" | "chest" | "trapped_chest" | "barrel" | "cartography_table"
        | "fletching_table" | "smithing_table" | "loom" => soft(2.5, Axe),
        "bookshelf" | "chiseled_bookshelf" | "lectern" => soft(1.5, Axe),
        "pumpkin" | "carved_pumpkin" | "jack_o_lantern" | "melon" => soft(1.0, Axe),
        "ladder" => soft(0.4, Axe),
        "bamboo" | "bamboo_sapling" => soft(1.0, Axe),
        "brown_mushroom_block" | "red_mushroom_block" | "mushroom_stem" => soft(0.2, Axe),
        "vine" | "glow_lichen" => soft(0.2, Axe),
        "cactus" => any(0.4),
        "cobweb" => needs(4.0, ToolKind::None, 0),
        "hay_block" | "target" | "dried_kelp_block" => soft(0.5, Hoe),
        "sponge" | "wet_sponge" => soft(0.6, Hoe),
        "moss_block" | "moss_carpet" => soft(0.1, Hoe),
        "sculk" | "sculk_vein" => soft(0.2, Hoe),
        "nether_wart_block" | "warped_wart_block" | "shroomlight" => soft(1.0, Hoe),
        _ => return None,
    })
}

fn by_family(short: &str) -> Option<Hardness> {
    use ToolKind::{Axe, Hoe, Pickaxe, Shovel};
    if short.ends_with("_leaves") {
        return Some(soft(0.2, Hoe));
    }
    if short.ends_with("_sapling") || short.ends_with("_tulip") || short.ends_with("_propagule") {
        return Some(INSTANT);
    }
    let wood = ["_log", "_wood", "_stem", "_hyphae", "_planks"];
    if wood.iter().any(|suffix| short.ends_with(suffix)) {
        return Some(soft(2.0, Axe));
    }
    // Wiki hardness of the wooden and iron fittings (doors, trapdoors, fences, signs).
    match short {
        "iron_door" | "iron_trapdoor" => return Some(pick(5.0)),
        "stone_button" | "polished_blackstone_button" => return Some(soft(0.5, Pickaxe)),
        "stone_pressure_plate" | "polished_blackstone_pressure_plate" => {
            return Some(pick(0.5));
        }
        _ => {}
    }
    if short.ends_with("_fence") || short.ends_with("_fence_gate") {
        // Nether brick fences are stone; the wooden ones are the others.
        return Some(if short == "nether_brick_fence" {
            pick(2.0)
        } else {
            soft(2.0, Axe)
        });
    }
    if short.ends_with("_door") || short.ends_with("_trapdoor") {
        return Some(soft(3.0, Axe));
    }
    if short.ends_with("_sign") || short.ends_with("_hanging_sign") {
        return Some(soft(1.0, Axe));
    }
    if short.ends_with("_button") || short.ends_with("_pressure_plate") {
        return Some(soft(0.5, Axe));
    }
    if let Some(rest) = strip_color(short) {
        return match rest {
            "wool" => Some(any(0.8)),
            "carpet" => Some(any(0.1)),
            "bed" => Some(any(0.2)),
            "stained_glass" | "stained_glass_pane" => Some(any(0.3)),
            "terracotta" => Some(pick(1.25)),
            "glazed_terracotta" => Some(pick(1.4)),
            "concrete" => Some(pick(1.8)),
            "concrete_powder" => Some(soft(0.5, Shovel)),
            _ => None,
        };
    }
    if short.ends_with("_coral_block") {
        return Some(pick(1.5));
    }
    if short.ends_with("_coral") || short.ends_with("_coral_fan") {
        return Some(INSTANT);
    }
    None
}

fn derived(short: &str) -> Option<Hardness> {
    let base = ["_slab", "_stairs", "_wall"]
        .iter()
        .find_map(|suffix| short.strip_suffix(suffix))?;
    let plural = format!("{base}s");
    let planks = format!("{base}_planks");
    [base, plural.as_str(), planks.as_str()]
        .into_iter()
        .find_map(|name| exact(name).or_else(|| by_family(name)))
}

/// Hand-written hardness for a block by its name without the `minecraft:`
/// prefix. `None` means the table does not know the block.
pub fn hardness(short: &str) -> Option<Hardness> {
    if UNBREAKABLES.contains(&short) {
        return Some(UNBREAKABLE);
    }
    if PLANTS.contains(&short) {
        return Some(INSTANT);
    }
    exact(short)
        .or_else(|| ore(short))
        .or_else(|| by_family(short))
        .or_else(|| derived(short))
}

static REPORTED: Mutex<Option<FxHashSet<Box<str>>>> = Mutex::new(None);

fn report_unknown(name: &str) {
    let Ok(mut reported) = REPORTED.lock() else {
        return;
    };
    if reported
        .get_or_insert_with(FxHashSet::default)
        .insert(name.into())
    {
        log::warn!(
            "no hardness for {name}; digging it uses {}",
            UNKNOWN.hardness
        );
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DigBlock<'a> {
    pub name: &'a str,
    pub protocol_id: Option<i32>,
    pub hardness: Hardness,
}

impl<'a> DigBlock<'a> {
    pub fn new(name: &'a str, protocol_id: Option<i32>) -> Self {
        let short = name.strip_prefix("minecraft:").unwrap_or(name);
        let hardness = hardness(short).unwrap_or_else(|| {
            report_unknown(name);
            UNKNOWN
        });
        Self {
            name,
            protocol_id,
            hardness,
        }
    }

    fn short(&self) -> &str {
        self.name.strip_prefix("minecraft:").unwrap_or(self.name)
    }
}

fn tier_of(tag: &str) -> Option<Tier> {
    Some(match tag {
        "incorrect_for_wooden_tool" | "incorrect_for_gold_tool" => 1,
        "incorrect_for_stone_tool" | "incorrect_for_copper_tool" => 2,
        "incorrect_for_iron_tool" => 3,
        "incorrect_for_diamond_tool" | "incorrect_for_netherite_tool" => u8::MAX,
        _ => return None,
    })
}

/// Tag membership from the hand table, used when the server sent no tags.
fn fallback_in_tag(tag: &str, block: &DigBlock<'_>) -> bool {
    let tag = tag.strip_prefix("minecraft:").unwrap_or(tag);
    let short = block.short();
    let info = block.hardness;
    if let Some(min_tier) = tier_of(tag) {
        return info.tool == ToolKind::Pickaxe && info.tier >= min_tier;
    }
    match tag {
        "mineable/pickaxe" => info.tool == ToolKind::Pickaxe,
        "mineable/axe" => info.tool == ToolKind::Axe,
        "mineable/shovel" => info.tool == ToolKind::Shovel,
        "mineable/hoe" => info.tool == ToolKind::Hoe,
        "needs_stone_tool" => info.tier == 1,
        "needs_iron_tool" => info.tier == 2,
        "needs_diamond_tool" => info.tier == 3,
        "leaves" => short.ends_with("_leaves"),
        "wool" => strip_color(short) == Some("wool"),
        "sword_instantly_mines" => matches!(short, "bamboo" | "bamboo_sapling"),
        "sword_efficient" => {
            short.ends_with("_leaves")
                || matches!(short, "vine" | "glow_lichen" | "pumpkin" | "melon")
                || (info.hardness == 0.0 && PLANTS.contains(&short))
        }
        _ => false,
    }
}

pub fn block_in_set(set: &BlockSet, block: &DigBlock<'_>, tags: Option<&RegistryLookups>) -> bool {
    match set {
        BlockSet::Blocks(names) => names.iter().any(|name| name.as_ref() == block.name),
        BlockSet::Tag(tag) => {
            match (tags.and_then(|tags| tags.block_tag(tag)), block.protocol_id) {
                (Some(ids), Some(id)) => ids.contains(&id),
                (Some(_), None) => false,
                (None, _) => fallback_in_tag(tag, block),
            }
        }
    }
}

pub fn tool_speed(
    tool: Option<&Tool>,
    block: &DigBlock<'_>,
    tags: Option<&RegistryLookups>,
) -> f32 {
    let Some(tool) = tool else {
        return 1.0;
    };
    tool.rules
        .iter()
        .filter(|rule| rule.speed.is_some())
        .find(|rule| block_in_set(&rule.blocks, block, tags))
        .and_then(|rule| rule.speed)
        .unwrap_or(tool.default_mining_speed)
}

pub fn tool_is_correct(
    tool: Option<&Tool>,
    block: &DigBlock<'_>,
    tags: Option<&RegistryLookups>,
) -> bool {
    tool.and_then(|tool| {
        tool.rules
            .iter()
            .filter(|rule| rule.correct_for_drops.is_some())
            .find(|rule| block_in_set(&rule.blocks, block, tags))
            .and_then(|rule| rule.correct_for_drops)
    })
    .unwrap_or(false)
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DigState {
    pub block_break_speed: f32,
    pub mining_efficiency: f32,
    pub submerged_mining_speed: f32,
    /// Effect levels (amplifier + 1), 0 when the effect is absent.
    pub haste: u8,
    pub mining_fatigue: u8,
    pub eye_in_water: bool,
    pub on_ground: bool,
}

impl Default for DigState {
    fn default() -> Self {
        Self {
            block_break_speed: 1.0,
            mining_efficiency: 0.0,
            submerged_mining_speed: DEFAULT_SUBMERGED_MINING_SPEED,
            haste: 0,
            mining_fatigue: 0,
            eye_in_water: false,
            on_ground: true,
        }
    }
}

// The factors are intentionally not plain powers of ten: fatigue I-IV measured
// 0.3, 0.09, 0.0027 and 0.00081 of the unfatigued speed in the 1.21.11
// `fatigue*_wood_pick` oracle traces.
fn fatigue_factor(level: u8) -> f32 {
    match level {
        1 => 0.3,
        2 => 0.09,
        3 => 0.0027,
        _ => 0.00081,
    }
}

/// Progress added per tick while digging `block`; 1.0 or more breaks it.
pub fn destroy_progress(
    tool: Option<&Tool>,
    block: &DigBlock<'_>,
    tags: Option<&RegistryLookups>,
    state: &DigState,
) -> f32 {
    let hardness = block.hardness.hardness;
    if hardness < 0.0 {
        return 0.0;
    }
    let mut speed = tool_speed(tool, block, tags);
    if speed > 1.0 {
        speed += state.mining_efficiency;
    }
    if state.haste > 0 {
        speed *= 1.0 + f32::from(state.haste) * HASTE_PER_LEVEL;
    }
    if state.mining_fatigue > 0 {
        speed *= fatigue_factor(state.mining_fatigue);
    }
    speed *= state.block_break_speed;
    // Water and air penalties multiply the speed before the hardness division. That
    // operation order is significant at f32 precision (`water_wood_shovel` tick 0).
    if state.eye_in_water {
        speed *= state.submerged_mining_speed;
    }
    if !state.on_ground {
        speed *= AIRBORNE_FACTOR;
    }
    let harvests = !block.hardness.requires_tool || tool_is_correct(tool, block, tags);
    let divisor = if harvests {
        CORRECT_TOOL_DIVISOR
    } else {
        WRONG_TOOL_DIVISOR
    };
    if hardness == 0.0 {
        return if speed > 0.0 { f32::INFINITY } else { 0.0 };
    }
    let progress = speed / hardness / divisor;
    if progress.is_nan() { 0.0 } else { progress }
}

impl WorldCollider<'_> {
    pub fn dig_block(&self, state: BlockState) -> Option<DigBlock<'_>> {
        Some(DigBlock::new(
            self.registry.block_name(state)?,
            self.registry.block_protocol_id(state),
        ))
    }
}

#[cfg(test)]
mod tests {
    use mako_world_v774::ToolRule;

    use super::*;

    fn rule(tag: &str, speed: Option<f32>, correct: Option<bool>) -> ToolRule {
        ToolRule {
            blocks: BlockSet::Tag(tag.into()),
            speed,
            correct_for_drops: correct,
        }
    }

    fn pickaxe(incorrect: &str, speed: f32) -> Tool {
        Tool {
            rules: Box::new([
                rule(incorrect, None, Some(false)),
                rule("minecraft:mineable/pickaxe", Some(speed), Some(true)),
            ]),
            default_mining_speed: 1.0,
        }
    }

    fn ticks_to_break(progress: f32) -> u32 {
        let mut total = 0.0f32;
        let mut ticks = 0;
        while total < 1.0 {
            total += progress;
            ticks += 1;
        }
        ticks
    }

    fn progress(tool: Option<&Tool>, name: &str) -> f32 {
        destroy_progress(tool, &DigBlock::new(name, None), None, &DigState::default())
    }

    #[test]
    fn stone_by_hand_is_slow_and_a_wooden_pickaxe_is_fast() {
        let hand = progress(None, "minecraft:stone");
        assert!((hand - 1.0 / 1.5 / 100.0).abs() < 1e-7);
        // 150 ticks on paper; the f32 sum ends just below 1.0 there.
        assert_eq!(ticks_to_break(hand), 151);
        let wooden = pickaxe("minecraft:incorrect_for_wooden_tool", 2.0);
        let with_pickaxe = progress(Some(&wooden), "minecraft:stone");
        assert!((with_pickaxe - 2.0 / 1.5 / 30.0).abs() < 1e-7);
        assert_eq!(ticks_to_break(with_pickaxe), 23);
    }

    #[test]
    fn a_wooden_pickaxe_mines_iron_ore_fast_but_without_drops() {
        let wooden = pickaxe("minecraft:incorrect_for_wooden_tool", 2.0);
        let ore = progress(Some(&wooden), "minecraft:iron_ore");
        assert!((ore - 2.0 / 3.0 / 100.0).abs() < 1e-7);
        let stone = pickaxe("minecraft:incorrect_for_stone_tool", 4.0);
        let ore = progress(Some(&stone), "minecraft:iron_ore");
        assert!((ore - 4.0 / 3.0 / 30.0).abs() < 1e-7);
    }

    #[test]
    fn dirt_by_hand_takes_fifteen_ticks() {
        assert_eq!(ticks_to_break(progress(None, "minecraft:dirt")), 15);
        assert_eq!(ticks_to_break(progress(None, "minecraft:grass_block")), 18);
    }

    #[test]
    fn plants_break_on_the_first_tick() {
        assert!(progress(None, "minecraft:short_grass") >= 1.0);
        assert!(progress(None, "minecraft:poppy") >= 1.0);
        assert!(progress(None, "minecraft:oak_sapling") >= 1.0);
    }

    #[test]
    fn bedrock_liquids_and_air_never_break() {
        for name in ["minecraft:bedrock", "minecraft:water", "minecraft:air"] {
            assert_eq!(progress(None, name), 0.0, "{name}");
        }
        let netherite = pickaxe("minecraft:incorrect_for_netherite_tool", 9.0);
        assert_eq!(progress(Some(&netherite), "minecraft:bedrock"), 0.0);
    }

    #[test]
    fn airborne_water_haste_fatigue_and_attributes_scale_the_speed() {
        let dirt = DigBlock::new("minecraft:dirt", None);
        let base = destroy_progress(None, &dirt, None, &DigState::default());
        let airborne = DigState {
            on_ground: false,
            ..DigState::default()
        };
        assert!((destroy_progress(None, &dirt, None, &airborne) - base * 0.2).abs() < 1e-7);
        let wet = DigState {
            eye_in_water: true,
            ..DigState::default()
        };
        assert!((destroy_progress(None, &dirt, None, &wet) - base * 0.2).abs() < 1e-7);
        let aqua = DigState {
            eye_in_water: true,
            submerged_mining_speed: 1.0,
            ..DigState::default()
        };
        assert!((destroy_progress(None, &dirt, None, &aqua) - base).abs() < 1e-7);
        let haste = DigState {
            haste: 2,
            ..DigState::default()
        };
        assert!((destroy_progress(None, &dirt, None, &haste) - base * 1.4).abs() < 1e-7);
        let fatigue = DigState {
            mining_fatigue: 1,
            ..DigState::default()
        };
        assert!((destroy_progress(None, &dirt, None, &fatigue) - base * 0.3).abs() < 1e-7);
        let slow = DigState {
            block_break_speed: 0.5,
            ..DigState::default()
        };
        assert!((destroy_progress(None, &dirt, None, &slow) - base * 0.5).abs() < 1e-7);
    }

    #[test]
    fn efficiency_only_adds_to_a_fitting_tool() {
        let wooden = pickaxe("minecraft:incorrect_for_wooden_tool", 2.0);
        let efficient = DigState {
            mining_efficiency: 2.0,
            ..DigState::default()
        };
        let stone = DigBlock::new("minecraft:stone", None);
        let fast = destroy_progress(Some(&wooden), &stone, None, &efficient);
        assert!((fast - 4.0 / 1.5 / 30.0).abs() < 1e-7);
        let dirt = DigBlock::new("minecraft:dirt", None);
        let plain = destroy_progress(Some(&wooden), &dirt, None, &efficient);
        assert!((plain - 1.0 / 0.5 / 30.0).abs() < 1e-7);
    }

    #[test]
    fn server_tags_win_over_the_hand_table() {
        use mako_protocol::v774::configuration::{RegistryTags, TagSet};
        let tags = RegistryLookups::from_registries(
            &[],
            &[RegistryTags {
                registry: "minecraft:block".into(),
                tags: vec![TagSet {
                    name: "minecraft:mineable/pickaxe".into(),
                    entries: vec![7],
                }],
            }],
        )
        .unwrap();
        let wooden = pickaxe("minecraft:incorrect_for_wooden_tool", 2.0);
        let listed = DigBlock::new("minecraft:dirt", Some(7));
        assert_eq!(tool_speed(Some(&wooden), &listed, Some(&tags)), 2.0);
        let stone = DigBlock::new("minecraft:stone", Some(1));
        assert_eq!(tool_speed(Some(&wooden), &stone, Some(&tags)), 1.0);
        assert_eq!(tool_speed(Some(&wooden), &stone, None), 2.0);
    }

    #[test]
    fn named_blocks_and_families_resolve() {
        assert_eq!(
            hardness("deepslate_diamond_ore").map(|h| h.hardness),
            Some(4.5)
        );
        assert_eq!(hardness("oak_log").map(|h| h.tool), Some(ToolKind::Axe));
        assert_eq!(hardness("red_wool").map(|h| h.hardness), Some(0.8));
        assert_eq!(hardness("cobblestone_slab").map(|h| h.hardness), Some(2.0));
        assert_eq!(
            hardness("stone_brick_stairs").map(|h| h.hardness),
            Some(1.5)
        );
        assert_eq!(hardness("oak_stairs").map(|h| h.tool), Some(ToolKind::Axe));
        assert_eq!(hardness("obsidian").map(|h| h.tier), Some(3));
        assert_eq!(hardness("oak_trapdoor").map(|h| h.hardness), Some(3.0));
        assert_eq!(hardness("spruce_door").map(|h| h.hardness), Some(3.0));
        assert_eq!(hardness("oak_fence_gate").map(|h| h.hardness), Some(2.0));
        assert_eq!(hardness("iron_trapdoor").map(|h| h.hardness), Some(5.0));
        assert_eq!(hardness("oak_wall_sign").map(|h| h.hardness), Some(1.0));
        assert_eq!(hardness("mystery_block"), None);
        assert_eq!(
            DigBlock::new("minecraft:mystery_block", None).hardness,
            UNKNOWN
        );
    }
}
