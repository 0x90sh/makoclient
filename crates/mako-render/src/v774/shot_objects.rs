//! Shot and thrown objects with a model of their own: wind charges, wither skulls, shulker
//! bullets, llama spit, evoker fangs and the dragon fireball.
//!
//! Box sizes and texture places are read from the box nets in the player's textures. Poses come
//! from the matrices and frames of the real 1.21.11 client (`1.21.11-shots-thrown`, run
//! 51201637343, `-more`, run 51203850660, and `-line`, run 51205283107); each number says how it
//! was found where it stands.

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

/// Size of the skull textures, and of the bullet, spit, fangs and (single) wind textures.
pub const SKULL_TEX_SIZE: [u32; 2] = [64, 64];
pub const SMALL_TEX_SIZE: [u32; 2] = [64, 32];
pub const DRAGON_FIREBALL_TEX_SIZE: [u32; 2] = [16, 16];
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

/// Turns a quad seen from behind around: the real client draws and shades its back like a front
/// (the inner sides of the fangs' jaws, `fangs` `t17`).
fn face(quad: &mut MobQuad, eye: Vec3) {
    let [a, b, c, d] = quad.corners;
    if (d - a).cross(c - a).dot(eye - a) < 0.0 {
        let [ua, ub, uc, ud] = quad.uvs;
        quad.corners = [b, a, d, c];
        quad.uvs = [ub, ua, ud, uc];
        quad.normal = -quad.normal;
    }
}

/// [`face`] for a whole model that is seen from both sides.
pub fn face_all(quads: &mut [MobQuad], eye: Vec3) {
    for quad in quads {
        face(quad, eye);
    }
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
        face(quad, eye);
        // Straight up is a fully lit normal, which leaves the light of the place alone.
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

/// The ender dragon's fireball: its texture on a square of 2 blocks that faces the camera, the
/// position a half from its left and a quarter from its lower edge, lit like something that points
/// up. `face` is [`facing`].
pub fn dragon_fireball_quads(position: Vec3, face: Mat4, out: &mut Vec<MobQuad>) {
    out.clear();
    let m = at(position) * face;
    out.push(MobQuad {
        corners: [[-1.0, 1.5], [1.0, 1.5], [1.0, -0.5], [-1.0, -0.5]]
            .map(|[x, y]| m.transform_point3(Vec3::new(x, y, 0.0))),
        uvs: [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]],
        normal: face.transform_vector3(Vec3::Y),
        part: "sprite",
        overlay: false,
        translucent: false,
    });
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

#[cfg(test)]
mod tests {
    use super::*;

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
    fn an_item_that_faces_the_camera_shows_its_front() {
        let face = facing(Vec3::X, Vec3::NEG_Z);
        assert_eq!(face, Mat4::IDENTITY);
        let pose = shot_item_pose(Vec3::ONE, face, FIREBALL_SCALE, false);
        assert_eq!(pose.transform_vector3(Vec3::Y), Vec3::Y * 3.0);
    }
}
