//! What four entries of the Debug Options draw around the player: the boxes the player collides
//! with, the faces that carry a block, the block an entity stands on, and the height map.
//!
//! Colours, sizes and ranges are measured from the real client's pictures
//! (`1.21.11-shots-debug-drawings`, oracle run 52340086864).

use std::collections::HashMap;

use glam::{DVec3, IVec3, Vec3, Vec3Swizzles};
use mako_physics_v774::{Aabb, CollisionWorld, Direction, is_sturdy};
use mako_render::boxes::{Boxes, LineView};
use mako_render::rgba;
use mako_world_v774::{BlockRegistry, World};

use crate::v774_debug_counts::{Counted, Heights};

const WHITE: u32 = 0xffffff;
const RED: u32 = 0xff0000;
const LINE: f32 = 2.0;
/// The blocks around the one with the camera whose boxes and faces are drawn. Measured sideways;
/// up and down is taken to be the same.
const NEAR: i32 = 6;
/// How far a face stands out of its block, on every side: neighbouring faces overlap by a line that
/// is redder than they are. The pictures allow 0.002 to 0.003.
const FACE_GROWN: f32 = 0.0025;
const FACE_ALPHA: f32 = 0.5;
const SUPPORT_ALPHA: f32 = 0.4;
/// The outer one of the two outlines around the block under the feet.
const SUPPORT_GROWN: f32 = 0.04;
/// The height map is drawn in this many chunks around the camera's.
const HEIGHT_CHUNKS: i32 = 2;
/// A mark fills the middle half of its column.
const MARK: (f32, f32) = (0.25, 0.75);
const MARK_HEIGHT: f32 = 0.09375;
/// Colour and place of the marks for any block, blocks without fluids, blocks and fluids, and those
/// without leaves. The two places left out belong to maps that a client does not have.
const MARKS: [(u32, u8); 4] = [(0x00b200, 1), (0x00007f, 3), (0x004c4c, 4), (0x007f7f, 5)];
/// What lies in the same plane as a block's face is drawn this much nearer to the eye, on the same
/// pixels.
const TOWARD_EYE: f32 = 0.999;

fn nearer(view: &LineView, at: Vec3) -> Vec3 {
    view.eye + (at - view.eye) * TOWARD_EYE
}

fn box_lines(boxes: &mut Boxes, view: &LineView, low: Vec3, high: Vec3, color: [f32; 4]) {
    let corner = |i: usize| {
        let pick = |bit: usize, low: f32, high: f32| if i & bit == 0 { low } else { high };
        let at = Vec3::new(
            pick(1, low.x, high.x),
            pick(2, low.y, high.y),
            pick(4, low.z, high.z),
        );
        nearer(view, at)
    };
    for bit in [1, 2, 4] {
        for from in (0..8).filter(|i| i & bit == 0) {
            boxes.stroke(corner(from), corner(from | bit), view, LINE, color);
        }
    }
}

fn lines_around(boxes: &mut Boxes, view: &LineView, shape: &[Aabb], grown: f32, color: [f32; 4]) {
    let origin = boxes.origin().as_dvec3();
    for b in shape {
        let low = (DVec3::new(b.min_x, b.min_y, b.min_z) - origin).as_vec3();
        let high = (DVec3::new(b.max_x, b.max_y, b.max_z) - origin).as_vec3();
        box_lines(boxes, view, low - grown, high + grown, color);
    }
}

/// The block the camera is in.
fn middle(boxes: &Boxes, view: &LineView) -> IVec3 {
    boxes.origin() + view.eye.floor().as_ivec3()
}

fn around(middle: IVec3) -> impl Iterator<Item = IVec3> {
    let range = -NEAR..=NEAR;
    range.clone().flat_map(move |y| {
        let range = range.clone();
        range
            .clone()
            .flat_map(move |z| range.clone().map(move |x| middle + IVec3::new(x, y, z)))
    })
}

/// White lines around every box the player collides with.
pub fn collision_boxes(boxes: &mut Boxes, view: &LineView, world: &impl CollisionWorld) {
    let mut shape = Vec::new();
    for at in around(middle(boxes, view)) {
        shape.clear();
        world.block_boxes(at.x, at.y, at.z, &mut shape);
        lines_around(boxes, view, &shape, 0.0, rgba(WHITE, 1.0));
    }
}

/// Red lines around the block the player stands on, once as large as it is and once a little
/// larger. The real client draws none for the mobs of the recording.
pub fn supporting_block(
    boxes: &mut Boxes,
    view: &LineView,
    world: &impl CollisionWorld,
    [x, y, z]: [i32; 3],
) {
    let mut shape = Vec::new();
    world.block_boxes(x, y, z, &mut shape);
    for grown in [0.0, SUPPORT_GROWN] {
        lines_around(boxes, view, &shape, grown, rgba(RED, SUPPORT_ALPHA));
    }
}

/// The faces that carry any block, in red, seen from both sides. Two blocks that touch have one
/// face between them.
pub fn solid_faces(boxes: &mut Boxes, view: &LineView, world: &World, registry: &BlockRegistry) {
    const DIRECTIONS: [(Direction, IVec3); 6] = [
        (Direction::Down, IVec3::NEG_Y),
        (Direction::Up, IVec3::Y),
        (Direction::North, IVec3::NEG_Z),
        (Direction::South, IVec3::Z),
        (Direction::West, IVec3::NEG_X),
        (Direction::East, IVec3::X),
    ];
    let sturdy = |at: IVec3, face: Direction| {
        world
            .block(at.x, at.y, at.z)
            .is_some_and(|state| !registry.is_air(state) && is_sturdy(registry, state, face))
    };
    let mut faces: Vec<(f32, [Vec3; 4])> = Vec::new();
    let middle = middle(boxes, view);
    for at in around(middle) {
        for (index, (face, step)) in DIRECTIONS.into_iter().enumerate() {
            // The one below, north or west of the pair draws it.
            let (next, facing) = (at + step, DIRECTIONS[index ^ 1].0);
            let far = (next - middle).abs().max_element() > NEAR;
            if !sturdy(at, face) || (index % 2 == 0 && !far && sturdy(next, facing)) {
                continue;
            }
            let center = (at - boxes.origin()).as_vec3() + 0.5;
            let out = step.as_vec3();
            let (side, up) = (out.zxy(), out.yzx());
            let half = 0.5 + FACE_GROWN;
            let corners = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]
                .map(|(a, b)| nearer(view, center + (out + side * a + up * b) * half));
            faces.push(((center + out * half).distance_squared(view.eye), corners));
        }
    }
    // They are seen through each other.
    faces.sort_unstable_by(|a, b| b.0.total_cmp(&a.0));
    for (_, corners) in faces {
        boxes.quad(corners, rgba(RED, FACE_ALPHA));
    }
}

/// The marks of the height map, kept from frame to frame: a chunk a frame is looked at again.
#[derive(Default)]
pub struct HeightMarks {
    chunks: HashMap<[i32; 2], Vec<Option<Heights>>>,
    next: usize,
}

impl HeightMarks {
    pub fn clear(&mut self) {
        self.chunks = HashMap::new();
    }

    pub fn draw(
        &mut self,
        boxes: &mut Boxes,
        view: &LineView,
        world: &World,
        rule: impl Fn(u32) -> Counted + Copy,
    ) {
        let middle = middle(boxes, view);
        let (cx, cz) = (middle.x >> 4, middle.z >> 4);
        let range = -HEIGHT_CHUNKS..=HEIGHT_CHUNKS;
        let shown = |at: &[i32; 2]| range.contains(&(at[0] - cx)) && range.contains(&(at[1] - cz));
        self.chunks.retain(|at, _| shown(at));
        self.next = self.next.wrapping_add(1);
        let side = range.clone().count();
        let all = range
            .clone()
            .flat_map(|x| range.clone().map(move |z| [cx + x, cz + z]));
        for (index, chunk) in all.enumerate() {
            if index == self.next % (side * side) {
                self.chunks.remove(&chunk);
            }
            let heights = self.chunks.entry(chunk).or_insert_with(|| {
                (0..256)
                    .map(|at| {
                        let (x, z) = (chunk[0] * 16 + (at & 15), chunk[1] * 16 + (at >> 4));
                        Heights::of(world, x, z, rule)
                    })
                    .collect()
            });
            for (at, heights) in (0..).zip(heights.iter()) {
                let Some(heights) = heights else {
                    continue;
                };
                let (x, z) = (chunk[0] * 16 + (at & 15), chunk[1] * 16 + (at >> 4));
                let tops = [
                    heights.surface,
                    heights.floor,
                    heights.motion,
                    heights.motion_no_leaves,
                ];
                for ((color, place), top) in MARKS.into_iter().zip(tops) {
                    let foot = (IVec3::new(x, top + 1, z) - boxes.origin()).as_vec3();
                    let low = foot + Vec3::new(MARK.0, f32::from(place) * MARK_HEIGHT, MARK.0);
                    let high = foot + Vec3::new(MARK.1, f32::from(place + 1) * MARK_HEIGHT, MARK.1);
                    seen_sides(boxes, view, low, high, rgba(color, 1.0));
                }
            }
        }
    }
}

/// The sides of a box that the eye can see, all in one colour.
fn seen_sides(boxes: &mut Boxes, view: &LineView, low: Vec3, high: Vec3, color: [f32; 4]) {
    for axis in 0..3 {
        let (a, b) = ((axis + 1) % 3, (axis + 2) % 3);
        let at = if view.eye[axis] > high[axis] {
            high[axis]
        } else if view.eye[axis] < low[axis] {
            low[axis]
        } else {
            continue;
        };
        let corners = [(low, low), (high, low), (high, high), (low, high)].map(|(p, q)| {
            let mut corner = Vec3::ZERO;
            corner[axis] = at;
            corner[a] = p[a];
            corner[b] = q[b];
            corner
        });
        boxes.quad(corners, color);
    }
}

#[cfg(test)]
mod tests {
    use mako_physics_v774::{BlockPhysicsTable, WorldCollider};
    use mako_world_v774::{Column, Dimension, Section};

    use super::*;

    fn view(eye: Vec3) -> LineView {
        LineView {
            eye,
            forward: Vec3::new(0.0, -0.70710677, 0.70710677),
            per_pixel: 0.003,
        }
    }

    #[test]
    fn a_box_shows_the_sides_that_look_at_the_eye() {
        for (eye, sides) in [
            (Vec3::splat(5.0), 3),
            (Vec3::new(0.5, 5.0, 0.5), 1),
            (Vec3::splat(0.5), 0),
        ] {
            let mut boxes = Boxes::default();
            seen_sides(&mut boxes, &view(eye), Vec3::ZERO, Vec3::ONE, [1.0; 4]);
            assert_eq!(boxes.quad_count(), sides, "{eye}");
        }
    }

    const REPORT: &[u8] = br#"{
        "minecraft:air": {"states": [{"id": 0, "default": true}]},
        "minecraft:stone": {"states": [{"id": 1, "default": true}]},
        "minecraft:torch": {"states": [{"id": 2, "default": true}]}
    }"#;

    #[test]
    fn the_shapes_of_a_few_blocks() {
        let registry = BlockRegistry::from_blocks_report(REPORT).unwrap();
        let table = BlockPhysicsTable::new(&registry);
        let dimension = Dimension::OVERWORLD;
        let mut world = World::new(dimension);
        let air = Column {
            sections: vec![Section::Uniform(0); dimension.sections()],
            biomes: Vec::new(),
            sky_light: Vec::new(),
            block_light: Vec::new(),
            block_entities: Default::default(),
        };
        world.insert_column(0, 0, air);
        // Two stones side by side, a torch on one of them, and a stone too far away.
        for ([x, y, z], state) in [
            ([0, 3, 2], 1),
            ([1, 3, 2], 1),
            ([0, 4, 2], 2),
            ([0, 3, 8], 1),
        ] {
            assert!(world.set_block(x, y, z, state));
        }
        let collider = WorldCollider::new(&world, &registry).with_table(&table);
        let view = view(Vec3::new(0.5, 5.6, 0.5));
        let count = |draw: &dyn Fn(&mut Boxes)| {
            let mut boxes = Boxes::default();
            draw(&mut boxes);
            boxes.quad_count()
        };
        let edges = 12;
        assert_eq!(count(&|b| collision_boxes(b, &view, &collider)), 2 * edges);
        assert_eq!(
            count(&|b| supporting_block(b, &view, &collider, [0, 3, 2])),
            2 * edges
        );
        assert_eq!(
            count(&|b| supporting_block(b, &view, &collider, [0, 9, 2])),
            0
        );
        // One face lies between the two.
        assert_eq!(count(&|b| solid_faces(b, &view, &world, &registry)), 11);
        let marks = count(&|b| {
            let rule = |state| Counted::of(&registry, &table, state);
            HeightMarks::default().draw(b, &view, &world, rule);
        });
        // Four marks in each column of the one chunk, and each shows its top.
        assert!(marks >= 4 * 256 && marks <= 4 * 256 * 3, "{marks}");
    }
}
