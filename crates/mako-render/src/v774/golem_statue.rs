//! The copper golem statue: the golem's boxes in one of four poses. The poses are fitted to real
//! frames from four sides, near and from above (`1.21.11-shots-statue`, run 52142083810), with the
//! golem's own texture.

use glam::{EulerRot, Mat3, Vec3};

use super::MobQuad;

/// The four ages' textures share one cell, side by side in two rows.
pub const PICTURE: u32 = 128;
pub const TEXTURE: u32 = 64;

pub fn texture_at(age: usize) -> [u32; 2] {
    [age as u32 % 2 * TEXTURE, age as u32 / 2 * TEXTURE]
}

/// A box in pixels with y down, its texture's corner, and the part it moves with.
struct Cuboid {
    part: usize,
    uv: [f32; 2],
    min: [f32; 3],
    size: [f32; 3],
}

const BODY: usize = 0;
const HEAD: usize = 1;
const RIGHT_ARM: usize = 2;
const LEFT_ARM: usize = 3;
const RIGHT_LEG: usize = 4;
const LEFT_LEG: usize = 5;

const fn cuboid(part: usize, uv: [f32; 2], min: [f32; 3], size: [f32; 3]) -> Cuboid {
    Cuboid {
        part,
        uv,
        min,
        size,
    }
}

const BOXES: [Cuboid; 9] = [
    cuboid(BODY, [0.0, 15.0], [-4.0, -6.0, -3.0], [8.0, 6.0, 6.0]),
    cuboid(HEAD, [0.0, 0.0], [-4.0, -5.0, -5.0], [8.0, 5.0, 10.0]),
    cuboid(HEAD, [56.0, 0.0], [-1.0, -2.0, -6.0], [2.0, 3.0, 2.0]),
    cuboid(HEAD, [37.0, 8.0], [-1.0, -9.0, -1.0], [2.0, 4.0, 2.0]),
    cuboid(HEAD, [37.0, 0.0], [-2.0, -13.0, -2.0], [4.0, 4.0, 4.0]),
    cuboid(
        RIGHT_ARM,
        [36.0, 16.0],
        [-3.0, -1.0, -2.0],
        [3.0, 10.0, 4.0],
    ),
    cuboid(LEFT_ARM, [50.0, 16.0], [0.0, -1.0, -2.0], [3.0, 10.0, 4.0]),
    cuboid(RIGHT_LEG, [0.0, 27.0], [-2.0, 0.0, -2.0], [4.0, 5.0, 4.0]),
    cuboid(LEFT_LEG, [16.0, 27.0], [-2.0, 0.0, -2.0], [4.0, 5.0, 4.0]),
];

/// Fills the gap between head and body of the sitting statue, a little narrower than the body
/// (6.75 by 4.3 pixels on the frames from behind and from the side).
const NECK: Cuboid = cuboid(BODY, [0.0, 16.7], [-3.375, -7.2, -2.15], [6.75, 1.2, 4.3]);

/// Where a part turns (pixels, y down) and by how many radians about x, y and z.
type Joint = ([f32; 3], [f32; 3]);
type Pose = [Joint; 6];

const STILL: [f32; 3] = [0.0; 3];
const STANDING: Pose = [
    ([0.0, 19.0, 0.0], STILL),
    ([0.0, 13.0, 0.0], STILL),
    ([-4.0, 13.0, 0.0], STILL),
    ([4.0, 13.0, 0.0], STILL),
    ([-1.5, 19.0, 0.0], STILL),
    ([1.5, 19.0, 0.0], STILL),
];
const SITTING: Pose = [
    ([0.0, 23.99, 1.78], [0.0, 0.0, 0.0]),
    ([0.0, 16.99, -0.2], [0.0, 0.0, 0.0]),
    ([-4.08, 15.45, 0.66], [-0.61, 0.0, 0.0]),
    ([4.08, 15.45, 0.66], [-0.61, 0.0, 0.0]),
    ([-1.93, 22.03, -2.04], [-1.57, 0.03, 0.0]),
    ([1.93, 22.03, -2.04], [-1.57, -0.03, 0.0]),
];
const RUNNING: Pose = [
    ([0.0, 19.05, 0.19], [0.12, 0.0, -0.08]),
    ([-0.37, 13.3, -1.8], [0.0, 0.0, 0.0]),
    ([-4.42, 12.72, -1.73], [1.0, 0.0, 0.0]),
    ([3.69, 12.94, 0.08], [-0.87, -0.05, -0.04]),
    ([-1.87, 19.62, -0.24], [-0.87, 0.0, 0.0]),
    ([1.84, 18.93, -0.06], [0.79, 0.0, 0.0]),
];
const STAR: Pose = [
    ([0.0, 19.0, 0.0], [0.0, 0.0, 0.0]),
    ([0.0, 13.0, 0.0], [0.0, 0.0, 0.0]),
    ([0.34, 16.65, -0.03], [0.0, 0.0, 1.9]),
    ([-0.34, 16.65, -0.03], [0.0, 0.0, -1.9]),
    ([-1.98, 18.58, 0.0], [0.0, 0.0, 0.27]),
    ([1.98, 18.58, 0.0], [0.0, 0.0, -0.27]),
];

/// The faces of the statue in `pose` (the block state's `copper_golem_pose`) that looks to
/// `facing`, in the block whose low corner is `corner`, with the texture of `age`.
pub fn quads(pose: &str, facing: &str, age: usize, corner: Vec3, out: &mut Vec<MobQuad>) {
    let joints = match pose {
        "sitting" => &SITTING,
        "running" => &RUNNING,
        "star" => &STAR,
        _ => &STANDING,
    };
    let turn = match facing {
        "east" => -90.0f32,
        "south" => 180.0,
        "west" => 90.0,
        _ => 0.0,
    };
    let to_block =
        Mat3::from_rotation_y(turn.to_radians()) * Mat3::from_diagonal(Vec3::new(-1.0, -1.0, 1.0));
    let foot = corner + Vec3::new(0.5, 1.5, 0.5);
    let at = texture_at(age.min(3)).map(|v| v as f32);
    for Cuboid {
        part,
        uv,
        min,
        size,
    } in BOXES.iter().chain((pose == "sitting").then_some(&NECK))
    {
        let (pivot, [x, y, z]) = joints[*part];
        let turned = Mat3::from_euler(EulerRot::ZYX, z, y, x);
        let [w, h, d] = *size;
        let half = Vec3::new(w, h, d) * 0.5;
        let middle = Vec3::from_array(*min) + half;
        let [u, v] = [at[0] + uv[0], at[1] + uv[1]];
        let faces = [
            (Vec3::NEG_Z, [u + d, v + d, w, h], Vec3::X, Vec3::Y),
            (
                Vec3::Z,
                [u + 2.0 * d + w, v + d, w, h],
                Vec3::NEG_X,
                Vec3::Y,
            ),
            (Vec3::NEG_X, [u, v + d, d, h], Vec3::NEG_Z, Vec3::Y),
            (Vec3::X, [u + d + w, v + d, d, h], Vec3::Z, Vec3::Y),
            (Vec3::NEG_Y, [u + d, v, w, d], Vec3::X, Vec3::NEG_Z),
            (Vec3::Y, [u + d + w, v, w, d], Vec3::X, Vec3::NEG_Z),
        ];
        for (normal, [u, v, wide, high], across, down) in faces {
            let point = |right: f32, below: f32| {
                let local = middle + (normal + across * right + down * below) * half;
                foot + to_block * (Vec3::from_array(pivot) + turned * local) / 16.0
            };
            out.push(MobQuad {
                corners: [
                    point(-1.0, -1.0),
                    point(1.0, -1.0),
                    point(1.0, 1.0),
                    point(-1.0, 1.0),
                ],
                uvs: [[u, v], [u + wide, v], [u + wide, v + high], [u, v + high]]
                    .map(|uv| uv.map(|c| c / PICTURE as f32)),
                normal: to_block * turned * normal,
                part: "statue",
                overlay: false,
                translucent: false,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bounds(pose: &str, facing: &str) -> (Vec3, Vec3) {
        let mut out = Vec::new();
        quads(pose, facing, 0, Vec3::ZERO, &mut out);
        assert_eq!(out.len(), if pose == "sitting" { 60 } else { 54 });
        out.iter()
            .flat_map(|q| q.corners)
            .fold((Vec3::MAX, Vec3::MIN), |(lo, hi), c| (lo.min(c), hi.max(c)))
    }

    #[test]
    fn a_standing_statue_is_a_block_and_a_half_high_on_the_floor() {
        let (lo, hi) = bounds("standing", "north");
        assert!(lo.y.abs() < 1e-4 && (hi.y - 1.5).abs() < 1e-4, "{lo} {hi}");
        assert!((hi.x - lo.x - 14.0 / 16.0).abs() < 1e-4);
        // The nose sticks out to the side it looks to.
        assert!((lo.z - (0.5 - 6.0 / 16.0)).abs() < 1e-4);
        assert!(bounds("standing", "south").1.z > 0.87);
        assert!(bounds("standing", "east").1.x > 0.87 && bounds("standing", "west").0.x < 0.13);
    }

    #[test]
    fn every_pose_stays_on_the_floor_and_near_its_block() {
        for pose in ["standing", "sitting", "running", "star"] {
            let (lo, hi) = bounds(pose, "west");
            assert!(lo.y > -0.05 && hi.y < 1.55, "{pose} {lo} {hi}");
            assert!(lo.x > -0.25 && hi.x < 1.25 && lo.z > -0.25 && hi.z < 1.25);
        }
    }

    #[test]
    fn each_age_has_its_own_quarter_of_the_picture() {
        for age in 0..4 {
            let mut out = Vec::new();
            quads("star", "north", age, Vec3::ZERO, &mut out);
            let [u, v] = texture_at(age).map(|c| c as f32 / PICTURE as f32);
            assert!(
                out.iter()
                    .flat_map(|q| q.uvs)
                    .all(|c| { (u..=u + 0.5).contains(&c[0]) && (v..=v + 0.5).contains(&c[1]) })
            );
        }
    }
}
