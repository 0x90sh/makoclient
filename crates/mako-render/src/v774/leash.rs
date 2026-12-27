//! The rope of a lead and the knot on a fence. The numbers are measured on frames of the real
//! 1.21.11 client (`mako-difftest/scenarios/1.21.11-shots-leads`, oracle run 52103631793).

use glam::{Mat4, Vec3};

use crate::mob_parts::c;

use super::mob_models::{MobQuad, push_cube};

pub const KNOT_TEXTURE: &str = "assets/minecraft/textures/entity/lead_knot.png";
pub const KNOT_TEX_SIZE: [u32; 2] = [32, 32];

/// The colour changes 23 times along every rope, however long, at whole 24ths of the way.
pub const ROPE_SEGMENTS: usize = 24;
/// The rope is this high and this wide, and lies on the line between its ends.
const ROPE_WIDTH: f32 = 0.05;
/// 125, 101, 75 and 88, 70, 53 of 255 at noon, where white is 250.
const ROPE_COLORS: [[f32; 3]; 2] = [[0.5, 0.4, 0.3], [0.35, 0.28, 0.21]];

/// One coloured piece of a rope.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RopePiece {
    pub corners: [Vec3; 4],
    pub color: [f32; 3],
    /// The point of the rope, 0 to [`ROPE_SEGMENTS`], whose light the whole piece has.
    pub lit_at: usize,
}

/// Where the rope is `part` of the way from the leashed end to the holder. A slack rope hangs: it
/// leaves the lower end level. The ropes of a boat or a horse under a happy ghast are straight.
fn rope_point(from: Vec3, to: Vec3, part: f32, slack: bool) -> Vec3 {
    let span = to - from;
    let rise = if !slack {
        part
    } else if span.y > 0.0 {
        part * part
    } else {
        1.0 - (1.0 - part) * (1.0 - part)
    };
    from + Vec3::new(span.x * part, span.y * rise, span.z * part)
}

/// The pieces of a rope from the leashed end to the holder: two ribbons that cross like an X.
pub fn rope_pieces(from: Vec3, to: Vec3, slack: bool) -> impl Iterator<Item = RopePiece> {
    let span = to - from;
    let across = Vec3::new(span.z, 0.0, -span.x).normalize_or_zero() * (ROPE_WIDTH / 2.0);
    let up = Vec3::Y * ROPE_WIDTH;
    (0..ROPE_SEGMENTS).flat_map(move |index| {
        let [a, b] = [index, index + 1]
            .map(|point| rope_point(from, to, point as f32 / ROPE_SEGMENTS as f32, slack));
        let color = ROPE_COLORS[index % 2];
        [
            RopePiece {
                corners: [a - across + up, b - across + up, b + across, a + across],
                color,
                lit_at: index + 1,
            },
            RopePiece {
                corners: [a - across, b - across, b + across + up, a + across + up],
                color,
                lit_at: index,
            },
        ]
    })
}

/// The light level at a point of a rope whose ends have the levels `from` and `to`.
pub fn rope_light(from: u8, to: u8, point: usize) -> u8 {
    let part = point as f32 / ROPE_SEGMENTS as f32;
    (f32::from(from) + (f32::from(to) - f32::from(from)) * part) as u8
}

/// The knot around a fence post whose entity is at `position`: a box of 6 x 8 x 6 pixels on it.
pub fn knot_quads(position: Vec3, out: &mut Vec<MobQuad>) {
    out.clear();
    let matrix = Mat4::from_translation(position) * Mat4::from_scale(Vec3::new(-1.0, -1.0, 1.0));
    let cube = c([0.0, 0.0], [-3.0, -8.0, -3.0], [6.0, 8.0, 6.0]);
    let uv = KNOT_TEX_SIZE.map(|side| 1.0 / side as f32);
    push_cube(out, matrix, &cube, uv, "knot", false, false);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn height(from: Vec3, to: Vec3, part: f32, slack: bool) -> f32 {
        (rope_point(from, to, part, slack).y - from.y) / (to.y - from.y)
    }

    /// The middle line read from the pictures `a_near`, `d_far` and `f_far` of `s1_ropes`, less
    /// the half height of the rope: parts of the way and of the height.
    #[test]
    fn a_slack_rope_hangs_like_the_recorded_ones() {
        let from = Vec3::new(1.34, 4.644, 8.5);
        let to = Vec3::new(-1.5, 5.575, 8.5);
        for (part, rise) in [
            (0.25, 0.0624),
            (0.45, 0.2027),
            (0.549, 0.301),
            (0.749, 0.562),
        ] {
            assert!((height(from, to, part, true) - rise).abs() < 2e-3, "{part}");
        }
        let from = Vec3::new(1.34, 8.644, 73.5);
        for (part, fall) in [(0.25, 0.4368), (0.451, 0.6982), (0.649, 0.8766)] {
            assert!((height(from, to, part, true) - fall).abs() < 3e-3, "{part}");
        }
        assert_eq!(height(from, to, 0.25, false), 0.25);
    }

    #[test]
    fn a_rope_is_two_crossed_ribbons_of_twenty_four_bands() {
        let pieces: Vec<_> = rope_pieces(Vec3::ZERO, Vec3::new(3.0, 1.0, 0.0), true).collect();
        assert_eq!(pieces.len(), 2 * ROPE_SEGMENTS);
        assert_eq!(pieces[0].color, ROPE_COLORS[0]);
        assert_eq!((pieces[0].lit_at, pieces[1].lit_at), (1, 0));
        assert_eq!(pieces[2].color, ROPE_COLORS[1]);
        let [a, _, _, d] = pieces[0].corners;
        assert!((a - Vec3::new(0.0, 0.05, 0.025)).length() < 1e-6, "{a}");
        assert!((d - Vec3::new(0.0, 0.0, -0.025)).length() < 1e-6, "{d}");
        assert!(
            rope_pieces(Vec3::ZERO, Vec3::Y, true)
                .all(|piece| piece.corners.iter().all(|corner| corner.is_finite()))
        );
    }

    /// `l2_night`: from level 5 at the pig to 11 at the knot the light steps up at every fourth
    /// point, from 5 to 1 it has gone down right after the first.
    #[test]
    fn the_light_goes_in_whole_levels() {
        assert_eq!(
            [0, 3, 4, 23, 24].map(|p| rope_light(5, 11, p)),
            [5, 5, 6, 10, 11]
        );
        assert_eq!(
            [0, 1, 6, 7, 24].map(|p| rope_light(5, 1, p)),
            [5, 4, 4, 3, 1]
        );
    }
}
