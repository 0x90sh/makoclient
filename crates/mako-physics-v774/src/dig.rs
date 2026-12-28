//! Survival block breaking speed. The formula follows the Minecraft Wiki
//! "Breaking" page. Tool speeds come from the `minecraft:tool` item component
//! and block tags. Hardness is not in the data reports, see `dig_table`.

use std::sync::{LazyLock, Mutex};

use mako_world_v774::{BlockSet, BlockState, RegistryLookups, Tool};
use rustc_hash::{FxHashMap, FxHashSet};

use crate::collision::WorldCollider;
use crate::dig_table::BLOCKS;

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

pub(crate) const fn any(hardness: f32) -> Hardness {
    Hardness {
        hardness,
        requires_tool: false,
        tool: ToolKind::None,
        tier: 0,
    }
}

pub(crate) const fn soft(hardness: f32, tool: ToolKind) -> Hardness {
    Hardness {
        hardness,
        requires_tool: false,
        tool,
        tier: 0,
    }
}

pub(crate) const fn needs(hardness: f32, tool: ToolKind, tier: Tier) -> Hardness {
    Hardness {
        hardness,
        requires_tool: true,
        tool,
        tier,
    }
}

pub(crate) const fn pick(hardness: f32) -> Hardness {
    needs(hardness, ToolKind::Pickaxe, 0)
}

pub const UNBREAKABLE: Hardness = any(-1.0);
pub const INSTANT: Hardness = any(0.0);
pub const UNKNOWN: Hardness = any(2.0);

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

/// The hardness of a block by its name without the `minecraft:` prefix. `None` means the table does
/// not know the block.
pub fn hardness(short: &str) -> Option<Hardness> {
    static TABLE: LazyLock<FxHashMap<&str, Hardness>> = LazyLock::new(|| {
        BLOCKS
            .iter()
            .flat_map(|&(hardness, names)| {
                names.split_whitespace().map(move |name| (name, hardness))
            })
            .collect()
    });
    TABLE.get(short).copied()
}

static REPORTED: Mutex<Option<FxHashSet<Box<str>>>> = Mutex::new(None);

/// Says once for each name that the table does not know it; `true` if it was new.
fn report_unknown(name: &str) -> bool {
    let Ok(mut reported) = REPORTED.lock() else {
        return false;
    };
    let new = reported
        .get_or_insert_with(FxHashSet::default)
        .insert(name.into());
    if new {
        log::warn!(
            "no hardness for {name}; digging it uses {}",
            UNKNOWN.hardness
        );
    }
    new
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

/// Tag membership from the table, used when the server sent no tags.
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
                || matches!(
                    short,
                    "big_dripleaf"
                        | "big_dripleaf_stem"
                        | "carved_pumpkin"
                        | "chorus_flower"
                        | "chorus_plant"
                        | "cocoa"
                        | "glow_lichen"
                        | "jack_o_lantern"
                        | "melon"
                        | "pumpkin"
                        | "vine"
                )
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
    pub haste: u16,
    pub mining_fatigue: u16,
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
fn fatigue_factor(level: u16) -> f32 {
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

    #[test]
    fn a_block_of_a_later_version_is_reported_once() {
        assert!(report_unknown("minecraft:block_of_a_later_version"));
        assert!(!report_unknown("minecraft:block_of_a_later_version"));
    }

    #[test]
    fn no_block_is_in_the_table_twice() {
        let mut names: Vec<_> = BLOCKS
            .iter()
            .flat_map(|(_, names)| names.split_whitespace())
            .collect();
        let count = names.len();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), count);
    }

    #[test]
    fn slabs_and_stairs_have_a_hardness_of_their_own() {
        for (name, expected) in [
            ("lectern", soft(2.5, ToolKind::Axe)),
            ("quartz_block", pick(0.8)),
            ("quartz_slab", pick(2.0)),
            ("quartz_stairs", pick(0.8)),
            ("sandstone_slab", pick(2.0)),
            ("stone_brick_slab", pick(2.0)),
            ("cut_copper_stairs", needs(3.0, ToolKind::Pickaxe, 1)),
            ("infested_stone", soft(0.75, ToolKind::Pickaxe)),
            ("ender_chest", soft(22.5, ToolKind::Pickaxe)),
            ("iron_door", soft(5.0, ToolKind::Pickaxe)),
        ] {
            assert_eq!(hardness(name), Some(expected), "{name}");
        }
    }
}
