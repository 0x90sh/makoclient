use mako_world_v774::AttributeInstance;
use rustc_hash::FxHashMap;

/// The lowest and highest value of an attribute the player's physics uses (minecraft.wiki,
/// Attribute). The server sends base values and modifiers, so the total can be anything.
const RANGES: &[(&str, f64, f64)] = &[
    ("movement_speed", 0.0, 1024.0),
    ("gravity", -1.0, 1.0),
    ("jump_strength", 0.0, 32.0),
    ("step_height", 0.0, 10.0),
    ("sneaking_speed", 0.0, 1.0),
    ("water_movement_efficiency", 0.0, 1.0),
    ("movement_efficiency", 0.0, 1.0),
    ("entity_interaction_range", 0.0, 64.0),
    ("block_interaction_range", 0.0, 64.0),
    ("scale", 0.0625, 16.0),
];

/// `value` inside the range of the attribute `name` (with or without `minecraft:`); `None` when
/// it is not a number.
pub fn in_range(name: &str, value: f64) -> Option<f64> {
    let short = name.strip_prefix("minecraft:").unwrap_or(name);
    if value.is_nan() {
        return None;
    }
    Some(
        RANGES
            .iter()
            .find(|(known, ..)| *known == short)
            .map_or(value, |&(_, low, high)| value.clamp(low, high)),
    )
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlayerAttributes {
    pub movement_speed: f64,
    pub gravity: f64,
    pub jump_strength: f64,
    pub step_height: f64,
    pub sneaking_speed: f64,
    pub water_movement_efficiency: f64,
    pub movement_efficiency: f64,
    pub attack_damage: f64,
    pub attack_speed: f64,
    pub attack_knockback: f64,
    pub sweeping_damage_ratio: f64,
    pub entity_interaction_range: f64,
    pub block_interaction_range: f64,
    pub safe_fall_distance: f64,
    pub fall_damage_multiplier: f64,
    pub scale: f64,
}

impl Default for PlayerAttributes {
    fn default() -> Self {
        Self {
            movement_speed: 0.100_000_001_490_116_12,
            gravity: 0.08,
            jump_strength: 0.42,
            step_height: 0.6,
            sneaking_speed: 0.3,
            water_movement_efficiency: 0.0,
            movement_efficiency: 0.0,
            attack_damage: 1.0,
            attack_speed: 4.0,
            attack_knockback: 0.0,
            sweeping_damage_ratio: 0.0,
            entity_interaction_range: 3.0,
            block_interaction_range: 4.5,
            safe_fall_distance: 3.0,
            fall_damage_multiplier: 1.0,
            scale: 1.0,
        }
    }
}

impl PlayerAttributes {
    pub fn apply_from_map<'a>(
        &mut self,
        attrs: &FxHashMap<i32, AttributeInstance>,
        name_of: impl Fn(i32) -> Option<&'a str>,
    ) {
        for (&id, instance) in attrs {
            let Some(raw_name) = name_of(id) else {
                continue;
            };
            let base = raw_name.strip_prefix("minecraft:").unwrap_or(raw_name);
            let stripped = base
                .strip_prefix("generic.")
                .or_else(|| base.strip_prefix("player."))
                .unwrap_or(base);
            let Some(value) = in_range(stripped, instance.value()) else {
                continue;
            };
            match stripped {
                "movement_speed" => self.movement_speed = value,
                "gravity" => self.gravity = value,
                "jump_strength" => self.jump_strength = value,
                "step_height" => self.step_height = value,
                "sneaking_speed" => self.sneaking_speed = value,
                "water_movement_efficiency" => self.water_movement_efficiency = value,
                "movement_efficiency" => self.movement_efficiency = value,
                "attack_damage" => self.attack_damage = value,
                "attack_speed" => self.attack_speed = value,
                "attack_knockback" => self.attack_knockback = value,
                "sweeping_damage_ratio" => self.sweeping_damage_ratio = value,
                "entity_interaction_range" => self.entity_interaction_range = value,
                "block_interaction_range" => self.block_interaction_range = value,
                "safe_fall_distance" => self.safe_fall_distance = value,
                "fall_damage_multiplier" => self.fall_damage_multiplier = value,
                "scale" => self.scale = value,
                _ => {}
            }
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PlayerEffects {
    pub speed: u8,
    pub slowness: u8,
    pub jump_boost: u8,
    pub levitation: u8,
    pub slow_falling: u8,
    pub dolphins_grace: u8,
    pub blindness: u8,
    pub darkness: u8,
    pub strength: u8,
    pub weakness: u8,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Abilities {
    pub invulnerable: bool,
    pub flying: bool,
    pub may_fly: bool,
    pub instabuild: bool,
    pub flying_speed: f32,
    pub walking_speed: f32,
}

impl Default for Abilities {
    fn default() -> Self {
        Self {
            invulnerable: false,
            flying: false,
            may_fly: false,
            instabuild: false,
            flying_speed: 0.05,
            walking_speed: 0.1,
        }
    }
}
