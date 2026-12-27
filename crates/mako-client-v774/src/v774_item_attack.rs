//! What a click of the attack key does with the held 1.21.11 item, from the item's default
//! components (the jar's items report) and the slot's component patch: a spear stabs, a weapon may
//! need a charge before it hits at all, and a weapon may have its own reach.

use mako_protocol::v774::slot::{DataComponent, Slot};
use serde_json::{Map, Value};

/// Component ids in a slot's removed list.
const MINIMUM_ATTACK_CHARGE_ID: i32 = 7;
const ATTACK_RANGE_ID: i32 = 30;
const PIERCING_WEAPON_ID: i32 = 38;

/// `minecraft:attack_range`, in blocks from the eye.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AttackRange {
    pub survival: [f32; 2],
    pub creative: [f32; 2],
    /// How much larger than their boxes targets are for the crosshair.
    pub margin: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct HeldAttack {
    /// `minecraft:piercing_weapon`: the click stabs, whatever the crosshair is on.
    pub stabs: bool,
    /// `minecraft:minimum_attack_charge`: below it the click does nothing.
    pub min_charge: f32,
    pub range: Option<AttackRange>,
}

/// The attack of an item from its default components.
pub fn default_attack(components: &Map<String, Value>) -> HeldAttack {
    let number = |value: &Value, key: &str, default: f32| {
        value
            .get(key)
            .and_then(Value::as_f64)
            .map_or(default, |v| v as f32)
    };
    HeldAttack {
        stabs: components.contains_key("minecraft:piercing_weapon"),
        min_charge: components
            .get("minecraft:minimum_attack_charge")
            .and_then(Value::as_f64)
            .map_or(0.0, |charge| charge as f32),
        // The defaults are the wiki's (Data component format, attack_range).
        range: components
            .get("minecraft:attack_range")
            .map(|range| AttackRange {
                survival: [
                    number(range, "min_reach", 0.0),
                    number(range, "max_reach", 3.0),
                ],
                creative: [
                    number(range, "min_creative_reach", 0.0),
                    number(range, "max_creative_reach", 5.0),
                ],
                margin: number(range, "hitbox_margin", 0.3),
            }),
    }
}

/// `base` with the slot's component patch applied.
pub fn patched(mut base: HeldAttack, slot: &Slot) -> HeldAttack {
    for removed in &slot.removed {
        match *removed {
            MINIMUM_ATTACK_CHARGE_ID => base.min_charge = 0.0,
            ATTACK_RANGE_ID => base.range = None,
            PIERCING_WEAPON_ID => base.stabs = false,
            _ => {}
        }
    }
    for component in &slot.added {
        match component {
            DataComponent::MinimumAttackCharge(charge) => base.min_charge = *charge,
            DataComponent::AttackRange(range) => {
                base.range = Some(AttackRange {
                    survival: [range.min_range, range.max_range],
                    creative: [range.min_creative_range, range.max_creative_range],
                    margin: range.hitbox_margin,
                });
            }
            DataComponent::PiercingWeapon(_) => base.stabs = true,
            _ => {}
        }
    }
    base
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_patch_replaces_and_removes_what_the_item_has() {
        let components = json!({
            "minecraft:piercing_weapon": {},
            "minecraft:minimum_attack_charge": 1.0,
            "minecraft:attack_range": {"min_reach": 2.0, "max_reach": 4.5, "hitbox_margin": 0.125}
        });
        let spear = default_attack(components.as_object().unwrap());
        assert!(spear.stabs);
        assert_eq!(spear.min_charge, 1.0);
        assert_eq!(spear.range.unwrap().survival, [2.0, 4.5]);
        let slot = Slot {
            count: 1,
            item_id: 1,
            added: vec![DataComponent::MinimumAttackCharge(0.5)],
            removed: vec![ATTACK_RANGE_ID, PIERCING_WEAPON_ID],
        };
        let blunt = patched(spear, &slot);
        assert_eq!(blunt.min_charge, 0.5);
        assert!(!blunt.stabs && blunt.range.is_none());
    }
}
