use glam::DVec3;
use mako_world::{BlockState, World};

use crate::hitbox::{self, Bounds};

const WATER: [u16; 2] = [8, 9];
const REACHES_OUT: [u16; 6] = [36, 54, 130, 146, 176, 177];

fn in_the_way(
    world: &World,
    state: BlockState,
    cell: [i32; 3],
    inside: bool,
    volume: Bounds,
) -> bool {
    if state.is_air() {
        return false;
    }
    if !inside {
        return REACHES_OUT.contains(&state.id());
    }
    if WATER.contains(&state.id()) {
        return false;
    }
    let mut scratch = Vec::new();
    mako_physics::outline_box(world, cell, &mut scratch).is_none_or(|shape| {
        let low = DVec3::new(shape.min_x, shape.min_y, shape.min_z);
        let high = DVec3::new(shape.max_x, shape.max_y, shape.max_z);
        hitbox::overlaps(volume, (low, high))
    })
}

pub fn free_of_blocks(world: &World, volume: Bounds) -> bool {
    hitbox::free_of_blocks(volume, |cell, inside| {
        let [x, y, z] = cell;
        in_the_way(world, world.block(x, y, z), cell, inside, volume)
    })
}

#[cfg(test)]
mod tests {
    use mako_world::{Column, ColumnPos};

    use super::*;

    fn world(id: u16) -> World {
        let mut world = World::new();
        world.insert_column(ColumnPos { x: 0, z: 0 }, Column::empty());
        world.set_block(2, 64, 2, BlockState::new(id, 0));
        world
    }

    #[test]
    fn stone_and_grass_are_in_the_way_but_water_and_a_slab_below_are_not() {
        let body = (DVec3::new(2.2, 64.0, 2.2), DVec3::new(2.8, 65.8, 2.8));
        assert!(!free_of_blocks(&world(1), body));
        assert!(!free_of_blocks(&world(31), body));
        assert!(free_of_blocks(&world(9), body));
        let on_a_slab = (body.0 + DVec3::Y * 0.5, body.1 + DVec3::Y * 0.5);
        assert!(free_of_blocks(&world(44), on_a_slab));
    }
}
