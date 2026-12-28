//! The armor stand the smithing table shows beside its slots: it wears the result, or holds it when
//! it is nothing to wear.

use mako_protocol::v774::entities::LpVec3;
use mako_protocol::v774::entities::clientbound::SpawnEntity;
use mako_protocol::v774::metadata::EntityDataValue;
use mako_protocol::v774::slot::Slot;
use mako_render::v774::mob_models::ArmourPiece;
use mako_world_v774::{Entity, EntityPose, EntityStore, Motions, World, motion_rules};

use super::armour;
use super::dropped::OFF_HAND;
use super::worn_head::{HEAD, HeadKind};

/// Where the stand's feet are in the window, in GUI pixels. With the size of a block and the turn
/// and tilt below, 4 of the 2096 pixels of the real stand's outline are off (oracle run
/// 52209611086, `smithing_template_ticks`).
pub const FEET: (f32, f32) = (141.0, 75.0);
/// The real picture ends 161 pixels from the panel's left edge: a shield, a spear and a trident are
/// cut off there (oracle runs 52323705634 and 52335565772). None of the 26 recorded items reaches
/// the other three sides.
const RIGHT: f32 = 161.0;
/// What is shown around the feet: left, top, right, bottom.
pub const WINDOW: [f32; 4] = [-1000.0, -1000.0, RIGHT - FEET.0, 1000.0];
pub const BLOCK: f32 = 25.0;
/// The stand turned by this much and seen from this far above (degrees).
const YAW: f32 = 30.0;
pub const PITCH: f32 = 25.0;

const NAME: &str = "minecraft:armor_stand";
/// Entity data of an armor stand: it has arms and no base plate.
const STAND_FLAGS: u8 = 15;
const ARMS_NO_PLATE: i8 = 0x04 | 0x08;
/// Its number in a store of its own; the world has none below zero.
pub const ID: i32 = i32::MIN;

pub struct GuiStand {
    result: Slot,
    pub entity: Entity,
    pub pose: EntityPose,
}

/// Where the stand has a stack, as a number of Set Equipment. Armour, wings and heads are worn; tools,
/// a shield and a block are in the off hand (oracle runs 52309525330 and 52323705634).
fn place(item: &str, stack: &Slot) -> u8 {
    let worn = ArmourPiece::ALL
        .into_iter()
        .find(|&piece| armour::asset_of(item, stack, piece).is_some());
    if let Some(piece) = worn {
        armour::equipment_slot(piece)
    } else if armour::wears_wings(Some(item), stack) {
        armour::equipment_slot(ArmourPiece::Chest)
    } else if HeadKind::of_item(item).is_some() || item == "minecraft:carved_pumpkin" {
        HEAD
    } else {
        OFF_HAND
    }
}

impl GuiStand {
    /// `None` when the server has not told the kinds of entities.
    pub fn new(world: &World, result: &Slot) -> Option<Self> {
        let kind = world.registries.id("minecraft:entity_type", NAME)? as i32;
        let mut store = EntityStore::new();
        store.spawn(&SpawnEntity {
            entity_id: ID,
            uuid: 0,
            kind,
            position: [0.0; 3],
            velocity: LpVec3([0.0; 3]),
            pitch: 0,
            yaw: 0,
            head_yaw: 0,
            data: 0,
        });
        let entity = store.get_mut(ID)?;
        let flags = EntityDataValue::Byte(ARMS_NO_PLATE);
        entity.metadata.insert(STAND_FLAGS, flags);
        if let Some(item) = world
            .item_name(result.item_id)
            .filter(|_| !result.is_empty())
        {
            entity.equipment.insert(place(item, result), result.clone());
        }
        let entity = entity.clone();
        let mut motions = Motions::default();
        motions.track_rules(&store, |_| motion_rules(NAME));
        let pose = EntityPose {
            body_yaw: YAW,
            head_yaw: 0.0,
            ..motions.sample(ID)?
        };
        Some(Self {
            result: result.clone(),
            entity,
            pose,
        })
    }

    pub fn shows(&self, result: &Slot) -> bool {
        self.result == *result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_can_be_worn_is_worn_and_the_rest_is_in_the_off_hand() {
        let plain = Slot::default();
        for (item, slot) in [
            ("diamond_leggings", 3),
            ("golden_boots", 2),
            ("netherite_leggings", 3),
            ("netherite_chestplate", 4),
            ("iron_helmet", 5),
            ("elytra", 4),
            ("player_head", 5),
            ("skeleton_skull", 5),
            ("dragon_head", 5),
            ("carved_pumpkin", 5),
            ("netherite_sword", 1),
            ("shield", 1),
            ("diamond_pickaxe", 1),
            ("stone", 1),
        ] {
            assert_eq!(place(&format!("minecraft:{item}"), &plain), slot, "{item}");
        }
    }
}
