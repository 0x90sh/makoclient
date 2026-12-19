use mako_physics::{blocks_movement, floor_double};
use mako_world::tiles::{STANDING_SIGN, WALL_SIGN};
use mako_world::{BlockState, SectionPos, World};

pub const SIGN_ITEM: u16 = 323;
const FACE_DOWN: u8 = 0;
const FACE_UP: u8 = 1;
const FACE_NORMALS: [[i32; 3]; 6] = [
    [0, -1, 0],
    [0, 1, 0],
    [0, 0, -1],
    [0, 0, 1],
    [-1, 0, 0],
    [1, 0, 0],
];
const REPLACEABLE: [u16; 10] = [0, 8, 9, 10, 11, 31, 32, 51, 78, 106];

pub fn face_step(block: [i32; 3], face: u8) -> Option<[i32; 3]> {
    let normal = FACE_NORMALS.get(usize::from(face))?;
    Some([
        block[0] + normal[0],
        block[1] + normal[1],
        block[2] + normal[2],
    ])
}

pub fn is_replaceable(state: BlockState) -> bool {
    REPLACEABLE.contains(&state.id()) && !(state.id() == 78 && state.meta() > 0)
}

pub fn place_sign(
    world: &mut World,
    block: [i32; 3],
    face: u8,
    yaw: f32,
    dirty: &mut Vec<SectionPos>,
) -> Option<[i32; 3]> {
    if face == FACE_DOWN {
        return None;
    }
    let clicked = world.block(block[0], block[1], block[2]);
    if clicked.is_air() || !blocks_movement(clicked.id()) {
        return None;
    }
    let at = face_step(block, face)?;
    if !is_replaceable(world.block(at[0], at[1], at[2])) {
        return None;
    }
    let state = if face == FACE_UP {
        let turn = floor_double(f64::from(yaw + 180.0) * 16.0 / 360.0 + 0.5) & 15;
        BlockState::new(STANDING_SIGN, turn as u8)
    } else {
        BlockState::new(WALL_SIGN, face)
    };
    world
        .set_block_lit(at[0], at[1], at[2], state, dirty)
        .then_some(at)
}

#[cfg(test)]
mod tests {
    use mako_world::{Column, ColumnPos, Section};

    use super::*;

    fn world() -> World {
        let mut world = World::new();
        let mut column = Column::empty();
        column.sections[4] = Some(Section::empty());
        world.insert_column(ColumnPos { x: 0, z: 0 }, column);
        world.set_block(2, 64, 2, BlockState::new(1, 0));
        world
    }

    #[test]
    fn a_sign_on_top_stands_and_faces_the_player() {
        let mut world = world();
        let mut dirty = Vec::new();
        let at = place_sign(&mut world, [2, 64, 2], 1, 0.0, &mut dirty);
        assert_eq!(at, Some([2, 65, 2]));
        assert_eq!(world.block(2, 65, 2), BlockState::new(STANDING_SIGN, 8));
        assert!(world.tiles.get([2, 65, 2]).is_some());
    }

    #[test]
    fn a_sign_on_a_side_hangs_on_the_wall() {
        let mut world = world();
        let mut dirty = Vec::new();
        assert_eq!(
            place_sign(&mut world, [2, 64, 2], 5, 0.0, &mut dirty),
            Some([3, 64, 2])
        );
        assert_eq!(world.block(3, 64, 2), BlockState::new(WALL_SIGN, 5));
    }

    #[test]
    fn a_sign_needs_a_solid_side_that_is_not_the_bottom() {
        let mut world = world();
        let mut dirty = Vec::new();
        assert_eq!(place_sign(&mut world, [2, 64, 2], 0, 0.0, &mut dirty), None);
        assert_eq!(place_sign(&mut world, [5, 64, 5], 1, 0.0, &mut dirty), None);
        world.set_block(2, 65, 2, BlockState::new(1, 0));
        assert_eq!(place_sign(&mut world, [2, 64, 2], 1, 0.0, &mut dirty), None);
    }

    #[test]
    fn tall_grass_is_replaced() {
        let mut world = world();
        world.set_block(2, 65, 2, BlockState::new(31, 1));
        let mut dirty = Vec::new();
        assert!(place_sign(&mut world, [2, 64, 2], 1, 90.0, &mut dirty).is_some());
        assert_eq!(world.block(2, 65, 2).id(), STANDING_SIGN);
    }
}
