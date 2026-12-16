use mako_physics::Player;
use mako_world::{Effects, ItemStack};

use crate::survival::melee_damage;

const SHARPNESS: i16 = 16;
const SHARPNESS_PER_LEVEL: f32 = 1.25;
const CRITICAL_SCALE: f32 = 1.5;
const FIST: f32 = 1.0;
const ARROW_SCALE: f64 = 2.0;
pub const SWORD_WEAR: i16 = 1;
pub const TOOL_WEAR: i16 = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Class {
    Sword,
    Axe,
    Pickaxe,
    Shovel,
    Hoe,
}

fn class_of(item: u16) -> Option<(Class, f32)> {
    let (class, tier) = match item {
        268 => (Class::Sword, 0.0),
        272 => (Class::Sword, 1.0),
        267 => (Class::Sword, 2.0),
        276 => (Class::Sword, 3.0),
        283 => (Class::Sword, 0.0),
        271 => (Class::Axe, 0.0),
        275 => (Class::Axe, 1.0),
        258 => (Class::Axe, 2.0),
        279 => (Class::Axe, 3.0),
        286 => (Class::Axe, 0.0),
        270 => (Class::Pickaxe, 0.0),
        274 => (Class::Pickaxe, 1.0),
        257 => (Class::Pickaxe, 2.0),
        278 => (Class::Pickaxe, 3.0),
        285 => (Class::Pickaxe, 0.0),
        269 => (Class::Shovel, 0.0),
        273 => (Class::Shovel, 1.0),
        256 => (Class::Shovel, 2.0),
        277 => (Class::Shovel, 3.0),
        284 => (Class::Shovel, 0.0),
        290..=294 => (Class::Hoe, 0.0),
        _ => return None,
    };
    Some((class, tier))
}

fn weapon_base(held: Option<&ItemStack>) -> f32 {
    let Some((class, tier)) = held.and_then(|stack| class_of(stack.item)) else {
        return FIST;
    };
    match class {
        Class::Sword => 4.0 + tier,
        Class::Axe => 3.0 + tier,
        Class::Pickaxe => 2.0 + tier,
        Class::Shovel => 1.0 + tier,
        Class::Hoe => FIST,
    }
}

fn sharpness_bonus(held: Option<&ItemStack>) -> f32 {
    let Some(stack) = held.filter(|stack| class_of(stack.item).is_some()) else {
        return 0.0;
    };
    let sharp = stack
        .enchantments
        .iter()
        .filter(|e| e.id == SHARPNESS)
        .map(|e| f32::from(e.level))
        .fold(0.0, f32::max);
    sharp * SHARPNESS_PER_LEVEL
}

pub fn attack_wear(held: Option<&ItemStack>) -> i16 {
    match held.and_then(|stack| class_of(stack.item)) {
        Some((Class::Sword, _)) => SWORD_WEAR,
        Some(_) => TOOL_WEAR,
        None => 0,
    }
}

pub fn is_critical(player: &Player) -> bool {
    player.fall_distance > 0.0 && !player.on_ground && !player.in_water
}

pub fn player_damage(held: Option<&ItemStack>, critical: bool, effects: &Effects) -> f32 {
    let damage = melee_damage(weapon_base(held), effects) + sharpness_bonus(held);
    if critical {
        damage * CRITICAL_SCALE
    } else {
        damage
    }
}

pub fn arrow_damage(speed: f64) -> f32 {
    (speed * ARROW_SCALE).ceil() as f32
}

#[cfg(test)]
mod tests {
    use mako_world::Enchantment;

    use super::*;

    fn weapon_damage(held: Option<&ItemStack>) -> f32 {
        weapon_base(held) + sharpness_bonus(held)
    }

    fn held(item: u16) -> ItemStack {
        ItemStack::new(item, 1, 0)
    }

    #[test]
    fn weapons_follow_the_one_eight_damage_table() {
        assert_eq!(weapon_damage(None), 1.0);
        assert_eq!(weapon_damage(Some(&held(268))), 4.0);
        assert_eq!(weapon_damage(Some(&held(272))), 5.0);
        assert_eq!(weapon_damage(Some(&held(267))), 6.0);
        assert_eq!(weapon_damage(Some(&held(276))), 7.0);
        assert_eq!(weapon_damage(Some(&held(279))), 6.0);
        assert_eq!(weapon_damage(Some(&held(278))), 5.0);
        assert_eq!(weapon_damage(Some(&held(277))), 4.0);
        assert_eq!(weapon_damage(Some(&held(293))), 1.0);
        assert_eq!(weapon_damage(Some(&held(4))), 1.0);
    }

    #[test]
    fn sharpness_adds_one_and_a_quarter_per_level() {
        let mut sword = held(276);
        sword.enchantments.push(Enchantment { id: 16, level: 3 });
        assert_eq!(weapon_damage(Some(&sword)), 10.75);
    }

    #[test]
    fn a_critical_hit_is_half_again_as_strong() {
        let none = Effects::default();
        assert_eq!(player_damage(Some(&held(276)), true, &none), 10.5);
        assert_eq!(player_damage(Some(&held(276)), false, &none), 7.0);
    }

    #[test]
    fn strength_and_weakness_change_the_weapon_but_not_sharpness() {
        let mut strong = Effects::default();
        strong.apply(mako_world::Effect {
            id: 5,
            amplifier: 0,
            duration: 100,
        });
        let mut sword = held(276);
        sword.enchantments.push(Enchantment { id: 16, level: 2 });
        let damage = player_damage(Some(&sword), false, &strong);
        assert!((damage - (7.0 * 2.3 + 2.5)).abs() < 1e-5, "{damage}");
        let mut weak = Effects::default();
        weak.apply(mako_world::Effect {
            id: 18,
            amplifier: 0,
            duration: 100,
        });
        assert_eq!(player_damage(None, false, &weak), 0.5);
    }

    #[test]
    fn only_a_falling_player_scores_a_critical() {
        let mut player = Player::new(0.0, 70.0, 0.0, 0.0, 0.0);
        assert!(!is_critical(&player));
        player.fall_distance = 0.5;
        assert!(is_critical(&player));
        player.on_ground = true;
        assert!(!is_critical(&player));
        player.on_ground = false;
        player.in_water = true;
        assert!(!is_critical(&player));
    }

    #[test]
    fn swords_wear_less_than_tools_and_other_items_none() {
        assert_eq!(attack_wear(Some(&held(276))), 1);
        assert_eq!(attack_wear(Some(&held(278))), 2);
        assert_eq!(attack_wear(Some(&held(4))), 0);
        assert_eq!(attack_wear(None), 0);
    }

    #[test]
    fn a_full_speed_arrow_does_four_damage() {
        assert_eq!(arrow_damage(1.6), 4.0);
        assert_eq!(arrow_damage(0.9), 2.0);
    }
}
