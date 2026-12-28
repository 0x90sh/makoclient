use glam::{Mat3, Mat4, Vec3};
use mako_assets::MobTexture;

use crate::entities::EntityMesh;
use crate::mob_model::texture_origin;
use crate::player_model::{PIXEL, PartKind, SkinBox, box_faces, inventory_light};

const BOOK_DEPTH: f32 = 50.0;
const SPREAD_BASE: f32 = 1.25;
const SPREAD_WOBBLE: f32 = 0.1;
const SPREAD_RATE: f32 = 0.02;
const SHEET_THICKNESS: f32 = 0.02;
const OPEN_SHIFT: Vec3 = Vec3::new(0.2, 0.1, 0.25);
const OPEN_TURN: f32 = 90.0;
/// The 1.21.11 screen's book, fitted to the real client's pictures of the open, the closing and the
/// closed one (`1.21.11-shots-book`, oracle run 52340249219): a quarter turn, one tilt for both, the
/// closed book 8 GUI pixels to the left and half a pixel up. It lies still, always spread by
/// [`SPREAD_BASE`], and shuts in five ticks.
const SCREEN_CLOSED_SHIFT: Vec3 = Vec3::new(-0.2, 0.013, 0.0);
const SCREEN_LOOK_DOWN: f32 = 25.0;
/// Our own light form, solved from the brightness of 48 faces in those pictures (none is off by more
/// than 0.016): what every face keeps, what two lights add, and the most a face gets.
const SCREEN_AMBIENT: f32 = 0.395;
const SCREEN_LIGHTS: [Vec3; 2] = [
    Vec3::new(-0.104, -0.382, 0.101),
    Vec3::new(0.08, -0.848, 0.211),
];
const SCREEN_BRIGHTEST: f32 = 0.988;
const TEXEL_INSET: f32 = 0.005;
/// The edges of a sheet are thinner than this many texels: the real pictures show none of them.
const THIN_EDGE: f32 = 0.1;
/// Sheets that lie on each other are this far apart in the order they are drawn in (radians).
const LEAF_GAP: f32 = 0.001;
const LOOK_DOWN: f32 = 25.0;
const UNIT: f32 = 16.0;
const TABLE_TOP: f32 = 0.75;
const TABLE_BOB_LIFT: f32 = 0.1;
const TABLE_BOB_RATE: f32 = 0.1;
const TABLE_BOB_REACH: f32 = 0.01;
const TABLE_TILT: f32 = 80.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BookPose {
    pub open: f32,
    pub flip_left: f32,
    pub flip_right: f32,
    pub time: f32,
}

fn book_box(uv: [f32; 2], origin: [f32; 3], size: [f32; 3]) -> SkinBox {
    SkinBox {
        part: PartKind::Body,
        uv,
        origin: Vec3::from(origin),
        size: Vec3::from(size),
        inflate: 0.0,
        outer: false,
        mirror: false,
    }
}

/// One face of the GUI book for a renderer that only draws flat quads.
#[derive(Debug, Clone, Copy)]
pub struct ScreenBookFace {
    /// Corners in GUI pixels.
    pub pos: [[f32; 2]; 4],
    /// The same corners in pixels of `enchanting_table_book.png`.
    pub texels: [[f32; 2]; 4],
    /// How bright the face is lit.
    pub shade: f32,
}

/// Replaces `out` with the faces of the GUI book that look at the viewer, back to front.
///
/// `center` is where the open book's spine stands; the closed book sits a little to its left.
pub fn gui_book_faces(
    center: (f32, f32),
    scale: f32,
    pose: &BookPose,
    out: &mut Vec<ScreenBookFace>,
) {
    out.clear();
    let open = pose.open.clamp(0.0, 1.0);
    let turn = (OPEN_TURN * (1.0 - open)).to_radians();
    let base = Mat4::from_translation(Vec3::new(center.0, center.1, BOOK_DEPTH))
        * Mat4::from_scale(Vec3::new(scale, -scale, scale))
        * Mat4::from_translation(SCREEN_CLOSED_SHIFT * (1.0 - open))
        * Mat4::from_rotation_x(-SCREEN_LOOK_DOWN.to_radians())
        * Mat4::from_rotation_y((-OPEN_TURN * open).to_radians());
    let still = BookPose { time: 0.0, ..*pose };
    let parts = book_parts(base, &still, &WORLD_JOINT);
    // The book is a fan around its spine: the nearer a leaf points to the viewer, the later it is
    // drawn. The order is that of `book_parts`.
    let spread = SPREAD_BASE * open;
    let leaf = |flip: f32| spread * (2.0 * flip.clamp(0.0, 1.0) - 1.0);
    let away = |angle: f32| (angle - turn).abs();
    let away = [
        away(-spread - 2.0 * LEAF_GAP),
        away(spread + 2.0 * LEAF_GAP),
        f32::MAX,
        away(-spread - LEAF_GAP),
        away(spread + LEAF_GAP),
        away(leaf(pose.flip_right)),
        away(leaf(pose.flip_left)),
    ];
    let mut order: [usize; 7] = std::array::from_fn(|part| part);
    order.sort_unstable_by(|&a, &b| away[b].total_cmp(&away[a]));
    for (b, m) in order.map(|part| parts[part]) {
        for face in box_faces(&b) {
            let normal = m.transform_vector3(face.normal).normalize_or_zero();
            let [u0, v0, u1, v1] = face.uv;
            if normal.z <= 0.0 || (u1 - u0).abs().min((v1 - v0).abs()) < THIN_EDGE {
                continue;
            }
            // A hair inside the face's rectangle, so its edge pixels never sample a neighbour.
            let (du, dv) = (
                (u1 - u0).signum() * TEXEL_INSET,
                (v1 - v0).signum() * TEXEL_INSET,
            );
            let [u0, v0, u1, v1] = [u0 + du, v0 + dv, u1 - du, v1 - dv];
            let lit: f32 = SCREEN_LIGHTS
                .map(|light| normal.dot(light).max(0.0))
                .iter()
                .sum();
            out.push(ScreenBookFace {
                pos: face
                    .corners
                    .map(|c| m.transform_point3(c * PIXEL).truncate().to_array()),
                texels: [[u0, v0], [u1, v0], [u1, v1], [u0, v1]],
                shade: (SCREEN_AMBIENT + lit).min(SCREEN_BRIGHTEST),
            });
        }
    }
}

impl EntityMesh {
    pub fn gui_book(&mut self, (x, y): (f32, f32), scale: f32, pose: &BookPose) {
        let closed = 1.0 - pose.open.clamp(0.0, 1.0);
        let gui = Mat4::from_translation(Vec3::new(x, y, BOOK_DEPTH))
            * Mat4::from_scale(Vec3::new(scale, -scale, scale))
            * Mat4::from_translation(OPEN_SHIFT * closed)
            * Mat4::from_rotation_x(LOOK_DOWN.to_radians())
            * Mat4::from_rotation_y((-closed * OPEN_TURN - OPEN_TURN).to_radians())
            * Mat4::from_rotation_x(std::f32::consts::PI);
        self.book_boxes(gui, pose, inventory_light());
    }

    pub fn table_book(&mut self, table: Vec3, yaw: f32, pose: &BookPose) {
        let base = table_book_base(table, yaw, pose.time);
        self.book_boxes(base, pose, Mat3::IDENTITY);
    }

    fn book_boxes(&mut self, base: Mat4, pose: &BookPose, light: Mat3) {
        let origin = texture_origin(MobTexture::EnchantBook);
        for (b, m) in &book_parts(base, pose, &ENTITY_JOINT) {
            self.skin_box(b, *m, light, origin, [1.0; 4], [1.0, 0.0]);
        }
    }
}

/// Where the open book over an enchanting table is, turned by `yaw` radians to its reader.
pub fn table_book_base(table: Vec3, yaw: f32, time: f32) -> Mat4 {
    let bob = TABLE_BOB_LIFT + (time * TABLE_BOB_RATE).sin() * TABLE_BOB_REACH;
    Mat4::from_translation(table + Vec3::new(0.5, TABLE_TOP + bob, 0.5))
        * Mat4::from_rotation_y(-yaw)
        * Mat4::from_rotation_z(TABLE_TILT.to_radians())
}

/// One face of the book: corners in blocks (top left, top right, bottom right, bottom left of
/// its texture rectangle) and that rectangle `[u0, v0, u1, v1]` in texture pixels.
#[derive(Debug, Clone, Copy)]
pub struct BookQuad {
    pub corners: [Vec3; 4],
    pub uv: [f32; 4],
}

/// The faces of the book placed by `base`, for a renderer with its own vertex format.
pub fn book_quads(base: Mat4, pose: &BookPose) -> impl Iterator<Item = BookQuad> {
    book_parts(base, pose, &WORLD_JOINT)
        .into_iter()
        .flat_map(|(b, m)| {
            box_faces(&b).into_iter().map(move |face| BookQuad {
                corners: face.corners.map(|c| m.transform_point3(c / UNIT)),
                uv: face.uv,
            })
        })
}

/// How the boxes hang together: how far each cover stands from the middle (model pixels),
/// the spine's turn and the side the left page block shifts to.
struct Joint {
    cover_gap: f32,
    spine_turn: f32,
    left_pages: f32,
    /// Whether the loose pages hang on the edge of the page blocks however far they are turned.
    pages_on_edge: bool,
}

const ENTITY_JOINT: Joint = Joint {
    cover_gap: 0.0,
    spine_turn: 0.0,
    left_pages: -1.0,
    pages_on_edge: false,
};

/// 1.21.11's books: the covers stand apart by the spine, both page blocks lie on them and the loose
/// pages open evenly to both sides, on the edge of the blocks (the enchanting screen's of
/// `1.21.11-shots-book`, the lectern's of `1.21.11-shots-be-close`).
const WORLD_JOINT: Joint = Joint {
    cover_gap: 1.0,
    spine_turn: std::f32::consts::FRAC_PI_2,
    left_pages: 1.0,
    pages_on_edge: true,
};

/// The seven boxes of the book (two covers, the spine, two page blocks and two loose
/// pages), each with the transform `pose` puts it in.
fn book_parts(base: Mat4, pose: &BookPose, joint: &Joint) -> [(SkinBox, Mat4); 7] {
    // A lectern's book lies open wider than a table's ever does.
    let open = pose.open.clamp(0.0, 1.2);
    let spread = ((pose.time * SPREAD_RATE).sin() * SPREAD_WOBBLE + SPREAD_BASE) * open;
    let pivot = |sign: f32, angle: f32| {
        base * Mat4::from_translation(Vec3::new(sign * spread.sin(), 0.0, 0.0) / UNIT)
            * Mat4::from_rotation_y(angle)
    };
    let lid = |sign: f32, angle: f32| {
        base * Mat4::from_translation(Vec3::new(0.0, 0.0, sign * joint.cover_gap) / UNIT)
            * Mat4::from_rotation_y(angle)
    };
    let sweep = |angle: f32| {
        let edge = if joint.pages_on_edge { spread } else { angle };
        base * Mat4::from_translation(Vec3::new(edge.sin(), 0.0, 0.0) / UNIT)
            * Mat4::from_rotation_y(angle)
    };
    let t = SHEET_THICKNESS;
    let pi = std::f32::consts::PI;
    [
        (
            book_box([0.0, 0.0], [-6.0, -5.0, 0.0], [6.0, 10.0, t]),
            lid(-1.0, pi + spread),
        ),
        (
            book_box([16.0, 0.0], [0.0, -5.0, 0.0], [6.0, 10.0, t]),
            lid(1.0, -spread),
        ),
        (
            book_box([12.0, 0.0], [-1.0, -5.0, 0.0], [2.0, 10.0, t]),
            base * Mat4::from_rotation_y(joint.spine_turn),
        ),
        (
            book_box([0.0, 10.0], [0.0, -4.0, -0.99], [5.0, 8.0, 1.0]),
            pivot(1.0, spread),
        ),
        (
            book_box([12.0, 10.0], [0.0, -4.0, -0.01], [5.0, 8.0, 1.0]),
            pivot(joint.left_pages, -spread),
        ),
        (
            book_box([24.0, 10.0], [0.0, -4.0, 0.0], [5.0, 8.0, t]),
            sweep(spread - spread * 2.0 * pose.flip_right.clamp(0.0, 1.0)),
        ),
        (
            book_box([24.0, 10.0], [0.0, -4.0, 0.0], [5.0, 8.0, t]),
            sweep(spread - spread * 2.0 * pose.flip_left.clamp(0.0, 1.0)),
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entities::Layer;

    fn pose(open: f32) -> BookPose {
        BookPose {
            open,
            flip_left: 0.3,
            flip_right: 0.6,
            time: 12.0,
        }
    }

    #[test]
    fn the_book_is_seven_boxes_of_six_quads() {
        let mut mesh = EntityMesh::default();
        mesh.gui_book((100.0, 100.0), 40.0, &pose(1.0));
        let batch = &mesh.batches[Layer::Model as usize];
        assert_eq!(batch.index_count(), 7 * 6 * 6);
        assert_eq!(batch.vertices.len(), 7 * 6 * 4);
    }

    #[test]
    fn opening_the_book_moves_the_covers() {
        let mut open = EntityMesh::default();
        let mut shut = EntityMesh::default();
        open.gui_book((0.0, 0.0), 40.0, &pose(1.0));
        shut.gui_book((0.0, 0.0), 40.0, &pose(0.0));
        let positions = |mesh: &EntityMesh| -> Vec<[f32; 3]> {
            mesh.batches[Layer::Model as usize]
                .vertices
                .iter()
                .map(|v| v.pos)
                .collect()
        };
        assert_ne!(positions(&open), positions(&shut));
        assert!(positions(&open).iter().flatten().all(|c| c.is_finite()));
    }

    #[test]
    fn the_screen_book_covers_what_the_real_frames_show() {
        let bounds = |open: f32| {
            let faces = screen_book(open, 0.0);
            let points: Vec<[f32; 2]> = faces.iter().flat_map(|face| face.pos).collect();
            let edge = |axis: usize, pick: fn(f32, f32) -> f32| {
                points.iter().map(|p| p[axis]).reduce(pick).unwrap()
            };
            [
                edge(0, f32::min),
                edge(0, f32::max),
                edge(1, f32::min),
                edge(1, f32::max),
            ]
        };
        for (open, real) in [
            (0.0, [25.0, 40.0, 18.0, 43.0]),
            (1.0, [16.5, 49.5, 17.5, 42.5]),
        ] {
            let ours = bounds(open);
            for (a, b) in ours.into_iter().zip(real) {
                assert!(
                    (a - b).abs() < 1.6,
                    "open {open}: {ours:?} against {real:?}"
                );
            }
        }
    }

    /// The book of the screen with its pages at rest, as in the real frames.
    fn screen_book(open: f32, time: f32) -> Vec<ScreenBookFace> {
        let pose = BookPose {
            open,
            flip_left: 0.1,
            flip_right: 0.9,
            time,
        };
        let mut faces = Vec::new();
        gui_book_faces((33.0, 31.0), 40.0, &pose, &mut faces);
        faces
    }

    #[test]
    fn the_screen_book_lies_still() {
        let places = |time| screen_book(1.0, time).into_iter().map(|face| face.pos);
        assert!(places(0.0).eq(places(77.0)));
    }

    /// The left upper corner of the texture rectangles, from the back to the front.
    #[test]
    fn loose_pages_lie_on_an_open_book_and_the_cover_on_a_closed_one() {
        let shown = |open| -> Vec<[f32; 2]> {
            let corner = |face: ScreenBookFace| {
                [0, 1].map(|axis| {
                    let ends = [face.texels[0][axis], face.texels[2][axis]];
                    ends[0].min(ends[1]).floor()
                })
            };
            screen_book(open, 0.0).into_iter().map(corner).collect()
        };
        let mut pages = shown(1.0).split_off(9);
        pages.sort_by(|a, b| a[0].total_cmp(&b[0]));
        assert_eq!(pages, [[24.0, 10.0], [29.0, 10.0]]);
        assert_eq!(shown(0.0).last(), Some(&[22.0, 0.0]));
        assert_eq!(shown(0.24).last(), Some(&[22.0, 0.0]));
    }

    /// Read off the real client's pictures of the open book (oracle run 52340249219).
    #[test]
    fn the_screen_book_is_as_bright_as_the_real_one() {
        let faces = screen_book(1.0, 0.0);
        let shade = |u: f32, v: f32| {
            let holds = |face: &&ScreenBookFace| {
                let inside = |axis: usize, at: f32| {
                    let ends = [face.texels[0][axis], face.texels[2][axis]];
                    ends[0].min(ends[1]) < at && at < ends[0].max(ends[1])
                };
                inside(0, u) && inside(1, v)
            };
            faces.iter().find(holds).map(|face| face.shade)
        };
        for (u, v, real) in [
            (3.0, 5.0, 0.986),
            (26.0, 14.0, 0.988),
            (6.5, 14.0, 0.644),
            (18.5, 14.0, 0.671),
            (3.0, 10.5, 0.395),
        ] {
            let ours = shade(u, v).unwrap();
            assert!((ours - real).abs() < 0.02, "{u} {v}: {ours} against {real}");
        }
    }

    #[test]
    fn flipping_pages_follow_their_flip_value() {
        let mut a = EntityMesh::default();
        let mut b = EntityMesh::default();
        a.gui_book((0.0, 0.0), 40.0, &pose(1.0));
        b.gui_book(
            (0.0, 0.0),
            40.0,
            &BookPose {
                flip_right: 0.1,
                ..pose(1.0)
            },
        );
        let last = |mesh: &EntityMesh| {
            mesh.batches[Layer::Model as usize]
                .vertices
                .iter()
                .map(|v| v.pos)
                .collect::<Vec<_>>()
        };
        assert_ne!(last(&a), last(&b));
    }

    #[test]
    fn the_table_book_floats_above_the_table_and_turns_with_its_yaw() {
        let mut a = EntityMesh::default();
        let mut b = EntityMesh::default();
        let table = Vec3::new(10.0, 64.0, -3.0);
        a.table_book(table, 0.0, &pose(1.0));
        b.table_book(table, 1.0, &pose(1.0));
        let positions = |mesh: &EntityMesh| -> Vec<[f32; 3]> {
            mesh.batches[Layer::Model as usize]
                .vertices
                .iter()
                .map(|v| v.pos)
                .collect()
        };
        assert_eq!(positions(&a).len(), 7 * 6 * 4);
        assert_ne!(positions(&a), positions(&b));
        for [x, y, z] in positions(&a) {
            assert!((x - 10.5).abs() < 0.6 && (z + 2.5).abs() < 0.6);
            assert!(y > 64.3 && y < 65.3, "{y}");
        }
    }
}
