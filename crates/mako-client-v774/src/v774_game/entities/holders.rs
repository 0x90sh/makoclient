//! What mobs without a fist of a player's kind hold: a fox and a dolphin in the mouth, a villager,
//! a trader and a witch in crossed arms, a witch her potion under the nose, an allay, a copper golem
//! and a vex in hands of their own. Every offset is the matrix the real client drew the item with,
//! seen from the part it follows (`1.21.11-mob-items`, oracle runs 52144153204 and 52146212719);
//! none was off by more than a thousandth of a block.

use std::f32::consts::{FRAC_PI_2, PI};

use glam::{Mat4, Vec3};
use mako_assets::Place;
use mako_protocol::v774::metadata::EntityDataValue;
use mako_render::v774::{EntityMeshV774, Look, MobPose, panda_paws};
use mako_world_v774::{Entity, World};

use super::dropped::{MAIN_HAND, OFF_HAND};
use super::{EntitiesV774Client, Role, arm_place, read_look, reader_of};
use crate::v774_hand::{hand_model, split_colour};

/// The kinds that show the item as it lies on the ground, in their main hand's place.
pub fn shows_ground_item(name: &str) -> bool {
    matches!(
        name,
        "minecraft:fox"
            | "minecraft:dolphin"
            | "minecraft:villager"
            | "minecraft:wandering_trader"
            | "minecraft:witch"
            | "minecraft:panda"
    )
}

/// Where a mob holds something: at a place of its own, or like a player in the fist of an arm with
/// this matrix.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Hold {
    Ground(Mat4),
    Fist(Mat4),
}

/// A matrix of the model's space (blocks, y down) that only follows the turn of the body.
fn upright(at: Vec3, body_yaw: f32, scale: f32) -> Mat4 {
    Mat4::from_translation(at)
        * Mat4::from_rotation_y((180.0 - body_yaw).to_radians())
        * Mat4::from_scale(Vec3::new(-scale, -scale, scale))
}

fn at(x: f32, y: f32, z: f32) -> Mat4 {
    Mat4::from_translation(Vec3::new(x, y, z))
}

/// In crossed arms: turned back upright and over.
pub fn crossed_arms(arms: Mat4) -> Mat4 {
    arms * at(0.0, 0.3498, -0.1714)
        * Mat4::from_rotation_x(PI + 0.75)
        * Mat4::from_scale(Vec3::splat(1.07))
}

/// The potion a witch drinks, under her nose.
pub fn under_nose(nose: Mat4) -> Mat4 {
    nose * at(0.0625, 0.25, 0.0)
        * Mat4::from_rotation_x(40f32.to_radians())
        * Mat4::from_rotation_z(170f32.to_radians())
}

/// Whether a witch drinks what is in her hand instead of holding it.
pub fn is_drunk(item: Option<&str>) -> bool {
    item.is_some_and(|item| split_colour(item).0 == "minecraft:potion")
}

/// A vex's fist. `left`: its left one.
pub fn vex_fist(arm: Mat4, left: bool) -> Mat4 {
    let side = if left { -1.0 } else { 1.0 };
    arm * Mat4::from_scale(Vec3::splat(0.55)) * at(side * 0.75 / 16.0, -2.5 / 16.0, 1.25 / 16.0)
}

/// A fox's mouth. A sleeping one keeps the item before a head that follows its look, though the head
/// it shows lies on its tail.
fn fox(head: Mat4, pose: &MobPose, sleeping: bool) -> Mat4 {
    let turned = Mat4::from_rotation_x(FRAC_PI_2);
    if !sleeping {
        let down = if pose.baby { 0.26 } else { 0.27 };
        return head * at(0.06, down, -0.5) * turned;
    }
    let place = if pose.baby {
        at(0.4, 0.26, 0.15)
    } else {
        at(0.46, 0.26, 0.22)
    };
    upright(
        head.w_axis.truncate(),
        pose.body_yaw,
        head.x_axis.truncate().length(),
    ) * Mat4::from_rotation_y(pose.head_yaw.to_radians())
        * Mat4::from_rotation_x(pose.head_pitch.to_radians())
        * place
        * turned
        * Mat4::from_rotation_z(FRAC_PI_2)
}

/// Before a dolphin's nose; it rises and sinks with the look, further down than up.
fn dolphin(pose: &MobPose) -> Mat4 {
    let tilt = pose.head_pitch.abs() / 60.0;
    let (down, back) = if pose.head_pitch < 0.0 {
        (-0.5, 0.5)
    } else {
        (0.8, 0.2)
    };
    upright(pose.position, pose.body_yaw, pose.scale)
        * at(0.0, 1.0 + tilt * down - 1.501, -1.0 + tilt * back)
}

/// Whether an entity has something in either hand.
pub fn has_items(entity: &Entity) -> bool {
    [MAIN_HAND, OFF_HAND].iter().any(|hand| {
        let stack = entity.equipment.get(hand);
        stack.is_some_and(|stack| !stack.is_empty())
    })
}

/// Where a passive mob holds its item. `part` finds a part's matrix.
pub fn passive_hold(
    name: &str,
    part: impl Fn(&str) -> Option<Mat4>,
    pose: &MobPose,
    look: &Look,
) -> Option<Hold> {
    Some(match name {
        "minecraft:fox" => Hold::Ground(fox(part("head")?, pose, look.sleeping)),
        "minecraft:dolphin" => Hold::Ground(dolphin(pose)),
        "minecraft:panda" if look.panda.sits > 0.0 => Hold::Ground(
            Mat4::from_translation(pose.position)
                * Mat4::from_rotation_y((180.0 - pose.body_yaw).to_radians())
                * panda_paws(look.panda, pose.age, pose.baby)
                * Mat4::from_scale(Vec3::new(-1.0, -1.0, 1.0)),
        ),
        "minecraft:wandering_trader" => Hold::Ground(crossed_arms(part("arms")?)),
        "minecraft:allay" => Hold::Fist(
            part("body")?
                * at(0.0, 0.0625, 0.1875)
                * Mat4::from_rotation_x(-PI / 3.0 * look.holds)
                * Mat4::from_scale(Vec3::splat(0.7))
                * at(0.0625, 0.0, 0.0),
        ),
        "minecraft:copper_golem" => Hold::Fist(
            part("right_arm")? * at(-0.125, 0.0, 0.0) * Mat4::from_rotation_y(-FRAC_PI_2),
        ),
        _ => return None,
    })
}

impl EntitiesV774Client {
    pub(super) fn draw_passive_hold(
        &mut self,
        world: &World,
        entity: &Entity,
        name: &str,
        hold: Hold,
        brightness: f32,
        mesh: &mut EntityMeshV774,
    ) {
        let left = matches!(
            entity.metadata.get(&15),
            Some(EntityDataValue::Byte(flags)) if flags & 2 != 0
        );
        self.draw_hold(world, entity, MAIN_HAND, hold, left, brightness, mesh);
        if name == "minecraft:allay" {
            self.draw_hold(world, entity, OFF_HAND, hold, !left, brightness, mesh);
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn draw_hold(
        &mut self,
        world: &World,
        entity: &Entity,
        hand: u8,
        hold: Hold,
        left: bool,
        brightness: f32,
        mesh: &mut EntityMeshV774,
    ) {
        let Some(stack) = entity
            .equipment
            .get(&hand)
            .filter(|stack| !stack.is_empty())
        else {
            return;
        };
        let shown = match hold {
            Hold::Ground(_) => Place::Ground,
            Hold::Fist(_) => arm_place(world, entity, hand),
        };
        let reader = reader_of(world, &self.motions, entity, &Role::Other);
        let Some(item) = read_look(&self.dials, world, stack, shown, reader) else {
            return;
        };
        let item = item.as_ref();
        let glint = crate::v774_hud::glints(stack, &world.registries);
        let skull = self.dropped.skull(item);
        match (hold, skull) {
            (Hold::Ground(place), None) => {
                self.dropped
                    .draw_ground_item(item, place, brightness, glint, mesh);
            }
            (Hold::Fist(arm), None) => {
                self.dropped
                    .draw_held(hand_model(item), arm, left, brightness, glint, mesh);
            }
            (_, Some(kind)) => {
                let placed = match hold {
                    Hold::Ground(place) => self.dropped.skull_displayed(item, 7, place),
                    Hold::Fist(arm) => self.dropped.skull_held(item, arm, left),
                };
                if let Some(placed) = placed {
                    let owner = entity.uuid;
                    self.draw_skull_item(kind, placed, owner, Some(stack), brightness, mesh);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use mako_assets::ItemDisplay;
    use mako_render::v774::hand::display_matrix;
    use mako_render::v774::{MAX_PARTS, PandaLook, mob_model, passive_model};
    use serde_json::Value;

    use super::*;

    const MODEL_LIFT: f32 = 1.501;

    fn display(rotation: [f32; 3], pixels: [f32; 3], scale: f32) -> Mat4 {
        display_matrix(&ItemDisplay {
            rotation,
            translation: pixels.map(|v| v / 16.0),
            scale: [scale; 3],
        })
    }

    /// `hold` with the item's own transform: every item on the ground here has that of
    /// `item/generated`, every one in a fist that of `item/handheld`.
    fn placed(hold: Hold, left: bool) -> Mat4 {
        match hold {
            Hold::Ground(place) => place * display([0.0; 3], [0.0, 2.0, 0.0], 0.5),
            Hold::Fist(arm) => {
                let side = if left { -1.0 } else { 1.0 };
                // The left entry of the model, mirrored, is the right one.
                arm * Mat4::from_rotation_x(-FRAC_PI_2)
                    * Mat4::from_rotation_y(PI)
                    * at(side / 16.0, 0.125, -0.625)
                    * display([0.0, -90.0, 55.0], [0.0, 4.0, 0.5], 0.85)
            }
        }
    }

    fn matrix(value: &Value) -> Mat4 {
        let mut cells = [0.0; 16];
        for (cell, value) in cells.iter_mut().zip(value.as_array().unwrap()) {
            *cell = value.as_f64().unwrap() as f32;
        }
        Mat4::from_cols_array(&cells)
    }

    /// Every item of a recorded frame must have a counterpart where ours is.
    #[test]
    fn mobs_hold_their_items_where_the_real_ones_do() {
        let traces = [
            include_str!("../../../../mako-difftest/traces/1.21.11-mob-items/turned.json"),
            include_str!("../../../../mako-difftest/traces/1.21.11-mob-items/vex.json"),
        ];
        let mut mats = [Mat4::IDENTITY; MAX_PARTS];
        let mut worst = std::collections::BTreeMap::<String, (f32, u32)>::new();
        for trace in traces {
            let trace: Value = serde_json::from_str(trace).unwrap();
            for tick in trace["ticks"].as_array().unwrap() {
                let items = tick["submitted"].as_array().into_iter().flatten();
                let items: Vec<Mat4> = items
                    .filter(|item| item["kind"] == "item")
                    .map(|item| matrix(&item["matrix"]))
                    .collect();
                if items.is_empty() {
                    continue;
                }
                for frame in tick["models"].as_array().into_iter().flatten() {
                    let name = frame["type"].as_str().unwrap();
                    let state = &frame["state"];
                    let number = |key: &str| state[key].as_f64().unwrap_or(0.0) as f32;
                    let flag = |key: &str| state[key] == true;
                    let left = state["mainArm"] == "LEFT";
                    let holding = frame["parts"].as_object().unwrap().iter();
                    // A charging vex lifts the arm that holds something.
                    let mut lifted = [false; 2];
                    for (part, at) in holding {
                        if part.ends_with("_arm") && at[3].as_f64().unwrap() > 1.0 {
                            lifted[usize::from(part.ends_with("left_arm"))] = true;
                        }
                    }
                    let pose = MobPose {
                        body_yaw: number("bodyRot"),
                        head_yaw: number("yRot"),
                        head_pitch: number("xRot"),
                        limb_swing: number("walkAnimationPos"),
                        limb_amount: number("walkAnimationSpeed"),
                        age: number("ageInTicks"),
                        baby: flag("isBaby"),
                        aggressive: flag("isCharging"),
                        holding: if name == "minecraft:witch" {
                            [flag("isHoldingItem"); 2]
                        } else {
                            lifted
                        },
                        nose_rate: (state["entityId"].as_i64().unwrap_or(0) % 10) as f32 * 0.01,
                        ..MobPose::default()
                    };
                    let look = Look {
                        sitting: flag("isSitting"),
                        sleeping: flag("isSleeping"),
                        holds: number("holdingAnimationProgress"),
                        ..Look::default()
                    };
                    let holds = if name == "minecraft:copper_golem" {
                        1.0
                    } else {
                        look.holds
                    };
                    let look = Look { holds, ..look };
                    let ours = if let Some(model) = passive_model(name) {
                        model.pose_parts(&pose, &look, &mut mats);
                        let part = |part: &str| model.part_index(part).map(|i| mats[i]);
                        passive_hold(name, part, &pose, &look)
                    } else {
                        let model = mob_model(name).unwrap();
                        model.quads_and_parts(&pose, &mut Vec::new(), &mut mats);
                        let part = |part: &str| mats[model.part_index(part).unwrap()];
                        match name {
                            "minecraft:witch" if flag("isHoldingPotion") => {
                                Some(Hold::Ground(under_nose(part("nose"))))
                            }
                            "minecraft:villager" | "minecraft:witch" => {
                                Some(Hold::Ground(crossed_arms(part("arms"))))
                            }
                            "minecraft:vex" => {
                                let arm = part(if left { "left_arm" } else { "right_arm" });
                                Some(Hold::Fist(vex_fist(arm, left)))
                            }
                            _ => None,
                        }
                    };
                    let Some(ours) = ours else {
                        continue;
                    };
                    let root = upright(Vec3::ZERO, pose.body_yaw, number("scale"))
                        * at(0.0, -MODEL_LIFT, 0.0);
                    let ours = root.inverse() * placed(ours, left);
                    let real = matrix(&frame["matrix"]).inverse();
                    let off = items
                        .iter()
                        .map(|item| {
                            let real = (real * *item).to_cols_array();
                            let cells = real.iter().zip(ours.to_cols_array());
                            cells.fold(0.0, |most: f32, (a, b)| most.max((a - b).abs()))
                        })
                        .fold(f32::MAX, f32::min);
                    let key = format!("{name} {}", frame["id"]);
                    let seen = worst.entry(key).or_default();
                    seen.0 = seen.0.max(off);
                    seen.1 += 1;
                }
            }
        }
        // A witch, an allay and a vex have nothing in the main hand, and two allays hold an apple,
        // whose transform is not the sword's.
        let others = worst.iter().filter(|(_, (off, _))| *off > 0.1).count();
        let off: Vec<_> = worst
            .iter()
            .filter(|(_, (off, _))| (0.003..=0.1).contains(off))
            .collect();
        assert!(off.is_empty() && others == 5, "{worst:#?}");
        assert!(worst.len() > 20, "{worst:#?}");
    }

    /// Bamboo in the paws of a panda that has sat down, two bites of `panda_moods` (oracle run 52212233401):
    /// where the item is, seen from the feet of the turned model.
    #[test]
    fn a_panda_holds_its_food_like_the_recorded_one() {
        let panda = PandaLook {
            sits: 1.0,
            ..PandaLook::default()
        };
        for (age, real) in [
            (26.52, [0.15, 0.2078, -1.0095]),
            (34.12, [0.15, 0.3159, -1.2497]),
            (98.98, [0.15, 0.2528, -1.1095]),
        ] {
            // Sitting down turns the model by a right angle and lifts it.
            let sat = Mat4::from_translation(Vec3::Y * 0.8)
                * Mat4::from_rotation_x(FRAC_PI_2)
                * Mat4::from_translation(Vec3::NEG_Y);
            let ours = (sat.inverse() * panda_paws(panda, age, false)).w_axis;
            let off = ours.truncate().distance(Vec3::from_array(real));
            assert!(off < 0.001, "{age}: {ours}, {real:?}");
        }
    }
}
