//! The sound group of every block: which `block.<group>.<kind>` events it
//! plays and at what volume and pitch, from the public block registry data.

use crate::BlockState;
use crate::block_sounds_data::{BLOCKS, GROUPS};
use crate::registry::BlockRegistry;

const STEP_VOLUME: f32 = 0.15;
const MUFFLED_VOLUME: f32 = 0.05;
const MUFFLED_PITCH: f32 = 0.8;
const BREAK_PITCH: f32 = 0.8;
const PLACE_PITCH: f32 = 0.8;
const HIT_PITCH: f32 = 0.5;
const FALL_VOLUME: f32 = 0.5;
const FALL_PITCH: f32 = 0.75;
const POT: &str = "decorated_pot";
const POT_CRACKED: &str = "decorated_pot_cracked";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Break,
    Step,
    Muffled,
    Place,
    Hit,
    Fall,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BlockSound {
    pub event: &'static str,
    pub volume: f32,
    pub pitch: f32,
}

#[derive(Debug)]
pub struct SoundGroup {
    pub name: &'static str,
    pub volume: f32,
    pub pitch: f32,
    pub events: [&'static str; 5],
}

impl SoundGroup {
    /// The sound this group plays for `role`, `None` when the group has no
    /// event for it.
    pub fn sound(&self, role: Role) -> Option<BlockSound> {
        let slot = match role {
            Role::Break => 0,
            Role::Step | Role::Muffled => 1,
            Role::Place => 2,
            Role::Hit => 3,
            Role::Fall => 4,
        };
        let event = self.events[slot];
        if event.is_empty() {
            return None;
        }
        let (volume, pitch) = match role {
            Role::Break => ((self.volume + 1.0) / 2.0, self.pitch * BREAK_PITCH),
            Role::Place => ((self.volume + 1.0) / 2.0, self.pitch * PLACE_PITCH),
            Role::Hit => ((self.volume + 1.0) / 8.0, self.pitch * HIT_PITCH),
            Role::Step => (self.volume * STEP_VOLUME, self.pitch),
            Role::Muffled => (self.volume * MUFFLED_VOLUME, self.pitch * MUFFLED_PITCH),
            Role::Fall => (self.volume * FALL_VOLUME, self.pitch * FALL_PITCH),
        };
        Some(BlockSound {
            event,
            volume,
            pitch,
        })
    }
}

/// The group of the block called `short_name` (no namespace).
pub fn group_of_name(short_name: &str) -> Option<&'static SoundGroup> {
    let at = BLOCKS
        .binary_search_by(|(name, _)| (*name).cmp(short_name))
        .ok()?;
    GROUPS.get(usize::from(BLOCKS[at].1))
}

fn group_named(name: &str) -> Option<&'static SoundGroup> {
    GROUPS.iter().find(|group| group.name == name)
}

/// The group of a block state; a cracked decorated pot has its own.
pub fn group_of_state(registry: &BlockRegistry, state: BlockState) -> Option<&'static SoundGroup> {
    let name = registry.short_name(state)?;
    if name == POT
        && registry.state(state).is_some_and(|info| {
            info.properties
                .iter()
                .any(|(key, value)| &**key == "cracked" && &**value == "true")
        })
    {
        return group_named(POT_CRACKED);
    }
    group_of_name(name)
}

/// The event of a click on a door, trapdoor, fence gate or button (`part`), which was `open`
/// before it. Plain wood has no name of its own in the events of gates.
pub fn use_event(block: &str, part: &str, open: bool) -> String {
    let wood = if matches!(block, "stone_button" | "polished_blackstone_button") {
        "stone_"
    } else if block.starts_with("cherry_") {
        "cherry_wood_"
    } else if block.starts_with("bamboo_") {
        "bamboo_wood_"
    } else if block.starts_with("crimson_") || block.starts_with("warped_") {
        "nether_wood_"
    } else if block.contains("copper_") {
        "copper_"
    } else if part == "fence_gate" {
        ""
    } else {
        "wooden_"
    };
    let action = match (part, open) {
        ("button", _) => "click_on",
        (_, true) => "close",
        (_, false) => "open",
    };
    format!("block.{wood}{part}.{action}")
}

const INSIDE_STEP: [&str; 8] = [
    "powder_snow",
    "sculk_vein",
    "glow_lichen",
    "lily_pad",
    "small_amethyst_bud",
    "pink_petals",
    "wildflowers",
    "leaf_litter",
];

const COMBINATION_STEP: [&str; 7] = [
    "snow",
    "nether_sprouts",
    "warped_roots",
    "crimson_roots",
    "resin_clump",
    "moss_carpet",
    "pale_moss_carpet",
];

fn is_inside_step(name: &str) -> bool {
    INSIDE_STEP.contains(&name)
}

fn is_combination_step(name: &str) -> bool {
    name.ends_with("_carpet") || COMBINATION_STEP.contains(&name)
}

/// Blocks that make a crystal chime when walked on.
pub fn is_crystal(name: &str) -> bool {
    matches!(name, "amethyst_block" | "budding_amethyst")
}

/// What a step plays: one or two sounds.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct StepSounds {
    pub sounds: [Option<BlockSound>; 2],
}

/// The step sounds for standing on `lower` with `upper` (the block above it)
/// at the feet. A carpet-like block on top is heard with a muffled step of
/// what lies under it; a block that only has its own sound replaces it.
pub fn step_sounds(
    lower: Option<(&str, &SoundGroup)>,
    upper: Option<(&str, &SoundGroup)>,
) -> StepSounds {
    if let Some((name, group)) = upper {
        if is_inside_step(name) {
            return StepSounds {
                sounds: [group.sound(Role::Step), None],
            };
        }
        if is_combination_step(name) {
            return StepSounds {
                sounds: [
                    group.sound(Role::Step),
                    lower.and_then(|(_, group)| group.sound(Role::Muffled)),
                ],
            };
        }
    }
    StepSounds {
        sounds: [lower.and_then(|(_, group)| group.sound(Role::Step)), None],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn registry() -> BlockRegistry {
        BlockRegistry::from_blocks_report(
            br#"{
            "minecraft:stone": {"states": [{"id": 1, "default": true}]},
            "minecraft:decorated_pot": {"states": [
                {"id": 2, "default": true, "properties": {"cracked": "false"}},
                {"id": 3, "properties": {"cracked": "true"}}
            ]}
        }"#,
        )
        .unwrap()
    }

    fn group(name: &str) -> (&str, &'static SoundGroup) {
        (name, group_of_name(name).unwrap())
    }

    #[test]
    fn every_group_index_resolves_and_the_names_are_sorted() {
        assert!(BLOCKS.windows(2).all(|pair| pair[0].0 < pair[1].0));
        assert!(
            BLOCKS
                .iter()
                .all(|(_, index)| usize::from(*index) < GROUPS.len())
        );
    }

    #[test]
    fn blocks_map_to_their_groups() {
        for (block, want) in [
            ("stone", "stone"),
            ("oak_planks", "wood"),
            ("cherry_planks", "cherry_wood"),
            ("deepslate_brick_stairs", "deepslate_bricks"),
            ("amethyst_block", "amethyst"),
            ("twisting_vines", "weeping_vines"),
            ("water", "empty"),
            ("wheat", "crop"),
        ] {
            assert_eq!(group_of_name(block).unwrap().name, want, "{block}");
        }
        assert!(group_of_name("not_a_block").is_none());
    }

    #[test]
    fn a_cracked_pot_uses_the_cracked_group() {
        let registry = registry();
        assert_eq!(group_of_state(&registry, 2).unwrap().name, "decorated_pot");
        assert_eq!(
            group_of_state(&registry, 3).unwrap().name,
            "decorated_pot_cracked"
        );
        assert_eq!(group_of_state(&registry, 1).unwrap().name, "stone");
        assert!(group_of_state(&registry, 99).is_none());
    }

    #[test]
    fn group_volume_and_pitch_scale_every_role() {
        let stone = group_of_name("stone").unwrap();
        let sound = |role| stone.sound(role).unwrap();
        assert_eq!(sound(Role::Step).event, "block.stone.step");
        assert_eq!(sound(Role::Step).volume, 0.15);
        assert_eq!(sound(Role::Break).volume, 1.0);
        assert_eq!(sound(Role::Break).pitch, 0.8);
        assert_eq!(sound(Role::Place).event, "block.stone.place");
        assert_eq!(sound(Role::Hit).volume, 0.25);
        assert_eq!(sound(Role::Hit).pitch, 0.5);
        assert_eq!(sound(Role::Fall).volume, 0.5);
        assert_eq!(sound(Role::Fall).pitch, 0.75);
        assert_eq!(sound(Role::Muffled).volume, 0.05);
        assert_eq!(sound(Role::Muffled).pitch, 0.8);
        let anvil = group_of_name("anvil").unwrap();
        assert!((anvil.sound(Role::Step).unwrap().volume - 0.045).abs() < 1e-6);
        assert!((anvil.sound(Role::Break).unwrap().volume - 0.65).abs() < 1e-6);
        let metal = group_of_name("rail").unwrap().sound(Role::Break);
        assert!((metal.unwrap().pitch - 1.2).abs() < 1e-6);
    }

    #[test]
    fn groups_with_other_event_names_and_silent_ones() {
        let lichen = group_of_name("glow_lichen").unwrap();
        assert_eq!(lichen.sound(Role::Step).unwrap().event, "block.vine.step");
        assert_eq!(
            lichen.sound(Role::Break).unwrap().event,
            "block.grass.break"
        );
        let crop = group_of_name("wheat").unwrap();
        assert_eq!(crop.sound(Role::Place).unwrap().event, "item.crop.plant");
        assert_eq!(crop.sound(Role::Step).unwrap().event, "block.grass.step");
        let empty = group_of_name("water").unwrap();
        assert!(empty.sound(Role::Step).is_none());
        assert!(empty.sound(Role::Break).is_none());
        let flower = group_of_name("cactus_flower").unwrap();
        assert!(flower.sound(Role::Step).is_none());
        assert!(flower.sound(Role::Break).is_some());
    }

    #[test]
    fn a_plain_block_plays_one_step() {
        let steps = step_sounds(Some(group("stone")), Some(group("air")));
        assert_eq!(steps.sounds[0].unwrap().event, "block.stone.step");
        assert!(steps.sounds[1].is_none());
        assert!(step_sounds(None, None).sounds.iter().all(Option::is_none));
    }

    #[test]
    fn a_carpet_on_wood_plays_wool_and_a_muffled_wood_step() {
        let steps = step_sounds(Some(group("oak_planks")), Some(group("white_carpet")));
        let top = steps.sounds[0].unwrap();
        let under = steps.sounds[1].unwrap();
        assert_eq!(top.event, "block.wool.step");
        assert_eq!(top.volume, 0.15);
        assert_eq!(under.event, "block.wood.step");
        assert_eq!(under.volume, 0.05);
        assert_eq!(under.pitch, 0.8);
        let snow = step_sounds(Some(group("stone")), Some(group("snow")));
        assert_eq!(snow.sounds[0].unwrap().event, "block.snow.step");
        assert_eq!(snow.sounds[1].unwrap().event, "block.stone.step");
    }

    #[test]
    fn an_inside_block_replaces_the_step_of_what_it_sits_on() {
        let steps = step_sounds(Some(group("grass_block")), Some(group("leaf_litter")));
        assert_eq!(steps.sounds[0].unwrap().event, "block.leaf_litter.step");
        assert!(steps.sounds[1].is_none());
        let petals = step_sounds(Some(group("stone")), Some(group("wildflowers")));
        assert_eq!(petals.sounds[0].unwrap().event, "block.pink_petals.step");
    }

    #[test]
    fn crystal_blocks_are_the_amethyst_blocks() {
        assert!(is_crystal("amethyst_block"));
        assert!(is_crystal("budding_amethyst"));
        assert!(!is_crystal("amethyst_cluster"));
    }
}
