//! Shot and thrown objects with a model of their own: wind charges, wither skulls, shulker
//! bullets, llama spit, evoker fangs, the dragon fireball, the fishing bobber and its line.
//!
//! Box sizes and texture places are read from the box nets in the player's textures. Poses come
//! from the matrices and frames of the real 1.21.11 client (`1.21.11-shots-thrown`, run
//! 51201637343, and `1.21.11-shots-thrown-more`, run 51203850660, `1.21.11-shots-thrown-line`, run 51205283107); each number says how it was
//! found where it stands.

use std::f32::consts::{FRAC_PI_2, PI};

use glam::{Mat4, Vec3};

use super::mob_models::{MobQuad, push_cube};
use crate::mob_parts::{Cube, c};

pub const WIND_CHARGE_TEXTURE: &str =
    "assets/minecraft/textures/entity/projectiles/wind_charge.png";
pub const DRAGON_FIREBALL_TEXTURE: &str =
    "assets/minecraft/textures/entity/enderdragon/dragon_fireball.png";
pub const SKULL_TEXTURE: &str = "assets/minecraft/textures/entity/wither/wither.png";
pub const BLUE_SKULL_TEXTURE: &str =
    "assets/minecraft/textures/entity/wither/wither_invulnerable.png";
pub const BULLET_TEXTURE: &str = "assets/minecraft/textures/entity/shulker/spark.png";
pub const SPIT_TEXTURE: &str = "assets/minecraft/textures/entity/llama/spit.png";
pub const FANGS_TEXTURE: &str = "assets/minecraft/textures/entity/illager/evoker_fangs.png";
pub const BOBBER_TEXTURE: &str = "assets/minecraft/textures/entity/fishing_hook.png";

/// Size of the skull textures, and of the bullet, spit, fangs and (single) wind textures.
pub const SKULL_TEX_SIZE: [u32; 2] = [64, 64];
pub const SMALL_TEX_SIZE: [u32; 2] = [64, 32];
/// The wind texture as it lies in the sheet: twice side by side, so that it can scroll through a
/// whole width without leaving its cell.
pub const WIND_CELL_SIZE: [u32; 2] = [128, 32];

const fn texel([width, height]: [u32; 2]) -> [f32; 2] {
    [1.0 / width as f32, 1.0 / height as f32]
}

/// The core and the two open rings of a wind charge. The rows of the texture that are not empty
/// give the heights (4 and 2 texels) and where the nets start; ring widths of 6 and 8 left 5 % of
/// the picture unexplained over five frames, 8 and 6 left 30 %.
static WIND_CORE: Cube = c([0.0, 0.0], [-2.0; 3], [4.0; 3]);
static WIND_RINGS: [Cube; 2] = [
    c([15.0, 20.0], [-4.0, -1.0, -4.0], [8.0, 2.0, 8.0]),
    c([0.0, 9.0], [-3.0, -2.0, -3.0], [6.0, 4.0, 6.0]),
];
/// Degrees a tick the rings turn; the core turns as fast the other way.
const WIND_SPIN: f32 = 16.0;
/// Texture widths the wind moves in a tick (10, 12, 17, 20 and 23 of 64 texels at the ages 5.34,
/// 6.12, 8.58, 10.34 and 11.86).
const WIND_SCROLL: f32 = 0.03;

/// The skull of a wither: the lower of the texture's three heads (it has the white eyes the frames
/// show).
static SKULL: Cube = c([0.0, 35.0], [-4.0, -8.0, -4.0], [8.0; 3]);

static BULLET: [Cube; 3] = [
    c([0.0, 0.0], [-4.0, -4.0, -1.0], [8.0, 8.0, 2.0]),
    c([0.0, 10.0], [-1.0, -4.0, -4.0], [2.0, 8.0, 8.0]),
    c([20.0, 0.0], [-4.0, -1.0, -4.0], [8.0, 2.0, 8.0]),
];
/// Height of a bullet's and a spit's middle above their position.
const RAISED: f32 = 0.15;
const BULLET_SCALE: f32 = 0.5;
/// The halo: the bullet once more, this much larger and this opaque.
const HALO_SCALE: f32 = 1.5;
pub const HALO_ALPHA: f32 = 38.0 / 255.0;

/// Seven drops: one in the middle, three a gap away and three touching it.
static SPIT: [Cube; 7] = [
    c([0.0, 0.0], [-4.0, 0.0, 0.0], [2.0; 3]),
    c([0.0, 0.0], [0.0, -4.0, 0.0], [2.0; 3]),
    c([0.0, 0.0], [0.0, 0.0, -4.0], [2.0; 3]),
    c([0.0, 0.0], [0.0, 0.0, 0.0], [2.0; 3]),
    c([0.0, 0.0], [2.0, 0.0, 0.0], [2.0; 3]),
    c([0.0, 0.0], [0.0, 2.0, 0.0], [2.0; 3]),
    c([0.0, 0.0], [0.0, 0.0, 2.0], [2.0; 3]),
];

static FANGS_BASE: Cube = c([0.0, 0.0], [-5.0, 0.0, -5.0], [10.0, 12.0, 10.0]);
static FANGS_JAW: Cube = c([40.0, 0.0], [0.0, 0.0, 0.0], [4.0, 14.0, 8.0]);
/// Where the jaws' hinge lies from the middle of the base, in texels.
const JAW_HINGE: [f32; 2] = [1.5, -4.0];
/// Ground level in the fangs' model, in blocks (the recorded matrices' offset).
const FANGS_GROUND: f32 = 1.501;
/// The base's top in texels (24 is the ground) at `t` ticks: `START - LINEAR t - SWING sin(RATE t)`.
/// A free fit to the 17 frames `t14` to `t30` gave 28.001, 0.3686, 7.093 and 0.1358 with 0.02
/// texels left; the rounded numbers here leave 0.03.
const FANGS_START: f32 = 28.0;
const FANGS_LINEAR: f32 = 0.36;
const FANGS_SWING: f32 = 7.2;
const FANGS_RATE: f32 = 0.135;
/// The angle the jaws open to, and the ticks until they are shut.
const JAW_OPEN: f32 = 0.35 * PI;
const JAW_SHUT: f32 = 10.0;
/// Ticks after the bite starts at which the fangs begin to shrink and at which they are gone.
const FANGS_SHRINK: f32 = 18.0;
const FANGS_GONE: f32 = 20.0;

/// The turn of something that always faces the camera: x to the right, y up and z out of the
/// picture. `forward` is where the camera looks and `right` its right.
pub fn facing(right: Vec3, forward: Vec3) -> Mat4 {
    let back = -forward;
    Mat4::from_cols(
        right.extend(0.0),
        back.cross(right).extend(0.0),
        back.extend(0.0),
        glam::Vec4::W,
    )
}

fn at(position: Vec3) -> Mat4 {
    Mat4::from_translation(position)
}

/// A wind charge at `age` ticks. Its quads are see-through, unshaded and seen from both sides, in the
/// order the real client blends them: the one with the farthest middle first (drawn part by part
/// they are 2 to 5 times as far from its frames).
pub fn wind_charge_quads(position: Vec3, eye: Vec3, age: f32, out: &mut Vec<MobQuad>) {
    out.clear();
    let spin = (age * WIND_SPIN).rem_euclid(360.0).to_radians();
    let uv = texel(WIND_CELL_SIZE);
    let core = at(position) * Mat4::from_rotation_y(-spin);
    push_cube(out, core, &WIND_CORE, uv, "core", false, true);
    let turned = at(position) * Mat4::from_rotation_y(spin);
    for ring in &WIND_RINGS {
        push_cube(out, turned, ring, uv, "ring", false, true);
    }
    // The rings' tops and bottoms are empty rows of the texture.
    out.retain(|quad| quad.part == "core" || quad.normal.y.abs() < 0.5);
    let scroll = (age * WIND_SCROLL).rem_euclid(1.0) * 0.5;
    for quad in out.iter_mut() {
        for corner in &mut quad.uvs {
            corner[0] += scroll;
        }
        // Straight up is a fully lit normal, which leaves the light of the place alone.
        let [a, b, c, d] = quad.corners;
        if (d - a).cross(c - a).dot(eye - a) < 0.0 {
            let [ua, ub, uc, ud] = quad.uvs;
            quad.corners = [b, a, d, c];
            quad.uvs = [ub, ua, ud, uc];
        }
        quad.normal = Vec3::Y;
    }
    let distance = |quad: &MobQuad| {
        let middle = quad.corners.iter().sum::<Vec3>() / 4.0;
        middle.distance_squared(eye)
    };
    out.sort_unstable_by(|a, b| distance(b).total_cmp(&distance(a)));
}

/// A flying wither skull; `yaw` and `pitch` are the entity's own angles in degrees.
pub fn skull_quads(position: Vec3, yaw: f32, pitch: f32, out: &mut Vec<MobQuad>) {
    out.clear();
    let m = at(position)
        * Mat4::from_scale(Vec3::new(-1.0, -1.0, 1.0))
        * Mat4::from_rotation_y(yaw.to_radians())
        * Mat4::from_rotation_x(pitch.to_radians());
    push_cube(out, m, &SKULL, texel(SKULL_TEX_SIZE), "skull", false, false);
}

/// How a shulker bullet tumbles at `age` ticks. Found by a search over all orders of three turns
/// that each swing as a sine, from random starts, on 39 recorded matrices: only this one fits, and
/// it leaves 1e-7.
fn bullet_turn(age: f32) -> Mat4 {
    Mat4::from_rotation_y((age * 0.1).sin() * PI)
        * Mat4::from_rotation_x((age * 0.1).cos() * PI)
        * Mat4::from_rotation_z((age * 0.15).sin() * 2.0 * PI)
}

/// A shulker bullet, or with `halo` the larger see-through one around it.
pub fn bullet_quads(
    position: Vec3,
    yaw: f32,
    pitch: f32,
    age: f32,
    halo: bool,
    out: &mut Vec<MobQuad>,
) {
    out.clear();
    let scale = if halo {
        BULLET_SCALE * HALO_SCALE
    } else {
        BULLET_SCALE
    };
    let m = at(position + Vec3::Y * RAISED)
        * bullet_turn(age)
        * Mat4::from_scale(Vec3::new(-scale, -scale, scale))
        * Mat4::from_rotation_y(yaw.to_radians())
        * Mat4::from_rotation_x(pitch.to_radians());
    for cube in &BULLET {
        push_cube(out, m, cube, texel(SMALL_TEX_SIZE), "bullet", false, halo);
    }
}

/// A llama's spit; `yaw` and `pitch` are the entity's own angles in degrees.
pub fn spit_quads(position: Vec3, yaw: f32, pitch: f32, out: &mut Vec<MobQuad>) {
    out.clear();
    let m = at(position + Vec3::Y * RAISED)
        * Mat4::from_rotation_y((yaw - 90.0).to_radians())
        * Mat4::from_rotation_z(pitch.to_radians());
    for cube in &SPIT {
        push_cube(out, m, cube, texel(SMALL_TEX_SIZE), "spit", false, false);
    }
}

/// Evoker fangs `ticks` after their bite started; empty before and after it.
pub fn fangs_quads(position: Vec3, yaw: f32, ticks: f32, out: &mut Vec<MobQuad>) {
    out.clear();
    if !(0.0..FANGS_GONE).contains(&ticks) {
        return;
    }
    let size = ((FANGS_GONE - ticks) / (FANGS_GONE - FANGS_SHRINK)).min(1.0);
    let top = FANGS_START - FANGS_LINEAR * ticks - FANGS_SWING * (FANGS_RATE * ticks).sin();
    let shut = (ticks / JAW_SHUT).min(1.0);
    let open = JAW_OPEN * (1.0 - shut * shut * shut);
    let model = at(position)
        * Mat4::from_rotation_y((90.0 - yaw).to_radians())
        * Mat4::from_scale(Vec3::new(-size, -size, size))
        * at(Vec3::Y * (top / 16.0 - FANGS_GROUND));
    let jaw =
        at(Vec3::new(JAW_HINGE[0], 0.0, JAW_HINGE[1]) / 16.0) * Mat4::from_rotation_z(PI - open);
    let uv = texel(SMALL_TEX_SIZE);
    push_cube(out, model, &FANGS_BASE, uv, "base", false, false);
    push_cube(out, model * jaw, &FANGS_JAW, uv, "jaw", false, false);
    let opposite = model * Mat4::from_rotation_y(PI) * jaw;
    push_cube(out, opposite, &FANGS_JAW, uv, "jaw", false, false);
}

/// A whole texture on a square of `size` blocks that faces the camera, its lower left corner at
/// `corner` of that size from `position`. Lit like something that points up.
fn sprite(position: Vec3, face: Mat4, size: f32, corner: [f32; 2], out: &mut Vec<MobQuad>) {
    out.clear();
    let m = at(position) * face * Mat4::from_scale(Vec3::splat(size));
    let [x, y] = corner;
    let up = face.transform_vector3(Vec3::Y);
    out.push(MobQuad {
        corners: [[x, y + 1.0], [x + 1.0, y + 1.0], [x + 1.0, y], [x, y]]
            .map(|[x, y]| m.transform_point3(Vec3::new(x, y, 0.0))),
        uvs: [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]],
        normal: up,
        part: "sprite",
        overlay: false,
        translucent: false,
    });
}

/// The ender dragon's fireball. `face` is [`facing`].
pub fn dragon_fireball_quads(position: Vec3, face: Mat4, out: &mut Vec<MobQuad>) {
    sprite(position, face, 2.0, [-0.5, -0.25], out);
}

/// A fishing bobber. `face` is [`facing`].
pub fn bobber_quads(position: Vec3, face: Mat4, out: &mut Vec<MobQuad>) {
    sprite(position, face, 0.5, [-0.5, -0.5], out);
}

/// The pose of an item that is shot or thrown: it faces the camera at `scale`; a rocket fired at
/// an `angle` lies on its back. The item's own ground display goes on top.
pub fn shot_item_pose(position: Vec3, face: Mat4, scale: f32, angled: bool) -> Mat4 {
    let lie = if angled {
        Mat4::from_rotation_x(-FRAC_PI_2)
    } else {
        Mat4::IDENTITY
    };
    at(position) * face * Mat4::from_scale(Vec3::splat(scale)) * lie
}

/// Size of a fireball's item to a thrown item's: the ghast's and the blaze's.
pub const FIREBALL_SCALE: f32 = 3.0;
pub const SMALL_FIREBALL_SCALE: f32 = 0.75;

/// Degrees a tick the item in an ominous item spawner turns, and the ticks it takes to grow.
const SPAWNER_SPIN: f32 = 40.0;
const SPAWNER_GROWTH: f32 = 50.0;

/// The pose of the item in an ominous item spawner; the item's own ground display goes on top.
pub fn spawner_item_pose(position: Vec3, age: f32) -> Mat4 {
    let scale = (age / SPAWNER_GROWTH).clamp(0.0, 1.0);
    at(position)
        * Mat4::from_rotation_y((age * SPAWNER_SPIN).rem_euclid(360.0).to_radians())
        * Mat4::from_scale(Vec3::splat(scale))
}

/// Straight pieces a fishing line is drawn with.
const LINE_PIECES: usize = 16;
/// The line's width in pixels, measured in windows 480 pixels high.
const LINE_WIDTH: f32 = 2.5;
/// The line starts this far above the bobber's position.
const LINE_START: f32 = 0.25;
/// Nothing nearer than this many blocks in front of the camera is drawn.
const LINE_NEAR: f32 = 0.05;

/// The camera a fishing line is drawn for. The line is as wide on the screen near by as far away.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LineView {
    pub eye: Vec3,
    pub right: Vec3,
    pub up: Vec3,
    pub forward: Vec3,
    /// Vertical field of view in degrees.
    pub fov: f32,
    /// Size of the picture in pixels.
    pub size: [f32; 2],
}

impl LineView {
    fn half_height(&self) -> f32 {
        (self.fov.clamp(1.0, 170.0).to_radians() * 0.5).tan()
    }

    /// A point given in the camera's own axes (right, up, forward).
    fn world(&self, v: Vec3) -> Vec3 {
        self.eye + self.right * v.x + self.up * v.y + self.forward * v.z
    }
}

/// Where the player's own line ends in first person: a fixed point of the picture, half way to
/// its side and a little under its middle (650, 264 of 854 x 480 at the fields of view 50, 70 and
/// 100), at the depth the bend of the line gives (0.96, 0.69 and 0.48 blocks).
const OWN_END: [f32; 2] = [0.522, -0.1];
const OWN_DEPTH: f32 = 48.0;
/// How far a swing turns that point about the eye, sideways and then up, in radians (fitted to
/// seven frames of one swing, `e_swing`).
const OWN_SWING: [f32; 2] = [0.453, 0.574];

/// The end of the player's own line in first person, `side` 1 for a rod in the right hand and -1 for
/// the left; `swing` runs from 0 to 1 over a swing of the arm.
pub fn own_line_end(view: &LineView, side: f32, swing: f32) -> Vec3 {
    let half = view.half_height();
    let depth = OWN_DEPTH / view.fov.clamp(1.0, 170.0);
    let aspect = view.size[0] / view.size[1].max(1.0);
    let point = Vec3::new(OWN_END[0] * aspect * half * side, OWN_END[1] * half, 1.0) * depth;
    let reach = (swing.clamp(0.0, 1.0).sqrt() * PI).sin();
    let turned =
        Mat4::from_rotation_x(OWN_SWING[1] * reach) * Mat4::from_rotation_y(-OWN_SWING[0] * reach);
    view.world(turned.transform_point3(point))
}

/// Where the line of a player seen from outside ends, from their feet: beside and in front of the
/// body, below the eyes (six poses of another player, `f_bot_main` and `f_bot_off`, each to a
/// hundredth of a block). `body_yaw` in degrees, `side` as in [`own_line_end`].
pub fn seen_line_end(feet: Vec3, body_yaw: f32, side: f32, sneaking: bool) -> Vec3 {
    let (sin, cos) = body_yaw.to_radians().sin_cos();
    let forward = Vec3::new(-sin, 0.0, cos);
    let right = Vec3::new(-cos, 0.0, -sin);
    let height = if sneaking { 0.6325 } else { 1.17 };
    feet + forward * 0.8 + right * (0.35 * side) + Vec3::Y * height
}

/// A point of the line, 0 at the bobber and 1 at the hand: it goes straight there seen from above
/// and rises ever faster.
fn line_point(start: Vec3, end: Vec3, s: f32) -> Vec3 {
    let d = end - start;
    start + Vec3::new(d.x * s, d.y * (s * s + s) * 0.5, d.z * s)
}

/// The fishing line from the bobber at `bobber` to `end`, as strips that face the camera. All its
/// texture places are 0: it is drawn in plain black.
pub fn fishing_line_quads(bobber: Vec3, end: Vec3, view: &LineView, out: &mut Vec<MobQuad>) {
    out.clear();
    let start = bobber + Vec3::Y * LINE_START;
    let pixel = 2.0 * view.half_height() / view.size[1].max(1.0);
    let depth = |p: Vec3| (p - view.eye).dot(view.forward);
    for piece in 0..LINE_PIECES {
        let mut a = line_point(start, end, piece as f32 / LINE_PIECES as f32);
        let mut b = line_point(start, end, (piece + 1) as f32 / LINE_PIECES as f32);
        let (da, db) = (depth(a), depth(b));
        if da < LINE_NEAR && db < LINE_NEAR {
            continue;
        }
        // Cut off what lies behind the camera, where a width on the screen means nothing.
        if da < LINE_NEAR {
            a = a.lerp(b, (LINE_NEAR - da) / (db - da));
        } else if db < LINE_NEAR {
            b = b.lerp(a, (LINE_NEAR - db) / (da - db));
        }
        // Sideways on the screen: at right angles to the piece's own direction there.
        let screen = |p: Vec3| {
            let v = p - view.eye;
            [v.dot(view.right), v.dot(view.up)].map(|x| x / v.dot(view.forward))
        };
        let ([ax, ay], [bx, by]) = (screen(a), screen(b));
        let across = (view.right * (ay - by) + view.up * (bx - ax)).normalize_or(view.up);
        let half = |p: Vec3| across * (depth(p) * pixel * LINE_WIDTH * 0.5);
        let (wa, wb) = (half(a), half(b));
        out.push(MobQuad {
            corners: [a + wa, b + wb, b - wb, a - wa],
            uvs: [[0.0; 2]; 4],
            normal: Vec3::Y,
            part: "line",
            overlay: false,
            translucent: false,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view(fov: f32) -> LineView {
        LineView {
            eye: Vec3::ZERO,
            right: Vec3::X,
            up: Vec3::Y,
            forward: Vec3::NEG_Z,
            fov,
            size: [854.0, 480.0],
        }
    }

    fn pixel_of(view: &LineView, p: Vec3) -> [f32; 2] {
        let d = p.dot(view.forward) * view.half_height();
        [
            427.0 + p.dot(view.right) / d * 240.0,
            240.0 - p.dot(view.up) / d * 240.0,
        ]
    }

    #[test]
    fn every_model_has_its_boxes_and_finite_corners() {
        let mut quads = Vec::new();
        let p = Vec3::new(1.0, 2.0, 3.0);
        for (count, draw) in [
            (
                14,
                &(|q: &mut _| wind_charge_quads(p, Vec3::ZERO, 7.3, q)) as &dyn Fn(&mut Vec<_>),
            ),
            (6, &|q| skull_quads(p, 30.0, 10.0, q)),
            (18, &|q| bullet_quads(p, 30.0, 10.0, 7.3, true, q)),
            (42, &|q| spit_quads(p, 30.0, 10.0, q)),
            (18, &|q| fangs_quads(p, 30.0, 7.3, q)),
            (1, &|q| dragon_fireball_quads(p, Mat4::IDENTITY, q)),
            (1, &|q| bobber_quads(p, Mat4::IDENTITY, q)),
        ] {
            draw(&mut quads);
            assert_eq!(quads.len(), count);
            for quad in &quads {
                for corner in quad.corners {
                    assert!(corner.is_finite() && corner.distance(p) < 4.0, "{quad:?}");
                }
                for uv in quad.uvs {
                    assert!((0.0..=1.0).contains(&uv[1]), "{quad:?}");
                    assert!((0.0..=1.0).contains(&uv[0]), "{quad:?}");
                }
            }
        }
    }

    #[test]
    fn the_wind_is_blended_from_the_far_side_and_faces_the_eye() {
        let mut quads = Vec::new();
        let (p, eye) = (Vec3::new(0.0, 1.0, 4.0), Vec3::new(0.5, 1.6, 0.0));
        for age in [0.0, 5.34, 11.86, 400.0] {
            wind_charge_quads(p, eye, age, &mut quads);
            let mut last = f32::MAX;
            for quad in &quads {
                assert!(quad.translucent);
                let [a, _, c, d] = quad.corners;
                assert!((d - a).cross(c - a).dot(eye - a) >= 0.0, "{quad:?}");
                let distance = (quad.corners.iter().sum::<Vec3>() / 4.0).distance(eye);
                assert!(distance <= last + 1e-5);
                last = distance;
            }
        }
    }

    #[test]
    fn the_fangs_rise_shut_and_go() {
        let mut quads = Vec::new();
        let top = |quads: &[MobQuad], part: &str| {
            let corners = quads
                .iter()
                .filter(|q| q.part == part)
                .flat_map(|q| q.corners);
            corners.fold(f32::MIN, |top, c| top.max(c.y))
        };
        fangs_quads(Vec3::ZERO, 0.0, 0.0, &mut quads);
        assert!(top(&quads, "base") < 0.0, "under the ground at first");
        fangs_quads(Vec3::ZERO, 0.0, 12.0, &mut quads);
        assert!(top(&quads, "base") > 0.4, "{}", top(&quads, "base"));
        let shut = top(&quads, "jaw") - top(&quads, "base");
        assert!((shut - 14.0 / 16.0).abs() < 0.01, "upright: {shut}");
        for ticks in [-1.0, 20.0, f32::NAN] {
            fangs_quads(Vec3::ZERO, 0.0, ticks, &mut quads);
            assert!(quads.is_empty());
        }
    }

    #[test]
    fn a_line_is_as_wide_on_the_screen_near_by_as_far_away() {
        let view = view(70.0);
        let mut quads = Vec::new();
        let bobber = Vec3::new(-2.0, -1.0, -9.0);
        let end = own_line_end(&view, 1.0, 0.0);
        fishing_line_quads(bobber, end, &view, &mut quads);
        assert_eq!(quads.len(), LINE_PIECES);
        for quad in &quads {
            for (a, b) in [(0, 3), (1, 2)] {
                let [a, b] = [a, b].map(|i| pixel_of(&view, quad.corners[i]));
                let width = (a[0] - b[0]).hypot(a[1] - b[1]);
                assert!((width - LINE_WIDTH).abs() < 0.01, "{width}");
            }
        }
        // Behind the camera there is nothing, and what crosses it is cut off.
        fishing_line_quads(Vec3::Z * 9.0, Vec3::Z * 2.0, &view, &mut quads);
        assert!(quads.is_empty());
        fishing_line_quads(bobber, Vec3::new(0.3, -0.2, 5.0), &view, &mut quads);
        assert!(!quads.is_empty() && quads.len() < LINE_PIECES);
        let corners = || quads.iter().flat_map(|q| q.corners);
        assert!(corners().all(|c| c.is_finite() && c.z < 0.0));
    }

    /// The ends seen in the frames of `d_fov50`, `d_fov100` and `e_swing`, in pixels.
    #[test]
    fn the_own_line_ends_where_the_frames_show_it() {
        for (fov, swing, seen) in [
            (50.0, 0.0, [650.0, 264.0]),
            (100.0, 0.0, [650.0, 264.0]),
            (70.0, 0.29, [481.0, 489.0]),
            (70.0, 0.48, [509.0, 441.0]),
            (70.0, 0.66, [552.0, 381.0]),
            (70.0, 0.82, [596.0, 321.0]),
        ] {
            let view = view(fov);
            let [x, y] = pixel_of(&view, own_line_end(&view, 1.0, swing));
            assert!(
                (x - seen[0]).hypot(y - seen[1]) < 8.0,
                "fov {fov}, swing {swing}: {x} {y}, seen {seen:?}"
            );
            let [left, _] = pixel_of(&view, own_line_end(&view, -1.0, 0.0));
            assert!((left - 204.0).abs() < 1.0, "{left}");
        }
    }

    #[test]
    fn another_players_line_ends_in_front_of_the_hand() {
        let end = seen_line_end(Vec3::ZERO, 0.0, 1.0, false);
        assert!(end.distance(Vec3::new(-0.35, 1.17, 0.8)) < 1e-5, "{end}");
        let end = seen_line_end(Vec3::ZERO, 90.0, -1.0, true);
        assert!(end.distance(Vec3::new(-0.8, 0.6325, 0.35)) < 1e-5, "{end}");
    }

    #[test]
    fn an_item_that_faces_the_camera_shows_its_front() {
        let face = facing(Vec3::X, Vec3::NEG_Z);
        assert_eq!(face, Mat4::IDENTITY);
        let pose = shot_item_pose(Vec3::ONE, face, FIREBALL_SCALE, false);
        assert_eq!(pose.transform_vector3(Vec3::Y), Vec3::Y * 3.0);
    }
}
