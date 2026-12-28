//! The fishing bobber and its line.
//!
//! Measured on the frames of the real 1.21.11 client (`1.21.11-shots-thrown-more`, run 51203850660,
//! `-line`, run 51205283107, `-window`, run 52106719952, and `-pieces`, run 52117520888).

use std::f32::consts::PI;

use glam::{Mat4, Vec3};

use super::mob_models::MobQuad;

pub const BOBBER_TEXTURE: &str = "assets/minecraft/textures/entity/fishing_hook.png";
pub const BOBBER_TEX_SIZE: [u32; 2] = [8, 8];

/// A fishing bobber: its texture on a square of half a block that faces the camera, lit like
/// something that points up. `face` is [`super::shot_objects::facing`].
pub fn bobber_quads(position: Vec3, face: Mat4, out: &mut Vec<MobQuad>) {
    out.clear();
    let m = Mat4::from_translation(position) * face;
    out.push(MobQuad {
        corners: [[-0.25, 0.25], [0.25, 0.25], [0.25, -0.25], [-0.25, -0.25]]
            .map(|[x, y]| m.transform_point3(Vec3::new(x, y, 0.0))),
        uvs: [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]],
        normal: face.transform_vector3(Vec3::Y),
        part: "bobber",
        overlay: false,
        translucent: false,
    });
}

/// Straight pieces a fishing line is drawn with: of the numbers from 6 to 400 this one fits the
/// corners in 12 of 15 frames best (`1.21.11-shots-thrown-pieces`, run 52117520888); the other three
/// show only an almost straight end.
const LINE_PIECES: usize = 16;
/// The line's width in pixels, and the width of the window past which it grows with it: 2.51, 2.51
/// and 2.49 pixels in windows 854, 1000 and 1920 wide, 3.31 in one of 2560.
const LINE_WIDTH: f32 = 2.5;
const LINE_WINDOW: f32 = 1920.0;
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
/// 100, and the same in windows of 1000 x 1000, 1920 x 1080 and 2560 x 1080), at the depth the bend of the line gives (0.96, 0.69 and 0.48 blocks).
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

fn line_width(window: f32) -> f32 {
    LINE_WIDTH * (window / LINE_WINDOW).max(1.0)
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
    let width = pixel * line_width(view.size[0]);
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
        let half = |p: Vec3| across * (depth(p) * width * 0.5);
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
    fn a_line_grows_only_in_a_wide_window() {
        assert_eq!(line_width(854.0), 2.5);
        assert_eq!(line_width(1920.0), 2.5);
        assert!((line_width(2560.0) - 3.333).abs() < 1e-3);
    }
}
