//! Paintings, item frames and experience orbs for the v774 entity pass.
//!
//! Nothing here carries Mojang data: the item frame boxes come from the
//! jar's `models/block/template_item_frame.json` at runtime
//! ([`FrameModel::from_json`]), the painting and orb sprites from the jar's
//! textures, and the sizes of the other parts from measurements of the real
//! client (see the 1.21.11 checklist, section 4).
//!
//! Directions are the protocol's: 0 down, 1 up, 2 north, 3 south, 4 west,
//! 5 east. A hanging entity's position is the centre of its thin box, so
//! every shape here is built around that point.

use glam::{Mat4, Vec3};
use serde_json::Value;

use super::mob_models::MobQuad;

/// Half the depth of a painting or frame box (1/16 block).
const HALF_DEPTH: f32 = 1.0 / 32.0;
/// Where the item of a frame sits in front of the box centre.
const FRAME_ITEM_LIFT: f32 = 1.0 / 32.0;
/// How opaque the orb is drawn (measured: the stone behind shows through).
pub const ORB_ALPHA: f32 = 0.5;
/// Experience orb size in blocks.
pub const ORB_SIZE: f32 = 0.3;
/// Experience orb height of its centre above the entity position's base.
pub const ORB_LIFT: f32 = 0.1;
/// Texels of one icon of `experience_orb.png`.
pub const ORB_ICON: u32 = 16;
/// Size of `experience_orb.png`.
pub const ORB_TEX_SIZE: [u32; 2] = [64, 64];
/// Size of the cell that holds the frame wood next to the frame back.
pub const FRAME_TEX_SIZE: [u32; 2] = [32, 16];
/// Size of `painting/back.png`.
pub const PAINTING_BACK_SIZE: [u32; 2] = [16, 16];

/// The unit vector a direction id points to (north is -Z).
pub fn facing_vector(direction: i32) -> Vec3 {
    match direction {
        0 => Vec3::NEG_Y,
        1 => Vec3::Y,
        3 => Vec3::Z,
        4 => Vec3::NEG_X,
        5 => Vec3::X,
        _ => Vec3::NEG_Z,
    }
}

/// Turns a shape built facing north (-Z) to face `direction`. What hangs from a ceiling has its top
/// to the south, what lies on a floor to the north (`1.21.11-shots-frame-items/04_sides`).
pub fn facing_rotation(direction: i32) -> Mat4 {
    let half_turn = Mat4::from_rotation_z(std::f32::consts::PI);
    match direction {
        0 => Mat4::from_rotation_x(-std::f32::consts::FRAC_PI_2) * half_turn,
        1 => Mat4::from_rotation_x(std::f32::consts::FRAC_PI_2) * half_turn,
        3 => Mat4::from_rotation_y(std::f32::consts::PI),
        4 => Mat4::from_rotation_y(std::f32::consts::FRAC_PI_2),
        5 => Mat4::from_rotation_y(-std::f32::consts::FRAC_PI_2),
        _ => Mat4::IDENTITY,
    }
}

fn quad(corners: [Vec3; 4], uvs: [[f32; 2]; 4]) -> MobQuad {
    let normal = (corners[3] - corners[0])
        .cross(corners[2] - corners[0])
        .normalize_or_zero();
    MobQuad {
        corners,
        uvs,
        normal,
        part: "hanging",
        overlay: false,
        translucent: false,
    }
}

const FULL_UV: [[f32; 2]; 4] = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];

/// The painting's picture: a quad for each of its `width` x `height` blocks, uv over the
/// whole texture, in front of the box centre at `center`. `back` gets the
/// back and the four edges, uv over the 16 x 16 back texture. Both
/// vectors are cleared first. Wall paintings only (direction 2 to 5).
pub fn painting_quads(
    center: Vec3,
    direction: i32,
    width: f32,
    height: f32,
    front: &mut Vec<MobQuad>,
    back: &mut Vec<MobQuad>,
) {
    front.clear();
    back.clear();
    if !(2..=5).contains(&direction) || !(width > 0.0 && height > 0.0) {
        return;
    }
    let m = Mat4::from_translation(center) * facing_rotation(direction);
    let (hw, hh, d) = (width / 2.0, height / 2.0, HALF_DEPTH);
    let p = |x: f32, y: f32, z: f32| m.transform_point3(Vec3::new(x, y, z));
    // Seen from the front (looking +Z), +X is on the left. Every block of it is lit by itself, and
    // the wood behind it starts anew with each (`1.21.11-shots-hanging/00_walls`).
    let (columns, rows) = (
        width.round().max(1.0) as u16,
        height.round().max(1.0) as u16,
    );
    // The edges show the outermost texels of the wood.
    let thin = 2.0 * d;
    let across = [[0.0, 0.0], [1.0, 0.0], [1.0, thin], [0.0, thin]];
    let down = [[0.0, 0.0], [thin, 0.0], [thin, 1.0], [0.0, 1.0]];
    for row in 0..rows {
        for column in 0..columns {
            let [u0, u1] = [column, column + 1].map(|c| f32::from(c) / f32::from(columns));
            let [v0, v1] = [row, row + 1].map(|r| f32::from(r) / f32::from(rows));
            let ([x0, x1], [y0, y1]) = (
                [u0, u1].map(|u| hw - u * width),
                [v0, v1].map(|v| hh - v * height),
            );
            front.push(quad(
                [p(x0, y0, -d), p(x1, y0, -d), p(x1, y1, -d), p(x0, y1, -d)],
                [[u0, v0], [u1, v0], [u1, v1], [u0, v1]],
            ));
            back.push(quad(
                [p(x1, y0, d), p(x0, y0, d), p(x0, y1, d), p(x1, y1, d)],
                FULL_UV,
            ));
            if row == 0 {
                let edge = [p(x0, y0, d), p(x1, y0, d), p(x1, y0, -d), p(x0, y0, -d)];
                back.push(quad(edge, across));
            }
            if row + 1 == rows {
                let edge = [p(x0, y1, -d), p(x1, y1, -d), p(x1, y1, d), p(x0, y1, d)];
                back.push(quad(edge, across));
            }
            if column == 0 {
                let edge = [p(x0, y0, d), p(x0, y0, -d), p(x0, y1, -d), p(x0, y1, d)];
                back.push(quad(edge, down));
            }
            if column + 1 == columns {
                let edge = [p(x1, y0, -d), p(x1, y0, d), p(x1, y1, d), p(x1, y1, -d)];
                back.push(quad(edge, down));
            }
        }
    }
}

/// One face of the frame model, in block-model units (0 to 16).
#[derive(Debug, Clone, PartialEq)]
struct FrameFace {
    corners: [[f32; 3]; 4],
    /// Texels on a 16 x 16 texture, in the corner order.
    uvs: [[f32; 2]; 4],
    wood: bool,
}

/// The item frame's boxes, read from the jar's model JSON.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct FrameModel {
    faces: Vec<FrameFace>,
}

fn numbers<const N: usize>(value: &Value) -> Option<[f32; N]> {
    let list = value.as_array()?;
    if list.len() != N {
        return None;
    }
    let mut out = [0.0; N];
    for (slot, v) in out.iter_mut().zip(list) {
        *slot = v.as_f64()? as f32;
    }
    Some(out)
}

/// The four corners of a box face seen from outside, top left first.
fn face_corners(name: &str, a: [f32; 3], b: [f32; 3]) -> Option<[[f32; 3]; 4]> {
    let ([x0, y0, z0], [x1, y1, z1]) = (a, b);
    Some(match name {
        "north" => [[x1, y1, z0], [x0, y1, z0], [x0, y0, z0], [x1, y0, z0]],
        "south" => [[x0, y1, z1], [x1, y1, z1], [x1, y0, z1], [x0, y0, z1]],
        "west" => [[x0, y1, z0], [x0, y1, z1], [x0, y0, z1], [x0, y0, z0]],
        "east" => [[x1, y1, z1], [x1, y1, z0], [x1, y0, z0], [x1, y0, z1]],
        "up" => [[x0, y1, z0], [x1, y1, z0], [x1, y1, z1], [x0, y1, z1]],
        "down" => [[x0, y0, z1], [x1, y0, z1], [x1, y0, z0], [x0, y0, z0]],
        _ => return None,
    })
}

impl FrameModel {
    /// Reads the `elements` of a model JSON whose textures are `#wood` and
    /// `#back`. Anything else in the file is ignored; a file with no usable
    /// element gives `None`.
    pub fn from_json(bytes: &[u8]) -> Option<Self> {
        let root: Value = serde_json::from_slice(bytes).ok()?;
        let mut faces = Vec::new();
        for element in root.get("elements")?.as_array()? {
            let (Some(from), Some(to)) = (
                element.get("from").and_then(numbers::<3>),
                element.get("to").and_then(numbers::<3>),
            ) else {
                continue;
            };
            let Some(list) = element.get("faces").and_then(Value::as_object) else {
                continue;
            };
            for (name, face) in list {
                let Some(corners) = face_corners(name, from, to) else {
                    continue;
                };
                let Some([u0, v0, u1, v1]) = face.get("uv").and_then(numbers::<4>) else {
                    continue;
                };
                let wood = match face.get("texture").and_then(Value::as_str) {
                    Some("#wood") => true,
                    Some("#back") => false,
                    _ => continue,
                };
                faces.push(FrameFace {
                    corners,
                    uvs: [[u0, v0], [u1, v0], [u1, v1], [u0, v1]],
                    wood,
                });
            }
        }
        (!faces.is_empty()).then_some(Self { faces })
    }

    pub fn is_empty(&self) -> bool {
        self.faces.is_empty()
    }

    /// Pushes the frame around the box centre `center`, facing `direction`,
    /// into one list. The texture cell holds the wood at x 0 to 16 and the
    /// back at x 16 to 32 ([`FRAME_TEX_SIZE`]). The model is made for a
    /// frame facing north whose box is the 1/16 thick slab at the south edge
    /// of its block. Clears `out` first.
    pub fn quads(&self, center: Vec3, direction: i32, out: &mut Vec<MobQuad>) {
        out.clear();
        let m = Mat4::from_translation(center) * facing_rotation(direction);
        let origin = Vec3::new(0.5, 0.5, 15.5 / 16.0);
        for face in &self.faces {
            let corners = face
                .corners
                .map(|c| m.transform_point3(Vec3::from(c) / 16.0 - origin));
            let shift = if face.wood { 0.0 } else { 16.0 };
            let uvs = face.uvs.map(|[u, v]| {
                [
                    (u + shift) / FRAME_TEX_SIZE[0] as f32,
                    v / FRAME_TEX_SIZE[1] as f32,
                ]
            });
            out.push(quad(corners, uvs));
        }
    }
}

/// The matrix that places a unit-cube item model (0 to 1 on every axis) in a
/// frame: half a block big, centred on the box, a little in front of it,
/// turned about the facing axis by `rotation` eighths of a turn. Without the frame around it the
/// middle of the item lies on the wall (`1.21.11-shots-frame-items/01_invisible`).
pub fn frame_item_matrix(
    center: Vec3,
    direction: i32,
    rotation: i32,
    scale: f32,
    framed: bool,
) -> Mat4 {
    let lift = if framed { FRAME_ITEM_LIFT } else { -HALF_DEPTH };
    let turn = Mat4::from_rotation_z(rotation.rem_euclid(8) as f32 * std::f32::consts::FRAC_PI_4);
    Mat4::from_translation(center)
        * facing_rotation(direction)
        * Mat4::from_translation(Vec3::new(0.0, 0.0, -lift))
        * turn
        * Mat4::from_rotation_y(std::f32::consts::PI)
        * Mat4::from_scale(Vec3::splat(scale))
        * Mat4::from_translation(Vec3::splat(-0.5))
}

/// Where the picture of a map in a frame sits in front of the box centre: just in front of the
/// map frame's front face (at 1/32 of a block).
const FRAME_MAP_LIFT: f32 = FRAME_ITEM_LIFT + 1.0 / 256.0;

/// The matrix that takes a map's own space (128 x 128 pixels, x right, y up, z toward the viewer)
/// to a frame: one block big, centred on the box, turned about the facing axis by `rotation`
/// quarter turns (a map turns by `rotation % 4`, not in eighths). Without the frame it is as much
/// further back as an item is.
pub fn frame_map_matrix(center: Vec3, direction: i32, rotation: i32, framed: bool) -> Mat4 {
    let back = if framed {
        0.0
    } else {
        FRAME_ITEM_LIFT + HALF_DEPTH
    };
    let turn = Mat4::from_rotation_z((rotation.rem_euclid(4) as f32) * std::f32::consts::FRAC_PI_2);
    Mat4::from_translation(center)
        * facing_rotation(direction)
        * Mat4::from_translation(Vec3::new(0.0, 0.0, back - FRAME_MAP_LIFT))
        * turn
        * Mat4::from_rotation_y(std::f32::consts::PI)
        * Mat4::from_scale(Vec3::splat(1.0 / 128.0))
        * Mat4::from_translation(Vec3::new(-64.0, -64.0, 0.0))
}

/// The icon of an orb by its value (public wiki table "Experience orb").
pub fn orb_icon(value: i32) -> u32 {
    match value {
        2477.. => 10,
        1237..=2476 => 9,
        617..=1236 => 8,
        307..=616 => 7,
        149..=306 => 6,
        73..=148 => 5,
        37..=72 => 4,
        17..=36 => 3,
        7..=16 => 2,
        3..=6 => 1,
        _ => 0,
    }
}

/// The pulsing orb tint at `age` ticks: green to yellow, one pulse in 4 pi ticks (measured: the
/// real client's red peaks every 12 ticks in `obj_orb_t`).
pub fn orb_tint(age: f32) -> [f32; 3] {
    let t = age / 2.0;
    [(t.sin() + 1.0) * 0.5, 1.0, ((t + 4.1887).sin() + 1.0) * 0.1]
}

/// A camera facing orb sprite; `right` and `up` are the camera's axes.
/// `center` is the middle of the sprite. Clears `out` first.
pub fn orb_quad(center: Vec3, right: Vec3, up: Vec3, value: i32, out: &mut Vec<MobQuad>) {
    out.clear();
    let icon = orb_icon(value);
    let (col, row) = (icon % 4, icon / 4);
    let (w, h) = (ORB_TEX_SIZE[0] as f32, ORB_TEX_SIZE[1] as f32);
    let (u0, v0) = ((col * ORB_ICON) as f32 / w, (row * ORB_ICON) as f32 / h);
    let (u1, v1) = (u0 + ORB_ICON as f32 / w, v0 + ORB_ICON as f32 / h);
    let (r, u) = (right * (ORB_SIZE / 2.0), up * (ORB_SIZE / 2.0));
    let corners = [
        center - r + u,
        center + r + u,
        center + r - u,
        center - r - u,
    ];
    let mut q = quad(corners, [[u0, v0], [u1, v0], [u1, v1], [u0, v1]]);
    // Orbs are not shaded by direction.
    q.normal = Vec3::Y;
    q.translucent = true;
    out.push(q);
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEMPLATE: &str = r##"{"elements":[
        {"from":[3,3,15.5],"to":[13,13,16],"faces":{
            "north":{"uv":[3,3,13,13],"texture":"#back"},
            "south":{"uv":[3,3,13,13],"texture":"#back"}}},
        {"from":[2,2,15],"to":[14,3,16],"faces":{
            "up":{"uv":[2,15,14,16],"texture":"#wood"},
            "bogus":{"uv":[0,0,1,1],"texture":"#wood"}}}]}"##;

    fn centre(quads: &[MobQuad]) -> Vec3 {
        let sum: Vec3 = quads.iter().flat_map(|q| q.corners).sum();
        sum / (quads.len() * 4) as f32
    }

    #[test]
    fn directions_turn_north_shapes_to_face_them() {
        for d in 0..6 {
            let turned = facing_rotation(d).transform_vector3(Vec3::NEG_Z);
            assert!((turned - facing_vector(d)).length() < 1e-5, "{d}: {turned}");
        }
    }

    #[test]
    fn a_painting_faces_out_and_is_as_big_as_its_variant() {
        let (mut front, mut back) = (Vec::new(), Vec::new());
        let at = Vec3::new(10.0, 20.0, 30.0);
        for d in 2..6 {
            painting_quads(at, d, 4.0, 2.0, &mut front, &mut back);
            assert_eq!((front.len(), back.len()), (8, 8 + 12));
            let (f, last) = (&front[0], &front[7]);
            assert!((f.normal - facing_vector(d)).length() < 1e-5, "{d}");
            assert!((centre(&front) - (at + facing_vector(d) * HALF_DEPTH)).length() < 1e-5);
            let top = f.corners[0].y - last.corners[3].y;
            assert!((top - 2.0).abs() < 1e-5);
            let across = (f.corners[0] - front[3].corners[1]).length();
            assert!((across - 4.0).abs() < 1e-5);
            assert_eq!((f.uvs[2], last.uvs[0]), ([0.25, 0.5], [0.75, 0.5]));
            for q in front.iter().chain(&back) {
                let c = q.corners;
                let n = (c[3] - c[0]).cross(c[2] - c[0]);
                assert!(n.dot(q.normal) > 0.0);
            }
        }
        painting_quads(at, 1, 1.0, 1.0, &mut front, &mut back);
        assert!(front.is_empty() && back.is_empty(), "no ceiling paintings");
        painting_quads(at, 2, f32::NAN, 1.0, &mut front, &mut back);
        assert!(front.is_empty());
    }

    #[test]
    fn a_painting_reads_left_to_right_as_seen_from_the_front() {
        let (mut front, mut back) = (Vec::new(), Vec::new());
        // Facing north the viewer looks +Z, so the texture's left edge is at +X.
        painting_quads(Vec3::ZERO, 2, 2.0, 1.0, &mut front, &mut back);
        let (left, right) = (&front[0], &front[1]);
        assert!(left.corners[0].x > 0.0 && left.uvs[0][0] == 0.0);
        assert!(right.corners[1].x < 0.0 && right.uvs[1][0] == 1.0);
    }

    #[test]
    fn the_frame_model_is_read_from_json_and_skips_what_it_cannot_use() {
        let model = FrameModel::from_json(TEMPLATE.as_bytes()).unwrap();
        assert_eq!(model.faces.len(), 3);
        assert!(FrameModel::from_json(b"{}").is_none());
        assert!(FrameModel::from_json(b"not json").is_none());
        let mut out = Vec::new();
        model.quads(Vec3::new(5.0, 5.0, 5.0), 2, &mut out);
        assert_eq!(out.len(), 3);
        // The back plate faces north (-Z) and sits half a texel behind the box centre.
        assert!(
            (out[0].normal - Vec3::NEG_Z).length() < 1e-5,
            "{:?}",
            out[0]
        );
        assert!(out[0].corners.iter().all(|c| (c.z - 5.0).abs() < 1e-4));
        // Back texels sit in the right half of the cell.
        assert!(out[0].uvs[0][0] >= 0.5 && out[2].uvs[0][0] < 0.5);
        let mut south = Vec::new();
        model.quads(Vec3::ZERO, 3, &mut south);
        assert!((south[0].normal - Vec3::Z).length() < 1e-5);
    }

    #[test]
    fn frames_on_floors_and_ceilings_have_their_tops_north_and_south() {
        for (direction, front, top) in [
            (0, Vec3::NEG_Y, Vec3::Z),
            (1, Vec3::Y, Vec3::NEG_Z),
            (2, Vec3::NEG_Z, Vec3::Y),
            (3, Vec3::Z, Vec3::Y),
            (4, Vec3::NEG_X, Vec3::Y),
            (5, Vec3::X, Vec3::Y),
        ] {
            let turn = facing_rotation(direction);
            assert!((turn.transform_vector3(Vec3::NEG_Z) - front).length() < 1e-5);
            assert!((turn.transform_vector3(Vec3::Y) - top).length() < 1e-5);
        }
    }

    #[test]
    fn items_in_a_frame_sit_in_front_of_the_back_and_turn_by_eighths() {
        let m = frame_item_matrix(Vec3::ZERO, 2, 0, 0.5, true);
        let c = m.transform_point3(Vec3::splat(0.5));
        assert!(c.x.abs() < 1e-5 && c.y.abs() < 1e-5 && c.z < 0.0, "{c}");
        let bare = frame_item_matrix(Vec3::ZERO, 2, 0, 0.5, false);
        let on_the_wall = bare.transform_point3(Vec3::splat(0.5));
        assert!((on_the_wall - Vec3::Z * HALF_DEPTH).length() < 1e-5);
        let turned = frame_item_matrix(Vec3::ZERO, 2, 2, 0.5, true);
        let a = m.transform_vector3(Vec3::X);
        let b = turned.transform_vector3(Vec3::X);
        assert!((a.dot(b)).abs() < 1e-4, "two eighths is a quarter turn");
        // Seen from the front, the right side of the item comes to the bottom.
        let right = Vec3::NEG_X;
        let shown = turned.transform_vector3(Vec3::X).normalize();
        assert!((a.normalize() - right).length() < 1e-4 && (shown - Vec3::NEG_Y).length() < 1e-4);
        let wrapped = frame_item_matrix(Vec3::ZERO, 2, 8, 0.5, true);
        assert!((wrapped.transform_vector3(Vec3::X) - a).length() < 1e-5);
    }

    #[test]
    fn orbs_pick_icons_by_value_and_pulse_between_yellow_and_green() {
        assert_eq!(orb_icon(0), 0);
        assert_eq!(orb_icon(5), 1);
        assert_eq!(orb_icon(20), 3);
        assert_eq!(orb_icon(100), 5);
        assert_eq!(orb_icon(i32::MAX), 10);
        assert_eq!(orb_icon(-4), 0);
        let mut low = f32::MAX;
        let mut high = f32::MIN;
        for age in 0..200 {
            let t = orb_tint(age as f32);
            low = low.min(t[0]);
            high = high.max(t[0]);
            assert_eq!(t[1], 1.0);
        }
        assert!(low < 0.05 && high > 0.95);
    }

    #[test]
    fn an_orb_is_a_square_facing_the_camera() {
        let mut out = Vec::new();
        orb_quad(Vec3::new(0.0, 1.0, 0.0), Vec3::X, Vec3::Y, 20, &mut out);
        assert_eq!(out.len(), 1);
        let q = &out[0];
        assert!((centre(&out) - Vec3::Y).length() < 1e-5);
        assert!(((q.corners[1] - q.corners[0]).length() - ORB_SIZE).abs() < 1e-5);
        // Icon 3 is the fourth of the first row.
        assert!((q.uvs[0][0] - 48.0 / 64.0).abs() < 1e-6 && q.uvs[0][1] == 0.0);
    }
}
