//! The ender dragon of 1.21.11: a model of the passive path ([`super::passive_models`]) with a
//! pose of its own, because its neck and tail follow where it flew.
//!
//! Every motion below is fitted to the part angles the real client's model had
//! (`record_model` of `1.21.11-shots-newmobs/dragon_*`); the boxes are those of the 1.8.9 dragon
//! in `mob_parts`, whose texture has the same layout, with the origins of the legs, wings and
//! spikes checked by drawing them over the pictures of the same scenes.

use std::f32::consts::{PI, TAU};

use glam::{Mat4, Vec3};

use super::mob_models::MobQuad;
use super::passive_models::{Layer, Layers, Look, PModel, PPart, model, pp};
use crate::mob_parts::{Cube, MAX_PARTS, c};
use crate::player_model::Joint;

pub const DRAGON_TEXTURE: &str = "assets/minecraft/textures/entity/enderdragon/dragon.png";
pub const DRAGON_EYES: &str = "assets/minecraft/textures/entity/enderdragon/dragon_eyes.png";
pub const DRAGON_DISSOLVE: &str =
    "assets/minecraft/textures/entity/enderdragon/dragon_exploding.png";
pub const DRAGON_TEX_SIZE: [u32; 2] = [256, 256];
/// The corner of the 128 x 128 texels of [`DRAGON_EYES`] that hold the eyes: the rest is empty
/// (its texels lie in 130 to 212, 44 to 69).
pub const DRAGON_EYES_AT: [u32; 2] = [128, 0];

/// How many ticks of the flight the pose looks back over.
pub const DRAGON_TRAIL: usize = 24;

const NECK: usize = 5;
const TAIL: usize = 12;
/// How far apart the segments of neck and tail sit (pixels).
const SEGMENT: f32 = 10.0;
/// The point of the trail the body flies at; the neck looks ahead of it, the tail lags.
const BODY: usize = 5;
const WAIST: usize = 11;

const BODY_CUBES: [Cube; 4] = [
    c([0.0, 0.0], [-12.0, 0.0, -16.0], [24.0, 24.0, 64.0]),
    c([220.0, 53.0], [-1.0, -6.0, -10.0], [2.0, 6.0, 12.0]),
    c([220.0, 53.0], [-1.0, -6.0, 10.0], [2.0, 6.0, 12.0]),
    c([220.0, 53.0], [-1.0, -6.0, 34.0], [2.0, 6.0, 12.0]),
];
const HEAD_CUBES: [Cube; 6] = [
    c([176.0, 44.0], [-6.0, -1.0, -24.0], [12.0, 5.0, 16.0]),
    c([112.0, 30.0], [-8.0, -8.0, -10.0], [16.0, 16.0, 16.0]),
    c([0.0, 0.0], [-5.0, -12.0, -4.0], [2.0, 4.0, 6.0]).flip(),
    c([0.0, 0.0], [3.0, -12.0, -4.0], [2.0, 4.0, 6.0]),
    c([112.0, 0.0], [-5.0, -3.0, -22.0], [2.0, 2.0, 4.0]).flip(),
    c([112.0, 0.0], [3.0, -3.0, -22.0], [2.0, 2.0, 4.0]),
];
const JAW: [Cube; 1] = [c([176.0, 65.0], [-6.0, 0.0, -16.0], [12.0, 4.0, 16.0])];
const SPINE: [Cube; 2] = [
    c([192.0, 104.0], [-5.0, -5.0, -5.0], [10.0, 10.0, 10.0]),
    c([48.0, 0.0], [-1.0, -9.0, -3.0], [2.0, 4.0, 6.0]),
];
const RIGHT_WING: [Cube; 2] = [
    c([112.0, 88.0], [-56.0, -4.0, -4.0], [56.0, 8.0, 8.0]),
    c([-56.0, 88.0], [-56.0, 0.0, 2.0], [56.0, 0.0, 56.0]),
];
const LEFT_WING: [Cube; 2] = [
    c([112.0, 88.0], [0.0, -4.0, -4.0], [56.0, 8.0, 8.0]).flip(),
    c([-56.0, 88.0], [0.0, 0.0, 2.0], [56.0, 0.0, 56.0]).flip(),
];
const RIGHT_TIP: [Cube; 2] = [
    c([112.0, 136.0], [-56.0, -2.0, -2.0], [56.0, 4.0, 4.0]),
    c([-56.0, 144.0], [-56.0, 0.0, 2.0], [56.0, 0.0, 56.0]),
];
const LEFT_TIP: [Cube; 2] = [
    c([112.0, 136.0], [0.0, -2.0, -2.0], [56.0, 4.0, 4.0]).flip(),
    c([-56.0, 144.0], [0.0, 0.0, 2.0], [56.0, 0.0, 56.0]).flip(),
];
const FRONT_LEG: [Cube; 1] = [c([112.0, 104.0], [-4.0, -4.0, -4.0], [8.0, 24.0, 8.0])];
const FRONT_SHIN: [Cube; 1] = [c([226.0, 138.0], [-3.0, -1.0, -3.0], [6.0, 24.0, 6.0])];
const FRONT_FOOT: [Cube; 1] = [c([144.0, 104.0], [-4.0, 0.0, -12.0], [8.0, 4.0, 16.0])];
const HIND_LEG: [Cube; 1] = [c([0.0, 0.0], [-8.0, -4.0, -8.0], [16.0, 32.0, 16.0])];
const HIND_SHIN: [Cube; 1] = [c([196.0, 0.0], [-6.0, -2.0, 0.0], [12.0, 32.0, 12.0])];
const HIND_FOOT: [Cube; 1] = [c([112.0, 0.0], [-9.0, 0.0, -20.0], [18.0, 6.0, 24.0])];

const HEAD: usize = 17;
const NECK_START: usize = HEAD + 2;
const TAIL_START: usize = NECK_START + NECK;
const PARTS: usize = TAIL_START + TAIL;

const NECK_NAMES: [&str; NECK] = ["neck0", "neck1", "neck2", "neck3", "neck4"];
const TAIL_NAMES: [&str; TAIL] = [
    "tail0", "tail1", "tail2", "tail3", "tail4", "tail5", "tail6", "tail7", "tail8", "tail9",
    "tail10", "tail11",
];

const fn parts() -> [PPart; PARTS] {
    let spine = pp("spine", &SPINE, [0.0; 3]);
    let mut parts = [spine; PARTS];
    parts[0] = pp("body", &BODY_CUBES, [0.0, 3.0, 8.0]);
    parts[1] = pp("right_wing", &RIGHT_WING, [-12.0, 2.0, -6.0]).of(0);
    parts[2] = pp("right_wing_tip", &RIGHT_TIP, [-56.0, 0.0, 0.0]).of(1);
    parts[3] = pp("left_wing", &LEFT_WING, [12.0, 2.0, -6.0]).of(0);
    parts[4] = pp("left_wing_tip", &LEFT_TIP, [56.0, 0.0, 0.0]).of(3);
    let mut side = 0;
    while side < 2 {
        let x = if side == 0 { -1.0 } else { 1.0 };
        let first = 5 + side * 6;
        parts[first] = pp("front_leg", &FRONT_LEG, [12.0 * x, 17.0, -6.0]).of(0);
        parts[first + 1] = pp("front_leg_tip", &FRONT_SHIN, [0.0, 20.0, -1.0]).of(first as u8);
        parts[first + 2] = pp("front_foot", &FRONT_FOOT, [0.0, 23.0, 0.0]).of(first as u8 + 1);
        parts[first + 3] = pp("hind_leg", &HIND_LEG, [16.0 * x, 13.0, 34.0]).of(0);
        parts[first + 4] = pp("hind_leg_tip", &HIND_SHIN, [0.0, 32.0, -4.0]).of(first as u8 + 3);
        parts[first + 5] = pp("hind_foot", &HIND_FOOT, [0.0, 31.0, 4.0]).of(first as u8 + 4);
        side += 1;
    }
    parts[HEAD] = pp("head", &HEAD_CUBES, [0.0; 3]);
    parts[HEAD + 1] = pp("jaw", &JAW, [0.0, 4.0, -8.0]).of(HEAD as u8);
    let mut i = 0;
    while i < NECK {
        parts[NECK_START + i] = pp(NECK_NAMES[i], &SPINE, [0.0; 3]);
        i += 1;
    }
    let mut i = 0;
    while i < TAIL {
        parts[TAIL_START + i] = pp(TAIL_NAMES[i], &SPINE, [0.0; 3]);
        i += 1;
    }
    parts
}

static DRAGON_PARTS: [PPart; PARTS] = parts();

fn dragon_layers(_: &Look, out: &mut Layers) {
    out.push(Layer::base(DRAGON_TEXTURE, DRAGON_TEX_SIZE));
    out.push(Layer::base(DRAGON_EYES, DRAGON_TEX_SIZE).glowing());
}

pub static DRAGON_MODEL: PModel = model(
    "minecraft:ender_dragon",
    1.0,
    &DRAGON_PARTS,
    dragon_layers,
    0.5,
)
.two_sided();

pub fn is_dragon(model: &PModel) -> bool {
    std::ptr::eq(model, &DRAGON_MODEL)
}

/// A dragon as drawn.
#[derive(Debug, Clone, Copy)]
pub struct DragonPose {
    pub position: Vec3,
    /// How many times the wings have beaten.
    pub flap: f32,
    /// It sits on the portal or hovers: the head hangs down.
    pub sitting: bool,
    /// The yaw (degrees) and the height (blocks) it had 1, 2, 3, ... ticks ago.
    pub trail: [[f32; 2]; DRAGON_TRAIL],
}

impl DragonPose {
    /// How far it turned to the left between two moments of the trail, in degrees.
    fn turn(&self, ago: usize, before: usize) -> f32 {
        let turn = self.trail[before][0] - self.trail[ago][0];
        (turn + 180.0).rem_euclid(360.0) - 180.0
    }

    fn climb(&self, ago: usize, before: usize) -> f32 {
        self.trail[ago][1] - self.trail[before][1]
    }
}

/// Keeps the quads that lie on the loaded part of the eye layer, whose UVs count from its corner.
pub fn keep_dragon_eyes(quads: &mut Vec<MobQuad>) {
    quads.retain(|quad| quad.uvs.iter().flatten().all(|v| (0.0..=0.5).contains(v)));
}

fn joint(pivot: Vec3, angles: Vec3) -> Mat4 {
    Joint { pivot, angles }.matrix()
}

/// The middle of the next segment of the neck or tail.
fn next_segment(at: Vec3, angles: Vec3) -> Vec3 {
    let (sin_x, cos_x) = angles.x.sin_cos();
    let (sin_y, cos_y) = angles.y.sin_cos();
    at + Vec3::new(-sin_y * cos_x, sin_x, -cos_y * cos_x) * SEGMENT
}

/// The part matrices of [`DRAGON_MODEL`] at `pose` (entity-relative like the quads of
/// [`PModel::emit`]).
pub fn pose_dragon(pose: &DragonPose, mats: &mut [Mat4; MAX_PARTS]) {
    let beat = pose.flap * TAU;
    let lift = (beat - 1.0).sin() + 1.0;
    let lift = 0.05 * (lift * lift + lift * 2.0);
    let root = Mat4::from_translation(pose.position)
        * Mat4::from_rotation_y((-pose.trail[7][0]).to_radians())
        * Mat4::from_rotation_x((10.0 * pose.climb(BODY, 2 * BODY)).to_radians())
        * Mat4::from_translation(Vec3::Z)
        * Mat4::from_scale(Vec3::new(-1.0, -1.0, 1.0))
        * Mat4::from_translation(Vec3::new(0.0, -1.501, 0.0))
        * joint(
            Vec3::new(0.0, 16.0 * lift - 32.0, -48.0),
            Vec3::new((2.0 * lift).to_radians(), 0.0, 0.0),
        );
    let bank = pose.turn(BODY, 2 * BODY);
    let (sin, cos) = beat.sin_cos();
    let tip = 0.75 * ((beat + 2.0).sin() + 0.5);
    let leg = 0.1 * lift;
    let angles = |index: usize| match index {
        0 => Vec3::new(0.0, 0.0, (1.5 * bank).to_radians()),
        1 => Vec3::new(0.125 - 0.2 * cos, 0.25, 0.1 + 0.8 * sin),
        2 => Vec3::new(0.0, 0.0, -tip),
        3 => Vec3::new(0.125 - 0.2 * cos, -0.25, -0.1 - 0.8 * sin),
        4 => Vec3::new(0.0, 0.0, tip),
        5 | 11 => Vec3::new(1.3 + leg, 0.0, 0.0),
        6 | 12 => Vec3::new(-0.5 - leg, 0.0, 0.0),
        7 | 13 => Vec3::new(0.75 + leg, 0.0, 0.0),
        8 | 14 => Vec3::new(1.0 + leg, 0.0, 0.0),
        9 | 15 => Vec3::new(0.5 + leg, 0.0, 0.0),
        10 | 16 => Vec3::new(0.75 + leg, 0.0, 0.0),
        _ => Vec3::ZERO,
    };
    for (index, part) in DRAGON_PARTS.iter().enumerate().take(HEAD) {
        let group = if index == 0 {
            root
        } else {
            mats[usize::from(part.parent)]
        };
        mats[index] = group * joint(Vec3::from(part.pivot), angles(index));
    }

    let droop = if pose.sitting { 7.5 } else { 0.0 };
    let mut at = Vec3::new(0.0, 20.0, -12.0);
    for i in 0..NECK {
        let segment = Vec3::new(
            0.15 * (0.45 * i as f32 + beat).cos()
                + (7.5 * pose.climb(BODY - i, BODY + 1) + droop * i as f32).to_radians(),
            (1.5 * pose.turn(BODY + 1, BODY - i)).to_radians(),
            (-0.75 * bank - 1.5 * pose.turn(BODY, BODY - i)).to_radians(),
        );
        mats[NECK_START + i] = root * joint(at, segment);
        at = next_segment(at, segment);
    }
    mats[HEAD] = root
        * joint(
            at,
            Vec3::new(
                if pose.sitting { PI / 4.0 } else { 0.0 },
                pose.turn(BODY + 1, 0).to_radians(),
                (-0.5 * bank - pose.turn(BODY, 0)).to_radians(),
            ),
        );
    mats[HEAD + 1] = mats[HEAD]
        * joint(
            Vec3::from(DRAGON_PARTS[HEAD + 1].pivot),
            Vec3::new(0.2 * (1.0 + sin), 0.0, 0.0),
        );

    let mut at = Vec3::new(0.0, 10.0, 60.0);
    let mut sway = 0.0;
    for i in 0..TAIL {
        sway += 0.05 * (0.45 * i as f32 + beat).sin();
        let behind = WAIST + 1 + i;
        let segment = Vec3::new(
            sway + (7.5 * pose.climb(behind, WAIST)).to_radians(),
            PI + (1.5 * pose.turn(WAIST, behind)).to_radians(),
            (1.5 * pose.turn(BODY, behind) + 0.75 * bank).to_radians(),
        );
        mats[TAIL_START + i] = root * joint(at, segment);
        at = next_segment(at, segment);
    }
}

#[cfg(test)]
mod tests {
    use super::super::passive_models::BASE;
    use super::*;

    /// A flying dragon of the real client: where it had been (worked out from its recorded yaw and
    /// height) and the part joints (x, y, z in pixels, then the angles) its model took.
    struct Recorded {
        flap: f32,
        trail: [[f32; 2]; DRAGON_TRAIL],
        parts: [(usize, [f32; 6]); 6],
    }

    /// `1.21.11-shots-newmobs/dragon_fly`, run 51201381430 in the fork, two frames.
    const RECORDED: [Recorded; 2] = [
        Recorded {
            flap: 2.1664,
            trail: [
                [-16.687, 0.0],
                [-11.869, -0.0663],
                [-6.244, -0.1357],
                [-0.619, -0.224],
                [4.809, -0.3123],
                [9.028, -0.3974],
                [12.656, -0.4635],
                [13.247, -0.5203],
                [17.466, -0.5295],
                [21.684, -0.5954],
                [25.838, -0.6612],
                [29.587, -0.727],
                [33.337, -0.7927],
                [36.956, -0.8584],
                [39.769, -0.924],
                [42.581, -0.9893],
                [45.262, -1.0545],
                [47.138, -1.1197],
                [49.012, -1.1845],
                [50.669, -1.2493],
                [50.981, -1.3169],
                [51.294, -1.4023],
                [51.497, -1.4876],
                [51.028, -1.5699],
            ],
            parts: [
                (0, [0.0, 3.0, 8.0, 0.0, 0.0, 0.4401]),
                (17, [17.084, 19.1803, -57.8575, 0.0, -0.5121, 0.3021]),
                (19, [0.0, 20.0, -12.0, 0.0826, -0.095, -0.22]),
                (23, [11.1223, 20.1099, -49.8836, -0.0931, -0.6421, 0.327]),
                (24, [0.0, 10.0, 60.0, 0.0347, 3.2398, 0.8565]),
                (35, [43.3025, 15.4671, 159.0298, -0.1455, 3.7029, 1.3196]),
            ],
        },
        Recorded {
            flap: 3.4391,
            trail: [
                [-167.487, 0.0],
                [-167.8, -0.0409],
                [-168.112, -0.1297],
                [-168.066, -0.2186],
                [-167.597, -0.2973],
                [-167.344, -0.3639],
                [-167.128, -0.3999],
                [-166.659, -0.4305],
                [-166.191, -0.4972],
                [-165.075, -0.5639],
                [-163.2, -0.6305],
                [-161.325, -0.6971],
                [-158.588, -0.7638],
                [-154.838, -0.8305],
                [-151.088, -0.8971],
                [-146.691, -0.9637],
                [-141.534, -1.0304],
                [-136.378, -1.0971],
                [-130.575, -1.1637],
                [-124.013, -1.2303],
                [-117.45, -1.2969],
                [-110.888, -1.3634],
                [-104.325, -1.43],
                [-97.762, -1.4966],
            ],
            parts: [
                (0, [0.0, 3.0, 8.0, 0.0, 0.0, 0.1085]),
                (17, [0.8524, 15.7134, -61.7191, 0.0, -0.0063, -0.0337]),
                (19, [0.0, 20.0, -12.0, -0.1351, -0.0056, -0.0542]),
                (23, [0.6769, 15.5495, -51.722, 0.0164, -0.0176, -0.0423]),
                (24, [0.0, 10.0, 60.0, 0.0099, 3.2133, 0.2835]),
                (35, [62.4468, -7.2569, 134.3036, -0.1877, 4.8057, 1.8759]),
            ],
        },
    ];

    #[test]
    fn neck_and_tail_follow_the_flight_like_the_real_clients() {
        for recorded in &RECORDED {
            let mut mats = [Mat4::IDENTITY; MAX_PARTS];
            pose_dragon(
                &DragonPose {
                    position: Vec3::ZERO,
                    flap: recorded.flap,
                    sitting: false,
                    trail: recorded.trail,
                },
                &mut mats,
            );
            let joints = recorded.parts.map(|(index, [x, y, z, rx, ry, rz])| {
                (index, joint(Vec3::new(x, y, z), Vec3::new(rx, ry, rz)))
            });
            let (body, body_joint) = joints[0];
            let root = mats[body] * body_joint.inverse();
            for (index, wanted) in joints {
                let wanted = root * wanted;
                assert!(
                    mats[index].abs_diff_eq(wanted, 0.02),
                    "{}: {:?} instead of {wanted:?}",
                    DRAGON_PARTS[index].name,
                    mats[index],
                );
            }
        }
    }

    #[test]
    fn the_eye_layer_keeps_only_faces_of_the_head() {
        let mats = [Mat4::IDENTITY; MAX_PARTS];
        let mut quads = Vec::new();
        DRAGON_MODEL.emit(&mats, BASE, 0.0, DRAGON_TEX_SIZE, &mut quads);
        for quad in &mut quads {
            for uv in &mut quad.uvs {
                uv[0] -= DRAGON_EYES_AT[0] as f32 / DRAGON_TEX_SIZE[0] as f32;
            }
        }
        keep_dragon_eyes(&mut quads);
        assert!(quads.iter().any(|quad| quad.part == "head"));
        assert!(quads.len() < DRAGON_MODEL.quad_count() / 2);
    }

    #[test]
    fn the_dragon_fits_the_part_budget() {
        const { assert!(PARTS <= MAX_PARTS) };
        assert_eq!(DRAGON_PARTS[HEAD].name, "head");
        assert_eq!(DRAGON_PARTS[PARTS - 1].name, "tail11");
    }
}
