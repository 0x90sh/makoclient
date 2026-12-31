//! What the blocks a piston has under way do to the player: they are solid where they are, push a
//! player in front of them and take one on a honey block along. The rules come from what the real
//! client did in the four `1.21.11-pistons*` sets.

use mako_world_v774::pistons::{MovingBlock, Piece, STEP};
use mako_world_v774::{BlockRegistry, World};

use crate::aabb::Aabb;
use crate::collision::{BlockPhysicsTable, WorldCollider, push_block_boxes};
use crate::player::Player;

/// How much further than its own way a block pushes the player.
const CLEARANCE: f64 = 0.01;
/// How far pistons move the player along an axis while the client's clock shows the same time. It
/// shows the same in two ticks when the server's time sets it back (`once_7_lift`).
const LIMIT: f64 = 0.51;
/// How high above the bottom of a honey block's cell the feet of a player it takes along can be: a
/// bottom slab beside it is not too high, a step of an eighth more is (`beside_*`).
const CARRIED: f64 = 1.5;
/// How far from the cell it goes to a moving block has boxes, in cells: a fence that is pushed
/// down starts a block higher and is one and a half blocks tall.
const REACH: i32 = 2;

/// How far pistons have moved the player at one time of the client's clock.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(crate) struct Pushed {
    age: i64,
    by: [f64; 3],
}

/// Adds the boxes a moving block has after `progress` of its way.
pub fn push_boxes(
    view: &WorldCollider<'_>,
    block: &MovingBlock,
    progress: f32,
    out: &mut Vec<Aabb>,
) {
    for piece in block.pieces(progress) {
        push_piece(view, block, &piece, out);
    }
}

fn push_piece(view: &WorldCollider<'_>, block: &MovingBlock, piece: &Piece, out: &mut Vec<Aabb>) {
    let first = out.len();
    let [x, y, z] = block.at;
    push_block_boxes(view.physics_of(piece.state), x, y, z, out);
    let [dx, dy, dz] = piece.offset.map(f64::from);
    for moved in &mut out[first..] {
        *moved = moved.offset(dx, dy, dz);
    }
}

/// Adds the boxes of the blocks under way that reach into the cell. While one of them pushes the
/// player, those that still go the same way stop nobody, only the base of a piston does
/// (`back_stone`).
pub(crate) fn boxes_in(view: &WorldCollider<'_>, cell: [i32; 3], out: &mut Vec<Aabb>) {
    let [x, y, z] = cell.map(f64::from);
    let space = Aabb::new(x, y, z, x + 1.0, y + 1.0, z + 1.0);
    for block in view.world.moving_blocks() {
        if (0..3).any(|axis| block.at[axis].abs_diff(cell[axis]) > REACH as u32) {
            continue;
        }
        let first = out.len();
        let progress = block.progress();
        let passes = view.pushing == Some(block.way) && progress < 1.0;
        for piece in block.pieces(progress) {
            if !(passes && piece.slides) {
                push_piece(view, block, &piece, out);
            }
        }
        let mut index = first;
        while index < out.len() {
            if out[index].intersects(&space) {
                index += 1;
            } else {
                out.swap_remove(index);
            }
        }
    }
}

/// How far `body` has to go along `way` until it no longer touches `block`.
fn overlap(body: &Aabb, block: &Aabb, way: [i32; 3]) -> f64 {
    let (low, high) = (
        [body.min_x, body.min_y, body.min_z],
        [body.max_x, body.max_y, body.max_z],
    );
    let (block_low, block_high) = (
        [block.min_x, block.min_y, block.min_z],
        [block.max_x, block.max_y, block.max_z],
    );
    let axis = way.iter().position(|part| *part != 0).unwrap_or(0);
    if way[axis] > 0 {
        block_high[axis] - low[axis]
    } else {
        high[axis] - block_low[axis]
    }
}

/// The space `part` comes through on the next `step` of its way. Who only stands in the box itself is
/// not pushed (`squeeze_near`, where two heads leave the player between them).
fn ahead(part: &Aabb, way: [i32; 3], step: f64) -> Aabb {
    let [dx, dy, dz] = along(way, step);
    let mut space = part.expand_towards(dx, dy, dz);
    match way {
        [1, ..] => space.min_x = part.max_x,
        [-1, ..] => space.max_x = part.min_x,
        [_, 1, _] => space.min_y = part.max_y,
        [_, -1, _] => space.max_y = part.min_y,
        [.., 1] => space.min_z = part.max_z,
        _ => space.max_z = part.min_z,
    }
    space
}

fn along(way: [i32; 3], distance: f64) -> [f64; 3] {
    way.map(|part| f64::from(part) * distance)
}

/// Moves the player by `by`, or by what [`LIMIT`] leaves of it.
fn shift(player: &mut Player, view: &WorldCollider<'_>, by: [f64; 3]) {
    let age = view.world.age;
    if player.pushed.age != age {
        player.pushed = Pushed { age, by: [0.0; 3] };
    }
    let mut left = [0.0; 3];
    for axis in 0..3 {
        let before = player.pushed.by[axis];
        let total = (before + by[axis]).clamp(-LIMIT, LIMIT);
        player.pushed.by[axis] = total;
        left[axis] = total - before;
    }
    if left != [0.0; 3] {
        player.shove(left, view);
    }
}

/// Whether a honey block takes the player along: one who stands on it, or whose middle is above
/// its cell with the feet not too high.
fn rides(player: &Player, block: &MovingBlock, honey: &[Aabb]) -> bool {
    if !player.on_ground || block.way[1] != 0 {
        return false;
    }
    let body = player.aabb();
    let feet = player.position[1];
    let highest = f64::from(block.at[1]) + CARRIED;
    let left = f64::from(1.0 - block.progress());
    let over = |axis: usize| {
        let low = f64::from(block.at[axis]) - f64::from(block.way[axis]) * left;
        (low..=low + 1.0).contains(&player.position[axis])
    };
    honey.iter().any(|part| {
        body.is_above_or_below(part)
            && (feet == part.max_y || (part.max_y..=highest).contains(&feet) && over(0) && over(2))
    })
}

/// Pushes the player out of the way `block` makes in the coming half tick.
fn push(player: &mut Player, view: &WorldCollider<'_>, block: &MovingBlock) {
    let step = f64::from(STEP);
    let name = view.registry.short_name(block.state).unwrap_or_default();
    let (slime, honey) = (name == "slime_block", name == "honey_block");
    let mut boxes = Vec::new();
    for piece in block.pieces(block.progress()).filter(|piece| piece.slides) {
        push_piece(view, block, &piece, &mut boxes);
    }
    let body = player.aabb();
    let rides = honey && rides(player, block, &boxes);
    let reach = boxes
        .iter()
        .map(|part| ahead(part, block.way, step))
        .filter(|space| space.intersects(&body))
        .map(|space| overlap(&body, &space, block.way))
        .fold(0.0, f64::max);
    if reach > 0.0 {
        if slime {
            for (axis, part) in block.way.into_iter().enumerate() {
                if part != 0 {
                    player.velocity[axis] = f64::from(part);
                }
            }
        }
        shift(player, view, along(block.way, reach.min(step) + CLEARANCE));
        if block.piston.is_some() && !block.extending {
            push_back(player, view, block);
        }
    }
    if rides {
        shift(player, view, along(block.way, step));
    }
}

/// The head of a piston that goes back does not take the player into the piston.
fn push_back(player: &mut Player, view: &WorldCollider<'_>, block: &MovingBlock) {
    let [x, y, z] = block.at.map(f64::from);
    let cell = Aabb::new(x, y, z, x + 1.0, y + 1.0, z + 1.0);
    let body = player.aabb();
    if body.intersects(&cell) {
        let back = block.way.map(|part| -part);
        let distance = overlap(&body, &cell, back) + CLEARANCE;
        shift(
            player,
            view,
            along(back, distance.min(f64::from(STEP)) + CLEARANCE),
        );
    }
}

/// The end of a client tick for the blocks under way: each gets half a block further, pushes the
/// player, and is put down when it stood in its cell long enough. The cells that changed join
/// `changed`. `player` is missing where pistons do not move them.
pub fn advance_moving_blocks(
    mut player: Option<&mut Player>,
    world: &mut World,
    registry: &BlockRegistry,
    table: &BlockPhysicsTable,
    changed: &mut Vec<[i32; 3]>,
) {
    let mut index = 0;
    while let Some(block) = world.moving_blocks().get(index).copied() {
        if block.progress() < 1.0
            && let Some(player) = &mut player
            && !player.spectator
        {
            let mut view = WorldCollider::new(world, registry).with_table(table);
            view.pushing = Some(block.way);
            push(player, &view, &block);
        }
        if world.step_moving_block(index, changed) {
            index += 1;
        }
    }
}
