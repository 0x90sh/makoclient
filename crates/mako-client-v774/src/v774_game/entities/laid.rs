//! Items that lie in a block: the food on a campfire and what stands on a shelf. Places, sizes and
//! turns are fitted to frames of the real client (`1.21.11-shots-block-details`, run 52190467461).

use std::f32::consts::{FRAC_PI_2, PI};

use glam::{DVec3, IVec3, Mat4, Vec3};
use mako_protocol::v774::nbt::Nbt;
use mako_render::v774::EntityMeshV774;
use mako_world_v774::{BlockRegistry, World};

use super::EntitiesV774Client;
use crate::v774_game::near::{Kind, NearBlocks};

/// How an item lies in its block.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Lies {
    OnFire,
    /// On a shelf, in the middle of its slot or on the slot's floor.
    OnShelf {
        bottom: bool,
    },
}

const NO_CONTEXT: u8 = 0;
const ON_SHELF: u8 = 9;

const FOOD_SIZE: f32 = 0.375;
/// The middle of the food over the block's floor.
const FOOD_HEIGHT: f32 = 0.448;
/// How far the food lies from the block's middle on both axes.
const FOOD_SPREAD: f32 = 0.3125;

const SHELF_SIZE: f32 = 0.25;
/// From one item of a shelf to the next, and from the block's middle to its back.
const SHELF_STEP: f32 = 0.3125;
const SHELF_DEPTH: f32 = 0.25;
/// The slot's floor below its middle, in item models.
const SHELF_FLOOR: f32 = -1.0;

/// The quarter turns from north to `facing`, over the east.
fn quarters(facing: &str) -> u8 {
    match facing {
        "east" => 1,
        "south" => 2,
        "west" => 3,
        _ => 0,
    }
}

/// Where the food of `slot` lies in a campfire's cell. It goes round the fire with the slots, and
/// each corner has its own turn.
fn food(slot: u8, facing: &str) -> Mat4 {
    let corner = (slot + quarters(facing)) % 4;
    let turn = Mat4::from_rotation_y(-f32::from(corner) * FRAC_PI_2);
    Mat4::from_translation(Vec3::new(0.5, FOOD_HEIGHT, 0.5))
        * turn
        * Mat4::from_translation(Vec3::new(FOOD_SPREAD, 0.0, FOOD_SPREAD))
        * Mat4::from_rotation_x(-FRAC_PI_2)
        * Mat4::from_scale(Vec3::splat(FOOD_SIZE))
}

/// Where the item of `slot` stands in a shelf's cell, the first one on the left of who looks at it.
fn shelved(slot: u8, facing: &str) -> Mat4 {
    let side = (1.0 - f32::from(slot)) * SHELF_STEP;
    Mat4::from_translation(Vec3::splat(0.5))
        * Mat4::from_rotation_y(-f32::from(quarters(facing)) * FRAC_PI_2)
        * Mat4::from_translation(Vec3::new(side, 0.0, SHELF_DEPTH))
        * Mat4::from_rotation_y(PI)
        * Mat4::from_scale(Vec3::splat(SHELF_SIZE))
}

/// How far to lift an item that reaches over `low` to `high` (`1.21.11-shots-shelf-heights`, run
/// 52198569246): a carpet, a slab and a shield have their middle in the middle of the slot.
fn lift([low, high]: [f32; 2], bottom: bool) -> f32 {
    if bottom {
        SHELF_FLOOR - low
    } else {
        -(low + high) / 2.0
    }
}

/// The filled slots of a block entity, 0 to 3: slot and item. A server may list a slot as often as it
/// likes; the first one counts.
fn items(data: Option<&Nbt>) -> impl Iterator<Item = (u8, &str)> {
    let list = match data.and_then(|data| data.get("Items")) {
        Some(Nbt::List(list)) => list.as_slice(),
        _ => &[],
    };
    let mut filled = [false; 4];
    list.iter().filter_map(move |item| {
        let slot = match item.get("Slot")? {
            Nbt::Byte(slot) => u8::try_from(*slot).ok()?,
            _ => return None,
        };
        let name = item.get("id")?.as_str()?;
        let taken = filled.get_mut(usize::from(slot))?;
        (!std::mem::replace(taken, true)).then_some((slot, name))
    })
}

/// Calls `visit` with every item that lies in a block of `near`: the block, the item, where it
/// lies in the block's cell and how.
fn each(
    world: &World,
    registry: &BlockRegistry,
    near: &NearBlocks,
    mut visit: impl FnMut(IVec3, &str, Mat4, Lies),
) {
    for (at, state) in near.of(Kind::Laid) {
        let facing = registry.property(state, "facing").unwrap_or("north");
        let shelf = registry
            .short_name(state)
            .is_some_and(|name| name.ends_with("_shelf"));
        let entry = world.block_entity(at[0], at[1], at[2]);
        let data = entry.and_then(|entry| entry.data.as_ref());
        let bottom = data.and_then(|data| data.get("align_items_to_bottom"));
        let bottom = matches!(bottom, Some(Nbt::Byte(on)) if *on != 0);
        for (slot, name) in items(data) {
            let at = IVec3::from_array(at);
            match (shelf, slot) {
                (true, 0..3) => visit(at, name, shelved(slot, facing), Lies::OnShelf { bottom }),
                (false, 0..4) => visit(at, name, food(slot, facing), Lies::OnFire),
                _ => {}
            }
        }
    }
}

impl EntitiesV774Client {
    /// Gives the items in the blocks of `near` a texture cell, after `prepare_items`. They are the last
    /// of a frame, so that then one that is coarser than its pack has it may get finer.
    pub fn prepare_laid(
        &mut self,
        world: &World,
        registry: &BlockRegistry,
        near: &NearBlocks,
        center: [f64; 3],
        bake: super::dropped::Baker<'_>,
    ) {
        let center = DVec3::from_array(center);
        each(world, registry, near, |at, name, _, _| {
            let away = (at.as_dvec3() + 0.5).distance_squared(center);
            self.dropped.ensure_from(name, away as f32, bake);
        });
        self.dropped.refine();
    }

    /// Draws the items in the blocks of `near`; one without a cell waits for the next frame.
    pub fn draw_laid(
        &mut self,
        world: &World,
        registry: &BlockRegistry,
        near: &NearBlocks,
        mesh: &mut EntityMeshV774,
    ) {
        let origin = mesh.origin();
        each(world, registry, near, |at, name, placed, lies| {
            let (light, tint) = self.light_levels(
                world.sky_light(at.x, at.y, at.z).unwrap_or(15),
                world.block_light(at.x, at.y, at.z).unwrap_or(0),
            );
            mesh.set_light_tint(Some(tint));
            let mut pose = Mat4::from_translation((at - origin).as_vec3()) * placed;
            let skull = self.dropped.skull(name);
            let context = match lies {
                Lies::OnFire => NO_CONTEXT,
                Lies::OnShelf { bottom } => {
                    let skull = skull.map_or([0.0; 2], |kind| self.worn_heads.reach(kind));
                    let up = lift(self.dropped.shelf_reach(name, skull), bottom);
                    pose *= Mat4::from_translation(Vec3::new(0.0, up, 0.0));
                    ON_SHELF
                }
            };
            if let Some(kind) = skull {
                if let Some(placed) = self.dropped.skull_displayed(name, context, pose) {
                    self.draw_skull_item(kind, placed, 0, None, light, mesh);
                }
            } else {
                self.dropped
                    .draw_display_item(name, context, pose, light, mesh);
            }
        });
        mesh.set_light_tint(None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: Vec3, b: [f32; 3]) -> bool {
        a.abs_diff_eq(Vec3::from_array(b), 1e-4)
    }

    /// Fitted: the middle of each piece and where the picture's right edge points.
    #[test]
    fn food_lies_where_the_real_client_has_it() {
        for (facing, slot, middle, right) in [
            ("north", 2, [0.1875, 0.1875], [-1.0, 0.0]),
            ("north", 3, [0.8125, 0.1875], [0.0, -1.0]),
            ("east", 1, [0.1875, 0.1875], [-1.0, 0.0]),
            ("south", 0, [0.1875, 0.1875], [-1.0, 0.0]),
            ("east", 0, [0.1875, 0.8125], [0.0, 1.0]),
            ("west", 1, [0.8125, 0.8125], [1.0, 0.0]),
        ] {
            let placed = food(slot, facing);
            let at = placed.transform_point3(Vec3::ZERO);
            assert!(
                close(at, [middle[0], 0.448, middle[1]]),
                "{facing} {slot}: {at}"
            );
            let points = placed.transform_vector3(Vec3::X) / 0.375;
            assert!(
                close(points, [right[0], 0.0, right[1]]),
                "{facing} {slot}: {points}"
            );
            let up = placed.transform_vector3(Vec3::Z) / 0.375;
            assert!(close(up, [0.0, 1.0, 0.0]), "its front looks up");
        }
    }

    #[test]
    fn items_stand_on_a_shelf_like_in_the_real_client() {
        for (slot, x) in [(0, 0.8125), (1, 0.5), (2, 0.1875)] {
            let placed = shelved(slot, "north");
            assert!(close(placed.transform_point3(Vec3::ZERO), [x, 0.5, 0.75]));
            let front = placed.transform_vector3(Vec3::Z) / 0.25;
            assert!(close(front, [0.0, 0.0, -1.0]));
        }
        let west = shelved(0, "west").transform_point3(Vec3::ZERO);
        assert!(close(west, [0.75, 0.5, 0.1875]), "{west}");
    }

    /// Read off the frames, in sixteenths of the block: a slab from 7 to 9 and, on the floor, from 4
    /// to 6; a carpet around 8 and from 4 on.
    #[test]
    fn low_items_hang_in_the_middle_or_lie_on_the_floor() {
        let at = |reach: [f32; 2], bottom: bool| {
            let up = lift(reach, bottom);
            reach.map(|y| 8.0 + (y + up) * SHELF_SIZE * 16.0)
        };
        assert_eq!(at([-0.5, 0.0], false), [7.0, 9.0]);
        assert_eq!(at([-0.5, 0.0], true), [4.0, 6.0]);
        assert_eq!(at([-0.5, -0.4375], false), [7.875, 8.125]);
        assert_eq!(at([-0.5, 0.5], false), [6.0, 10.0]);
        assert_eq!(at([-0.5, 0.5], true), [4.0, 8.0]);
    }

    #[test]
    fn broken_block_entity_data_shows_nothing() {
        let item = |slot: Nbt| {
            Nbt::Compound(vec![
                ("Slot".into(), slot),
                ("id".into(), Nbt::String("minecraft:beef".into())),
            ])
        };
        let list = Nbt::List(vec![
            item(Nbt::Byte(1)),
            item(Nbt::Byte(-1)),
            item(Nbt::Byte(1)),
            item(Nbt::Byte(1)),
            item(Nbt::Byte(4)),
            item(Nbt::Int(2)),
            Nbt::Byte(3),
        ]);
        let data = Nbt::Compound(vec![("Items".into(), list)]);
        let found: Vec<_> = items(Some(&data)).collect();
        assert_eq!(found, [(1, "minecraft:beef")]);
        assert_eq!(items(None).count(), 0);
    }
}
