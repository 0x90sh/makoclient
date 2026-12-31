//! The block a player or a mount rests on, the blocks that hold them and the bubble columns that
//! push them.

use std::ops::RangeInclusive;

use crate::aabb::Aabb;
use crate::collision::{BlockKind, CollisionWorld, with_boxes};
use crate::math::floor_double;

/// What a web, a sweet berry bush and powder snow leave of the next move of a body stuck in them, on
/// each axis (`cobweb_landing`, `bush_walk`, `powder_walk`: some are single precision numbers).
const WEB_GRIP: [f64; 3] = [0.25, 0.05f32 as f64, 0.25];
const WEAVING_GRIP: [f64; 3] = [0.5, 0.25, 0.5];
const BUSH_GRIP: [f64; 3] = [0.8f32 as f64, 0.75, 0.8f32 as f64];
const SNOW_GRIP: [f64; 3] = [0.9f32 as f64, 1.5, 0.9f32 as f64];

/// What the blocks a move touched leave of the next one, for a body that is stuck in one of them.
/// The last block counts (`web_bush_side`, `bush_low_web_high`), and powder snow only where the feet
/// are (`powder_walk`). Weaving halves the grip of a web (`weaving_web`).
pub(crate) fn grip(
    now: &Aabb,
    start: &Aabb,
    feet: [f64; 3],
    weaving: bool,
    world: &impl CollisionWorld,
) -> Option<[f64; 3]> {
    let [fx, fy, fz] = feet.map(floor_double);
    let snow_at_feet = world.block_physics(fx, fy, fz).kind == BlockKind::PowderSnow;
    let mut stuck = None;
    crossed(now, start, |x, y, z| {
        match world.block_physics(x, y, z).kind {
            BlockKind::Cobweb if weaving => stuck = Some(WEAVING_GRIP),
            BlockKind::Cobweb => stuck = Some(WEB_GRIP),
            BlockKind::SweetBerryBush => stuck = Some(BUSH_GRIP),
            BlockKind::PowderSnow if snow_at_feet => stuck = Some(SNOW_GRIP),
            _ => {}
        }
    });
    stuck
}

/// Every block the body was in on its way from `start` to `now`, in the order the real client takes
/// them: up or down first, then sideways. So the block it is leaving still counts (`exit_web_walk`,
/// `exit_web_down`), one it falls right through does too (`skip_web`), and one it has just walked
/// into comes last (`web_to_bush`). Leaning on a side does not count (`web_on_wall_east`).
fn crossed(now: &Aabb, start: &Aabb, mut touch: impl FnMut(i32, i32, i32)) {
    if !now.union(start).is_searchable() {
        return;
    }
    let cells = |low: f64, high: f64| floor_double(low + 1.0e-5)..=floor_double(high - 1.0e-5);
    let (xs, zs) = (
        cells(start.min_x, start.max_x),
        cells(start.min_z, start.max_z),
    );
    if now == start {
        // Who stands still goes through them row by row and not level by level
        // (`powder_beside_web`, tick 0).
        for z in zs {
            for y in cells(now.min_y, now.max_y) {
                xs.clone().for_each(|x| touch(x, y, z));
            }
        }
        return;
    }
    let up = now.min_y >= start.min_y;
    let level = |ys: &RangeInclusive<i32>, step: i32| {
        if up {
            ys.start() + step
        } else {
            ys.end() - step
        }
    };
    let all = now.union(start);
    let ys = cells(all.min_y, all.max_y);
    for step in 0..=(ys.end() - ys.start()) {
        for z in zs.clone() {
            xs.clone().for_each(|x| touch(x, level(&ys, step), z));
        }
    }
    let ys = cells(now.min_y, now.max_y);
    for step in 0..=(ys.end() - ys.start()) {
        for z in cells(all.min_z, all.max_z) {
            for x in cells(all.min_x, all.max_x) {
                if !xs.contains(&x) || !zs.contains(&z) {
                    touch(x, level(&ys, step), z);
                }
            }
        }
    }
}

/// The block a body rests on after a move by `moved`; `before` is the one from the tick before.
/// When none is under the feet, `back` looks for one where the move began. The player always does:
/// who lands on the last sliver of a block and slides off still rests on it (`1.21.11-sliver`). Of
/// mounts it is only known after a wall.
pub(crate) fn support(
    before: Option<[i32; 3]>,
    (body, feet): (&Aabb, [f64; 3]),
    (on_ground, back): (bool, bool),
    moved: [f64; 2],
    world: &impl CollisionWorld,
) -> Option<[i32; 3]> {
    if !on_ground {
        return None;
    }
    let found = touched(body, feet, [0.0; 2], world);
    if found.is_some() {
        found
    } else if back {
        touched(body, feet, moved.map(|part| -part), world)
    } else {
        before
    }
}

/// The block under the feet whose collision touches a sliver just below the box, the closest to the
/// feet by centre, the lowest position on a tie.
fn touched(
    body: &Aabb,
    feet: [f64; 3],
    [ox, oz]: [f64; 2],
    world: &impl CollisionWorld,
) -> Option<[i32; 3]> {
    let probe = Aabb::new(
        body.min_x + ox,
        body.min_y - 1.0e-6,
        body.min_z + oz,
        body.max_x + ox,
        body.min_y,
        body.max_z + oz,
    );
    with_boxes(|boxes| closest_touching(&probe, feet, world, boxes))
}

fn closest_touching(
    probe: &Aabb,
    feet: [f64; 3],
    world: &impl CollisionWorld,
    boxes: &mut Vec<Aabb>,
) -> Option<[i32; 3]> {
    let mut best: Option<([i32; 3], f64)> = None;
    for y in floor_double(probe.min_y)..=floor_double(probe.max_y) {
        for z in floor_double(probe.min_z)..=floor_double(probe.max_z) {
            for x in floor_double(probe.min_x)..=floor_double(probe.max_x) {
                boxes.clear();
                world.block_boxes(x, y, z, boxes);
                if !boxes.iter().any(|b| b.intersects(probe)) {
                    continue;
                }
                let d = (f64::from(x) + 0.5 - feet[0]).powi(2)
                    + (f64::from(y) + 0.5 - feet[1]).powi(2)
                    + (f64::from(z) + 0.5 - feet[2]).powi(2);
                let better = match best {
                    None => true,
                    Some((at, bd)) => d < bd || (d == bd && (y, z, x) < (at[1], at[2], at[0])),
                };
                if better {
                    best = Some(([x, y, z], d));
                }
            }
        }
    }
    best.map(|(pos, _)| pos)
}

/// The block whose friction and speed factor move a body at `feet`: the one under the block it rests
/// on, or under the feet in the air.
pub(crate) fn block_below(
    support: Option<[i32; 3]>,
    feet: [f64; 3],
    world: &impl CollisionWorld,
) -> [i32; 3] {
    block_under(support, feet, 0.500001, world)
}

/// The block `depth` below `feet`, in the column of the block the body rests on.
pub(crate) fn block_under(
    support: Option<[i32; 3]>,
    feet: [f64; 3],
    depth: f64,
    world: &impl CollisionWorld,
) -> [i32; 3] {
    let y = floor_double(feet[1] - depth);
    if let Some([x, sy, z]) = support {
        let kind = world.block_physics(x, sy, z).kind;
        return if kind.is_fence_or_wall() {
            [x, sy, z]
        } else {
            [x, y, z]
        };
    }
    let (x, z) = (floor_double(feet[0]), floor_double(feet[2]));
    if world.block_physics(x, y, z).kind == BlockKind::Air
        && world.block_physics(x, y - 1, z).kind.is_fence_or_wall()
    {
        return [x, y - 1, z];
    }
    [x, y, z]
}

/// From this length on, a move up or down touches what lies on its way and not only what it ends in.
/// Measured between 0.9 (`middle_two_z`, tick 1: not touched) and 1.021 (`horse_soul_wet`, tick 51:
/// touched). A player in four columns moves 1.1 and touches it too (`middle_four`).
const LONG_MOVE: f64 = 1.0;

/// What every bubble column block that the box overlaps where its move ended makes of the speed `vy`:
/// up or down, harder where air is above the block. The blocks are taken level by level, in the
/// direction the body moved up or down, so with two columns the top blocks both come last
/// (`middle_two_z`: 0.9 and not 0.8). Those on the way count only in a long move.
pub(crate) fn pushed_by_columns(
    vy: f64,
    now: &Aabb,
    start: &Aabb,
    down: bool,
    world: &impl CollisionWorld,
) -> f64 {
    if !now.union(start).is_searchable() {
        return vy;
    }
    let (min_x, max_x) = (
        floor_double(now.min_x.min(start.min_x) + 1.0e-5),
        floor_double(now.max_x.max(start.max_x) - 1.0e-5),
    );
    let (end_min_y, end_max_y) = (
        floor_double(now.min_y + 1.0e-5),
        floor_double(now.max_y - 1.0e-5),
    );
    let long = (now.min_y - start.min_y).abs() >= LONG_MOVE;
    let (min_y, max_y) = if !long {
        (end_min_y, end_max_y)
    } else {
        (
            end_min_y.min(floor_double(start.min_y + 1.0e-5)),
            end_max_y.max(floor_double(start.max_y - 1.0e-5)),
        )
    };
    let on_the_way = |x: i32, z: i32| {
        let (x, z) = (f64::from(x), f64::from(z));
        start.min_x + 1.0e-5 < x + 1.0
            && x < start.max_x - 1.0e-5
            && start.min_z + 1.0e-5 < z + 1.0
            && z < start.max_z - 1.0e-5
    };
    let (min_z, max_z) = (
        floor_double(now.min_z.min(start.min_z) + 1.0e-5),
        floor_double(now.max_z.max(start.max_z) - 1.0e-5),
    );
    let mut vy = vy;
    for step in 0..=(max_y - min_y) {
        let y = if down { max_y - step } else { min_y + step };
        for z in min_z..=max_z {
            for x in min_x..=max_x {
                if !(end_min_y..=end_max_y).contains(&y) && !on_the_way(x, z) {
                    continue;
                }
                let kind = world.block_physics(x, y, z).kind;
                if !matches!(
                    kind,
                    BlockKind::BubbleColumnUp | BlockKind::BubbleColumnDown
                ) {
                    continue;
                }
                let above = world.block_physics(x, y + 1, z);
                let air_above = matches!(above.kind, BlockKind::Air | BlockKind::Passable)
                    && world.fluid_state(x, y + 1, z).is_empty();
                vy = match (kind, air_above) {
                    (BlockKind::BubbleColumnUp, true) => (vy + 0.1).min(1.8),
                    (BlockKind::BubbleColumnUp, false) => (vy + 0.06).min(0.7),
                    (_, true) => (vy - 0.03).max(-0.9),
                    (_, false) => (vy - 0.03).max(-0.3),
                };
            }
        }
    }
    vy
}
