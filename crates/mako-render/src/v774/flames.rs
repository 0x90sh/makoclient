//! The flames drawn on a burning entity: a stack of camera-facing quads that
//! climbs the hitbox, alternating the two fire textures.

use glam::Vec3;

use super::mob_models::MobQuad;

/// Side of one fire frame in texels.
pub const FLAME_TEX_SIZE: [u32; 2] = [16, 16];

const QUAD_HEIGHT: f32 = 1.4;
const WIDTH_SCALE: f32 = 0.9;
const LAYER_RISE: f32 = 0.45;
const LAYER_BACK: f32 = 0.03;
const STACK_PUSH: f32 = 0.3;
const STACK_PUSH_PER_HEIGHT: f32 = 0.02;
const WIDTH_UNIT: f32 = 1.4;

/// Entities the flames are drawn for need a burning flag and a type that can
/// burn; these types are immune.
pub fn fire_immune(name: &str) -> bool {
    matches!(
        name.strip_prefix("minecraft:").unwrap_or(name),
        "blaze"
            | "ghast"
            | "magma_cube"
            | "strider"
            | "wither"
            | "wither_skeleton"
            | "zombified_piglin"
    )
}

/// How many layers a hitbox of `width` by `height` gets.
pub fn layer_count(width: f32, height: f32) -> usize {
    let unit = width * WIDTH_UNIT;
    if unit <= 0.0 || !unit.is_finite() || !height.is_finite() {
        return 0;
    }
    let mut left = height / unit;
    let mut layers = 0;
    while left > 0.0 {
        layers += 1;
        left -= LAYER_RISE;
    }
    layers
}

/// Fills `out[0]` with the layers that use the first fire texture and
/// `out[1]` with those that use the second. `right` and `toward` are the
/// horizontal unit vectors across the view and from the feet to the camera.
pub fn flame_quads(
    feet: Vec3,
    width: f32,
    height: f32,
    right: Vec3,
    toward: Vec3,
    out: &mut [Vec<MobQuad>; 2],
) {
    out[0].clear();
    out[1].clear();
    let unit = width * WIDTH_UNIT;
    let layers = layer_count(width, height);
    let push = STACK_PUSH - (height / unit).floor() * STACK_PUSH_PER_HEIGHT;
    let mut half = 0.5 * unit;
    for layer in 0..layers {
        let bottom = layer as f32 * LAYER_RISE * unit;
        let depth = (push - layer as f32 * LAYER_BACK) * unit;
        let base = feet + toward * depth;
        let low = base + Vec3::Y * bottom;
        let high = low + Vec3::Y * (QUAD_HEIGHT * unit);
        let (left_u, right_u) = if layer / 2 % 2 == 0 {
            (1.0, 0.0)
        } else {
            (0.0, 1.0)
        };
        out[layer % 2].push(MobQuad {
            corners: [
                low + right * half,
                low - right * half,
                high - right * half,
                high + right * half,
            ],
            uvs: [[right_u, 1.0], [left_u, 1.0], [left_u, 0.0], [right_u, 0.0]],
            normal: Vec3::Y,
            part: "flame",
            overlay: false,
            translucent: false,
        });
        half *= WIDTH_SCALE;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::player_model::entity_shade;

    #[test]
    fn layer_counts_match_the_known_hitboxes() {
        assert_eq!(layer_count(0.6, 1.8), 5);
        assert_eq!(layer_count(0.4, 0.7), 3);
        assert_eq!(layer_count(1.4, 2.7), 4);
        assert_eq!(layer_count(0.0, 1.0), 0);
        assert_eq!(layer_count(0.6, f32::NAN), 0);
    }

    fn stack(width: f32, height: f32) -> [Vec<MobQuad>; 2] {
        let mut out = [Vec::new(), Vec::new()];
        flame_quads(Vec3::ZERO, width, height, Vec3::X, Vec3::Z, &mut out);
        out
    }

    #[test]
    fn a_player_gets_five_layers_stepping_up_and_narrowing() {
        let out = stack(0.6, 1.8);
        assert_eq!(out[0].len(), 3);
        assert_eq!(out[1].len(), 2);
        let first = &out[0][0];
        let tall = first.corners[2].y - first.corners[1].y;
        assert!((tall - 1.176).abs() < 1e-3, "{tall}");
        let wide = (first.corners[0] - first.corners[1]).length();
        assert!((wide - 0.84).abs() < 1e-3, "{wide}");
        let second = &out[1][0];
        assert!((second.corners[1].y - 0.378).abs() < 1e-3);
        let width = |q: &MobQuad| (q.corners[0] - q.corners[1]).length();
        assert!((width(second) - 0.756).abs() < 1e-3);
        assert!((width(&out[0][2]) - 0.84 * 0.81f32.powi(2)).abs() < 1e-3);
        let top = out[0][2].corners[2].y;
        assert!((top - (4.0 * 0.378 + 1.176)).abs() < 1e-3, "{top}");
    }

    #[test]
    fn layers_sit_further_back_and_the_stack_is_pushed_toward_the_camera() {
        let out = stack(0.6, 1.8);
        let depth = |q: &MobQuad| q.corners[0].z;
        let unit = 0.84;
        assert!((depth(&out[0][0]) - (0.3 - 2.0 * 0.02) * unit).abs() < 1e-4);
        assert!(((depth(&out[0][0]) - depth(&out[1][0])) - 0.03 * unit).abs() < 1e-4);
    }

    #[test]
    fn the_picture_is_mirrored_for_layers_0_1_4_5_and_not_for_2_3() {
        let out = stack(0.6, 3.0);
        let layers: Vec<&MobQuad> = (0..layer_count(0.6, 3.0))
            .map(|i| &out[i % 2][i / 2])
            .collect();
        let mirrored: Vec<bool> = layers.iter().map(|q| q.uvs[0][0] == 0.0).collect();
        assert_eq!(
            mirrored[..6],
            [true, true, false, false, true, true],
            "{mirrored:?}"
        );
    }

    #[test]
    fn quads_face_the_camera_and_are_drawn_unshaded() {
        let out = stack(0.6, 1.8);
        let q = &out[0][0];
        let [c0, _, c2, c3] = q.corners;
        let front = (c3 - c0).cross(c2 - c0);
        assert!(front.dot(Vec3::Z) > 0.0, "{front:?}");
        assert_eq!(entity_shade(q.normal), 1.0);
    }

    #[test]
    fn fire_immune_types_are_skipped() {
        assert!(fire_immune("minecraft:blaze"));
        assert!(fire_immune("zombified_piglin"));
        assert!(!fire_immune("minecraft:zombie"));
    }
}
