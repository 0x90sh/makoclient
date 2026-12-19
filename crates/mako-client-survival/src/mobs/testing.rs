use mako_world::{BlockState, Column, ColumnPos, World};

pub const FLOOR: i32 = 63;

pub fn flat(radius: i32) -> World {
    let mut world = World::new();
    for cz in -radius..=radius {
        for cx in -radius..=radius {
            world.insert_column(ColumnPos { x: cx, z: cz }, Column::empty());
        }
    }
    for x in (-radius * 16)..((radius + 1) * 16) {
        for z in (-radius * 16)..((radius + 1) * 16) {
            world.set_block(x, FLOOR, z, BlockState::new(2, 0));
        }
    }
    world
}
