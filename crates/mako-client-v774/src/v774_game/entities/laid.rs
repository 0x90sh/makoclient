//! Items that lie in a block: the food on a campfire and what stands on a shelf. Places, sizes and
//! turns are fitted to frames of the real client (`1.21.11-shots-block-details`, run 52190467461).

use std::f32::consts::{FRAC_PI_2, PI};

use glam::{IVec3, Mat4, Vec3};
use mako_protocol::v774::nbt::Nbt;
use mako_render::v774::EntityMeshV774;
use mako_world_v774::{BlockRegistry, World};

use super::EntitiesV774Client;
use crate::v774_game::near::{Kind, NearBlocks};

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

/// The filled slots of a block entity: slot and item.
fn items(data: Option<&Nbt>) -> impl Iterator<Item = (u8, &str)> {
    let list = match data.and_then(|data| data.get("Items")) {
        Some(Nbt::List(list)) => list.as_slice(),
        _ => &[],
    };
    list.iter().filter_map(|item| {
        let slot = match item.get("Slot")? {
            Nbt::Byte(slot) => u8::try_from(*slot).ok()?,
            _ => return None,
        };
        Some((slot, item.get("id")?.as_str()?))
    })
}

/// Calls `visit` with every item that lies in a block of `near`: the block, the item, where it
/// lies in the block's cell and its display context.
fn each(
    world: &World,
    registry: &BlockRegistry,
    near: &NearBlocks,
    mut visit: impl FnMut(IVec3, &str, Mat4, u8),
) {
    for (at, state) in near.of(Kind::Laid) {
        let facing = registry.property(state, "facing").unwrap_or("north");
        let shelf = registry
            .short_name(state)
            .is_some_and(|name| name.ends_with("_shelf"));
        let entry = world.block_entity(at[0], at[1], at[2]);
        for (slot, name) in items(entry.and_then(|entry| entry.data.as_ref())) {
            let at = IVec3::from_array(at);
            match (shelf, slot) {
                (true, 0..3) => visit(at, name, shelved(slot, facing), ON_SHELF),
                (false, 0..4) => visit(at, name, food(slot, facing), NO_CONTEXT),
                _ => {}
            }
        }
    }
}

impl EntitiesV774Client {
    /// Gives the items in the blocks of `near` a texture cell, see `prepare_items`.
    pub fn prepare_laid(
        &mut self,
        world: &World,
        registry: &BlockRegistry,
        near: &NearBlocks,
        bake: &mut dyn FnMut(&str) -> Option<mako_assets::HeldSprite>,
    ) {
        each(world, registry, near, |_, name, _, _| {
            self.dropped.ensure(name, bake);
        });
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
        each(world, registry, near, |at, name, placed, context| {
            let light = self.brightness(world, at.as_vec3() + Vec3::splat(0.5));
            let pose = Mat4::from_translation((at - origin).as_vec3()) * placed;
            self.dropped
                .draw_display_item(name, context, pose, light, mesh);
        });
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
            item(Nbt::Int(2)),
            Nbt::Byte(3),
        ]);
        let data = Nbt::Compound(vec![("Items".into(), list)]);
        let found: Vec<_> = items(Some(&data)).collect();
        assert_eq!(found, [(1, "minecraft:beef")]);
        assert_eq!(items(None).count(), 0);
    }
}
