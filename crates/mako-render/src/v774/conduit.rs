//! An active conduit: a turning cage, wind on two boxes around it and an eye that faces the
//! camera. Sizes, turns and speeds are fitted to 110 real frames with one of the three parts
//! shown at a time (`1.21.11-conduit-probe`, runs 52140598913, 52140652380 and 52140710422): the
//! numbers below reproduce the cage in every frame to about a pixel and the wind exactly.

use glam::{Mat3, Vec3};

use super::MobQuad;

/// The cell that holds every picture of a conduit, and where each lies in it.
pub const PICTURE: u32 = 128;
pub const SHELL_AT: [u32; 2] = [0, 0];
pub const CAGE_AT: [u32; 2] = [0, 16];
pub const OPEN_EYE_AT: [u32; 2] = [32, 0];
pub const CLOSED_EYE_AT: [u32; 2] = [48, 0];
/// The pictures of `wind` and of `wind_vertical`.
pub const WIND_AT: [[u32; 2]; 2] = [[0, 32], [64, 32]];

/// The wind's pictures: 22 of them, three ticks each, with nothing on the ends of the box.
pub const WIND_FRAMES: u32 = 22;
pub const WIND_FRAME_TICKS: f64 = 3.0;
pub const WIND_FRAME: [u32; 2] = [64, 32];

const CAGE_HALF: f32 = 0.25;
const CAGE_TEXELS: f32 = 8.0;
/// Radians the cage turns in a tick, about this axis of its own.
const CAGE_SPIN: f32 = 0.0375;
const CAGE_AXIS: Vec3 = Vec3::new(0.5, 1.0, -0.5);
const WIND_TEXELS: f32 = 16.0;
/// Half the outer and the inner wind box.
const WIND_HALVES: [f32; 2] = [0.5, 0.4375];
/// The wind boxes lie another way every this many ticks.
const WIND_TURN_TICKS: u32 = 66;
const EYE_HALF: f32 = 1.0 / 6.0;
const EYE_TEXELS: f32 = 8.0;

/// Which way the wind boxes lie `age` ticks after the conduit appeared: 0, 1 or 2.
pub fn wind_turn(age: u32) -> u32 {
    age / WIND_TURN_TICKS % 3
}

/// Whether that way uses the texture `wind_vertical` instead of `wind`.
fn wind_is_vertical(age: u32) -> bool {
    wind_turn(age) == 1
}

/// How high the cage and the eye float over the middle of the block.
pub fn float(age: f32) -> f32 {
    let s = (age * 0.1).sin() * 0.5 + 0.5;
    0.2 * (s + s * s) - 0.2
}

/// The cage: `turning` is how many ticks the conduit has been active.
pub fn cage(middle: Vec3, age: f32, turning: f32, out: &mut Vec<MobQuad>) {
    let turn = Mat3::from_diagonal(Vec3::new(-1.0, -1.0, 1.0))
        * Mat3::from_axis_angle(CAGE_AXIS.normalize(), CAGE_SPIN * turning);
    let middle = middle + Vec3::Y * float(age);
    net(middle, turn, CAGE_HALF, CAGE_TEXELS, CAGE_AT, true, out);
}

pub fn wind(middle: Vec3, age: u32, out: &mut Vec<MobQuad>) {
    let outer = match wind_turn(age) {
        0 => Mat3::from_diagonal(Vec3::new(-1.0, -1.0, 1.0)),
        1 => Mat3::from_cols(Vec3::NEG_X, Vec3::NEG_Z, Vec3::NEG_Y),
        _ => Mat3::from_cols(Vec3::NEG_Y, Vec3::X, Vec3::Z),
    };
    let inner = Mat3::from_diagonal(Vec3::new(1.0, -1.0, -1.0));
    let at = WIND_AT[usize::from(wind_is_vertical(age))];
    for (half, turn) in WIND_HALVES.into_iter().zip([outer, inner]) {
        net(middle, turn, half, WIND_TEXELS, at, false, out);
    }
}

/// The eye, square to a camera with these directions right and up.
pub fn eye(middle: Vec3, age: f32, open: bool, [right, up]: [Vec3; 2], out: &mut Vec<MobQuad>) {
    let middle = middle + Vec3::Y * float(age);
    let at = if open { OPEN_EYE_AT } else { CLOSED_EYE_AT };
    out.push(square(
        [middle, right * EYE_HALF, -up * EYE_HALF],
        right.cross(up),
        at.map(|v| v as f32),
        EYE_TEXELS,
    ));
}

/// A cube whose texture is the usual net: the two ends over the second and third of the sides.
fn net(
    middle: Vec3,
    turn: Mat3,
    half: f32,
    texels: f32,
    at: [u32; 2],
    ends: bool,
    out: &mut Vec<MobQuad>,
) {
    const SIDES: [(Vec3, [f32; 2], Vec3); 4] = [
        (Vec3::X, [0.0, 1.0], Vec3::NEG_Z),
        (Vec3::NEG_Z, [1.0, 1.0], Vec3::NEG_X),
        (Vec3::NEG_X, [2.0, 1.0], Vec3::Z),
        (Vec3::Z, [3.0, 1.0], Vec3::X),
    ];
    const ENDS: [(Vec3, [f32; 2]); 2] = [(Vec3::Y, [1.0, 0.0]), (Vec3::NEG_Y, [2.0, 0.0])];
    let sides = SIDES.map(|(normal, tile, across)| (normal, tile, across, Vec3::NEG_Y));
    let ends = ENDS
        .map(|(normal, tile)| (normal, tile, Vec3::NEG_X, Vec3::NEG_Z))
        .into_iter()
        .filter(|_| ends);
    for (normal, tile, across, down) in sides.into_iter().chain(ends) {
        let [normal, across, down] = [normal, across, down].map(|v| turn * v);
        out.push(square(
            [middle + normal * half, across * half, down * half],
            normal,
            [0, 1].map(|i| at[i] as f32 + tile[i] * texels),
            texels,
        ));
    }
}

/// The square around `middle` with these halves across and down, and `texels` of the picture
/// from `at` on it.
fn square([middle, across, down]: [Vec3; 3], normal: Vec3, at: [f32; 2], texels: f32) -> MobQuad {
    let corners = [
        middle - across - down,
        middle + across - down,
        middle + across + down,
        middle - across + down,
    ];
    let uvs = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]]
        .map(|corner| [0, 1].map(|i| (at[i] + corner[i] * texels) / PICTURE as f32));
    MobQuad {
        corners,
        uvs,
        normal,
        part: "conduit",
        overlay: false,
        translucent: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The pose fitted to the first level frame (`l0`): 371 ticks old, 308 of them active.
    #[test]
    fn the_cage_stands_as_in_the_real_frame() {
        let mut quads = Vec::new();
        cage(Vec3::ZERO, 371.0, 308.0, &mut quads);
        assert_eq!(quads.len(), 6);
        // Measured: turned by the vector (-1.113, 0.557, -2.443), 0.147 under the middle.
        let turned = Vec3::new(-1.113, 0.557, -2.443);
        let real = Mat3::from_axis_angle(turned.normalize(), turned.length());
        for (quad, normal) in quads.iter().zip([Vec3::X, Vec3::NEG_Z]) {
            assert!(quad.normal.angle_between(real * normal) < 0.02);
            let centre = quad.corners.iter().sum::<Vec3>() / 4.0;
            let expected = real * normal * CAGE_HALF - Vec3::Y * 0.147;
            assert!((centre - expected).length() < 0.01, "{centre} {expected}");
        }
    }

    #[test]
    fn the_wind_turns_every_66_ticks_and_is_vertical_in_the_second_place() {
        assert_eq!(
            [0, 65, 66, 131, 132, 198].map(wind_turn),
            [0, 0, 1, 1, 2, 0]
        );
        assert!(wind_is_vertical(66) && !wind_is_vertical(0) && !wind_is_vertical(132));
        for age in [0, 66, 132] {
            let mut quads = Vec::new();
            wind(Vec3::ZERO, age, &mut quads);
            assert_eq!(quads.len(), 8);
            assert!(quads.iter().all(|q| {
                let out = (q.corners[1] - q.corners[3]).cross(q.corners[2] - q.corners[0]);
                out.normalize().dot(q.normal).abs() > 0.99
            }));
        }
    }

    #[test]
    fn the_pictures_do_not_overlap() {
        let areas = [
            (SHELL_AT, [32, 16]),
            (CAGE_AT, [32, 16]),
            (OPEN_EYE_AT, [16, 16]),
            (CLOSED_EYE_AT, [16, 16]),
            (WIND_AT[0], WIND_FRAME),
            (WIND_AT[1], WIND_FRAME),
        ];
        for (i, (a, size)) in areas.iter().enumerate() {
            assert!((0..2).all(|k| a[k] + size[k] <= PICTURE));
            for (b, other) in &areas[i + 1..] {
                assert!((0..2).any(|k| a[k] + size[k] <= b[k] || b[k] + other[k] <= a[k]));
            }
        }
    }
}
