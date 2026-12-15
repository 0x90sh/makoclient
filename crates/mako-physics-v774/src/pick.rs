//! Block outlines used by the crosshair raycast.
//!
//! Collision boxes and interaction boxes are different in vanilla: buttons, levers and
//! rails have no collision box but still have an outline, while doors, trapdoors, beds
//! and fence gates are thinner or lower than a full block. The constants here are pinned
//! by `scenarios/1.21.11-placement` traces and the Minecraft Wiki hitbox/block pages:
//! doors and closed trapdoors are 3/16 thick, beds are 9/16 high, rails have a 2/16
//! outline, and a fence gate's interaction box is one block high (13/16 when `in_wall`).

use crate::aabb::Aabb;
use crate::collision::{BlockPhysics, push_block_boxes};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HorizontalFacing {
    North,
    South,
    East,
    West,
}

impl HorizontalFacing {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "north" => Some(Self::North),
            "south" => Some(Self::South),
            "east" => Some(Self::East),
            "west" => Some(Self::West),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AttachFace {
    Floor,
    Wall,
    Ceiling,
}

impl AttachFace {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "floor" => Some(Self::Floor),
            "wall" => Some(Self::Wall),
            "ceiling" => Some(Self::Ceiling),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DoorHinge {
    Left,
    Right,
}

impl DoorHinge {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "left" => Some(Self::Left),
            "right" => Some(Self::Right),
            _ => None,
        }
    }
}

/// Directional state needed by interaction outlines. Unlike raw registry strings, this
/// is copyable data that `BlockPhysicsTable` can resolve once for each block state.
#[derive(Debug, Clone, Copy, Default)]
pub struct PickShapeProps {
    pub facing: Option<HorizontalFacing>,
    pub top_half: bool,
    pub open: bool,
    pub hinge: Option<DoorHinge>,
    pub in_wall: bool,
    pub face: Option<AttachFace>,
    pub powered: bool,
    pub ascending: bool,
    pub snow_layers: u8,
    pub down: bool,
    pub up: bool,
    pub north: bool,
    pub south: bool,
    pub east: bool,
    pub west: bool,
}

fn push_box(pos: [i32; 3], bounds: [f64; 6], out: &mut Vec<Aabb>) {
    let [x, y, z] = pos.map(f64::from);
    out.push(Aabb::new(
        x + bounds[0],
        y + bounds[1],
        z + bounds[2],
        x + bounds[3],
        y + bounds[4],
        z + bounds[5],
    ));
}

#[derive(Debug, Clone, Copy)]
struct ButtonShape {
    width: f64,
    height: f64,
    depth: f64,
}

fn thin_plane(axis: usize, high: bool) -> [f64; 6] {
    const THICKNESS: f64 = 0.1875;
    let mut bounds = [0.0, 0.0, 0.0, 1.0, 1.0, 1.0];
    if high {
        bounds[axis] = 1.0 - THICKNESS;
    } else {
        bounds[axis + 3] = THICKNESS;
    }
    bounds
}

fn opposite_axis(facing: HorizontalFacing) -> (usize, bool) {
    match facing {
        // North is -z and east +x, so the opposite side is the high end of the axis.
        HorizontalFacing::North => (2, true),
        HorizontalFacing::South => (2, false),
        HorizontalFacing::East => (0, false),
        HorizontalFacing::West => (0, true),
    }
}

fn door_open_axis(facing: HorizontalFacing, hinge: DoorHinge) -> (usize, bool) {
    // The wiki defines hinge left/right while facing the same way as the door's inside.
    // An open door lies on that hinge edge. Facing north: left is west (low x);
    // facing east: left is north (low z), and the other directions rotate accordingly.
    let left_low = matches!(facing, HorizontalFacing::North | HorizontalFacing::East);
    let axis = if matches!(facing, HorizontalFacing::North | HorizontalFacing::South) {
        0
    } else {
        2
    };
    let low = (hinge != DoorHinge::Right) == left_low;
    (axis, low)
}

fn button_or_lever_box(
    face: AttachFace,
    facing: HorizontalFacing,
    shape: ButtonShape,
    pos: [i32; 3],
    out: &mut Vec<Aabb>,
) {
    let x0 = 0.5 - shape.width / 2.0;
    let x1 = 0.5 + shape.width / 2.0;
    let z0 = x0;
    let z1 = x1;
    match face {
        AttachFace::Floor => {
            let (w0, w1, d0, d1) =
                if matches!(facing, HorizontalFacing::East | HorizontalFacing::West) {
                    (0.5 - shape.height / 2.0, 0.5 + shape.height / 2.0, z0, z1)
                } else {
                    (x0, x1, 0.5 - shape.height / 2.0, 0.5 + shape.height / 2.0)
                };
            push_box(pos, [w0, 0.0, d0, w1, shape.depth, d1], out);
        }
        AttachFace::Ceiling => {
            let (w0, w1, d0, d1) =
                if matches!(facing, HorizontalFacing::East | HorizontalFacing::West) {
                    (0.5 - shape.height / 2.0, 0.5 + shape.height / 2.0, z0, z1)
                } else {
                    (x0, x1, 0.5 - shape.height / 2.0, 0.5 + shape.height / 2.0)
                };
            push_box(pos, [w0, 1.0 - shape.depth, d0, w1, 1.0, d1], out);
        }
        AttachFace::Wall => {
            let y0 = 0.5 - shape.height / 2.0;
            let y1 = 0.5 + shape.height / 2.0;
            let depth = shape.depth;
            let bounds = match facing {
                HorizontalFacing::South => [x0, y0, 0.0, x1, y1, depth],
                HorizontalFacing::North => [x0, y0, 1.0 - depth, x1, y1, 1.0],
                HorizontalFacing::East => [0.0, y0, z0, depth, y1, z1],
                HorizontalFacing::West => [1.0 - depth, y0, z0, 1.0, y1, z1],
            };
            push_box(pos, bounds, out);
        }
    }
}

/// Pushes the interaction outline for a block state. `physics` is the fallback for
/// blocks whose interaction and collision shapes are the same.
pub fn push_pick_boxes(
    short_name: &str,
    props: PickShapeProps,
    physics: BlockPhysics,
    x: i32,
    y: i32,
    z: i32,
    out: &mut Vec<Aabb>,
) {
    let pos = [x, y, z];
    if short_name == "soul_sand" {
        // `nether_wart_offhand_stone` hits the top of soul sand at cursor y=1 even though
        // its collision box ends at y=0.875.
        push_box(pos, [0.0, 0.0, 0.0, 1.0, 1.0, 1.0], out);
        return;
    }
    if short_name.ends_with("_door") {
        let facing = props.facing.unwrap_or(HorizontalFacing::North);
        let (axis, high) = if props.open {
            let (axis, low) = door_open_axis(facing, props.hinge.unwrap_or(DoorHinge::Left));
            (axis, !low)
        } else {
            opposite_axis(facing)
        };
        let b = thin_plane(axis, high);
        push_box(pos, b, out);
        return;
    }
    if short_name.ends_with("_trapdoor") {
        if props.open {
            let facing = props.facing.unwrap_or(HorizontalFacing::North);
            let (axis, high) = opposite_axis(facing);
            let b = thin_plane(axis, high);
            push_box(pos, b, out);
        } else if props.top_half {
            push_box(pos, [0.0, 0.8125, 0.0, 1.0, 1.0, 1.0], out);
        } else {
            push_box(pos, [0.0, 0.0, 0.0, 1.0, 0.1875, 1.0], out);
        }
        return;
    }
    if short_name.ends_with("_fence_gate") {
        let height = if props.in_wall { 0.8125 } else { 1.0 };
        // `gate_open_lane*` and `gate_open_depth*` hit the same central slab while the
        // gate is open: openness changes collision, not this interaction outline.
        if matches!(
            props.facing,
            Some(HorizontalFacing::East | HorizontalFacing::West)
        ) {
            push_box(pos, [0.375, 0.0, 0.0, 0.625, height, 1.0], out);
        } else {
            push_box(pos, [0.0, 0.0, 0.375, 1.0, height, 0.625], out);
        }
        return;
    }
    if short_name.ends_with("_bed") {
        push_box(pos, [0.0, 0.0, 0.0, 1.0, 0.5625, 1.0], out);
        return;
    }
    if short_name == "short_grass" {
        // `short_grass_side` enters through z=0.125 and `short_grass_center` tops
        // out at y=0.8125: the interaction box is 12x13x12 pixels even though
        // short grass has no collision box.
        push_box(pos, [0.125, 0.0, 0.125, 0.875, 0.8125, 0.875], out);
        return;
    }
    if short_name == "snow" {
        // `snow_layer_top` hits a one-layer sheet at y=0.125. Each layer adds
        // 2/16 to the interaction height; missing properties fall back to full.
        let height = if props.snow_layers == 0 {
            1.0
        } else {
            f64::from(props.snow_layers) * 0.125
        };
        push_box(pos, [0.0, 0.0, 0.0, 1.0, height, 1.0], out);
        return;
    }
    if short_name.ends_with("_button") {
        // `action_shapes` hits a south-facing wall button at z=0.125: the unpowered
        // stud is 2/16 deep. Powered floor/ceiling hits are at 1/16 from the support.
        button_or_lever_box(
            props.face.unwrap_or(AttachFace::Wall),
            props.facing.unwrap_or(HorizontalFacing::North),
            ButtonShape {
                width: 0.375,
                height: 0.25,
                depth: if props.powered { 0.0625 } else { 0.125 },
            },
            pos,
            out,
        );
        return;
    }
    if short_name == "lever" {
        // `lever_wall_scan` hits a south-facing wall lever across x=0.3125..0.6875,
        // y=0.25..0.75 and its front plane z=0.375. `action_shapes` aims obliquely:
        // it is still outside x=0.3125 at z=0.375, so it enters through the west face.
        button_or_lever_box(
            props.face.unwrap_or(AttachFace::Wall),
            props.facing.unwrap_or(HorizontalFacing::North),
            ButtonShape {
                width: 0.375,
                height: 0.5,
                depth: 0.375,
            },
            pos,
            out,
        );
        return;
    }
    if short_name == "rail" || short_name.ends_with("_rail") {
        // `empty_rail` hits a flat rail at y=0.0881. `rail_ascending_scan` hits the
        // horizontal top of ascending rails at y=0.5 in the center and high half.
        let height = if props.ascending { 0.5 } else { 0.125 };
        push_box(pos, [0.0, 0.0, 0.0, 1.0, height, 1.0], out);
        return;
    }
    if short_name == "resin_clump" {
        // `resin_scan_e4062` hits a down clump with the eye at y+0.062 while
        // `resin_scan_e4063` misses at y+0.063, bracketing the 1/16 plane thickness.
        const THICKNESS: f64 = 0.0625;
        if props.down {
            push_box(pos, [0.0, 0.0, 0.0, 1.0, THICKNESS, 1.0], out);
        }
        if props.up {
            push_box(pos, [0.0, 1.0 - THICKNESS, 0.0, 1.0, 1.0, 1.0], out);
        }
        if props.north {
            push_box(pos, [0.0, 0.0, 0.0, 1.0, 1.0, THICKNESS], out);
        }
        if props.south {
            push_box(pos, [0.0, 0.0, 1.0 - THICKNESS, 1.0, 1.0, 1.0], out);
        }
        if props.west {
            push_box(pos, [0.0, 0.0, 0.0, THICKNESS, 1.0, 1.0], out);
        }
        if props.east {
            push_box(pos, [1.0 - THICKNESS, 0.0, 0.0, 1.0, 1.0, 1.0], out);
        }
        return;
    }
    push_block_boxes(physics, x, y, z, out);
}
