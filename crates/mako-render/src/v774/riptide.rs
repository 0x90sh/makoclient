//! The swirl around somebody who is launched by a riptide trident: two boxes, one
//! inside the other, that turn against the spin of the body.
//!
//! The box is the net in the player's texture. How large the two are, where they start and how fast
//! they turn was fitted to ten pictures of an invisible spinner (`1.21.11-shots-swirl/r3_invisible`,
//! oracle run 52301566226), each number open for itself: width and length 1.50 and 0.75 with a
//! clear best at steps of 0.01, starts 0.0 and -7.2 at steps of 0.1 texels, turns of 55 and 50
//! degrees a tick at steps of 0.25. Three scenes that the fit never saw (`r1_side`, `r2_up`,
//! `r4_slim`) have 89 to 96 % of its texels where the real client has them.

use glam::{Mat4, Vec3};

use super::mob_models::{MobModel, MobPose, MobQuad, push_cube};
use super::shot_objects::face_all;
use crate::mob_parts::{Cube, c};
use crate::player_model::PIXEL;

pub const TEXTURE: &str = "assets/minecraft/textures/entity/trident_riptide.png";
pub const TEX_SIZE: [u32; 2] = [64, 64];

static BOX: Cube = c([0.0, 0.0], [-8.0, 0.0, -8.0], [16.0, 32.0, 16.0]);

struct Swirl {
    scale: f32,
    /// Where the box starts below the model's top, in texels.
    start: f32,
    /// Degrees a tick, in the frame of the spinning body.
    turn: f32,
}

const SWIRLS: [Swirl; 2] = [
    Swirl {
        scale: 0.75,
        start: -7.2,
        turn: -50.0,
    },
    Swirl {
        scale: 1.5,
        start: 0.0,
        turn: -55.0,
    },
];

/// The swirl around `model` in `pose`, seen from `eye`. A side seen from behind is lit like one
/// seen from the front: in the lying body of `r1_side` that leaves 3282 texels with the wrong light,
/// the other way 9459.
pub fn swirl_quads(model: &MobModel, pose: &MobPose, eye: Vec3, out: &mut Vec<MobQuad>) {
    out.clear();
    let body = model.root(pose, model.scale).0;
    for swirl in &SWIRLS {
        let at = body
            * Mat4::from_rotation_y((swirl.turn * pose.age).rem_euclid(360.0).to_radians())
            * Mat4::from_translation(Vec3::Y * swirl.start * PIXEL)
            * Mat4::from_scale(Vec3::splat(swirl.scale));
        let texel = TEX_SIZE.map(|side| 1.0 / side as f32);
        push_cube(out, at, &BOX, texel, "swirl", false, false);
    }
    face_all(out, eye);
}

#[cfg(test)]
mod tests {
    use super::super::mob_models::mob_model;
    use super::*;

    fn standing(age: f32) -> Vec<MobQuad> {
        let pose = MobPose {
            body_yaw: 180.0,
            head_pitch: -90.0,
            age,
            spinning: true,
            ..MobPose::default()
        };
        let mut quads = Vec::new();
        let model = mob_model("minecraft:player").unwrap();
        swirl_quads(model, &pose, Vec3::Z * 5.0, &mut quads);
        quads
    }

    /// The age of the body and the angles of the inner and the outer box, a quarter turn being the
    /// same again, in ten pictures of `1.21.11-shots-swirl/r3_invisible` (oracle run 52301566226).
    #[test]
    fn the_boxes_turn_like_the_pictured_ones() {
        for (age, inner, outer) in [
            (12.98, 54.4, 79.3),
            (13.96, 79.0, 9.2),
            (14.92, 13.1, 28.5),
            (15.86, 36.5, 47.2),
            (16.82, 60.7, 66.3),
            (17.84, 86.0, 86.9),
            (18.46, 11.2, 9.4),
            (19.8, 45.0, 36.0),
            (20.8, 70.2, 55.8),
            (21.96, 8.6, 79.2),
        ] {
            let quads = standing(age);
            for (side, wanted) in [(&quads[0], inner), (&quads[6], outer)] {
                let across = side.corners[1] - side.corners[0];
                let angle = across.z.atan2(across.x).to_degrees();
                let off = (angle - wanted + 45.0).rem_euclid(90.0) - 45.0;
                assert!(off.abs() < 1.5, "age {age}: {angle}, not {wanted}");
            }
        }
    }

    /// Widths and lower ends of the fit, for a body of 0.9375 whose model starts 1.501 up.
    #[test]
    fn the_boxes_have_the_measured_size() {
        let quads = standing(0.0);
        let width = |quad: &MobQuad| quad.corners[0].distance(quad.corners[1]);
        assert!((width(&quads[6]) - 1.5 * 0.9375).abs() < 1e-4);
        assert!((width(&quads[0]) - 0.75 * 0.9375).abs() < 1e-4);
        let low = |quads: &[MobQuad]| {
            let heights = quads.iter().flat_map(|quad| quad.corners).map(|c| c.y);
            heights.fold(f32::MAX, f32::min)
        };
        let top = 1.501 * 0.9375;
        assert!((low(&quads[6..]) - (top - 3.0 * 0.9375)).abs() < 1e-4);
        assert!((low(&quads[..6]) - (top - (1.5 - 0.45) * 0.9375)).abs() < 1e-4);
    }
}
