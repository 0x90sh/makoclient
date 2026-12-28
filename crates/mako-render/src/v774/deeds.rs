//! What a frog and an armadillo do besides walking: the frog croaks, shoots its tongue and jumps, the
//! armadillo rolls up and out again. Key points in time, found in the parts recorded in the real client
//! frame by frame (`1.21.11-model-poses/po_frog` and `po_armadillo`, oracle run 52347594060): every 24th
//! (unrolling: 20th) of a second was a key at first, and those the frames did not need were taken out.

use glam::Vec3;

use super::animal_poses::Rig;
use super::passive_models::Look;
use super::walks::{PITCH, ROLL, Turn, X, Y, Z, line, play, smooth};

/// The poses of a frog that move it, by their number in entity data 6.
pub(super) const CROAKS: i32 = 8;
const USES_TONGUE: i32 = 9;
const JUMPS: i32 = 6;

/// The states of an armadillo, by their number in entity data 17.
const ROLLS_UP: i32 = 1;
const SCARED: i32 = 2;
const ROLLS_OUT: i32 = 3;

pub(super) fn frog(rig: &mut Rig<'_>, look: &Look) {
    match look.deed {
        CROAKS => play(rig, &CROAK, look.deed_for, 1.0),
        USES_TONGUE => play(rig, &TONGUE, look.deed_for, 1.0),
        JUMPS => play(rig, &JUMP, 0.0, 1.0),
        _ => {}
    }
}

/// How a frog's vocal sac and its tongue are stretched.
pub(super) fn frog_stretch(part: &str, look: &Look) -> Vec3 {
    match (part, look.deed) {
        ("croaking_body", CROAKS) => along(&CROAK_SIZE, look.deed_for),
        ("tongue", USES_TONGUE) => along(&TONGUE_SIZE, look.deed_for),
        _ => Vec3::ONE,
    }
}

fn along(line: &[(f32, [f32; 3])], seconds: f32) -> Vec3 {
    let at = line.partition_point(|(t, _)| *t <= seconds);
    match (at.checked_sub(1).and_then(|i| line.get(i)), line.get(at)) {
        (Some((t0, a)), Some((t1, b))) => {
            Vec3::from(*a).lerp(Vec3::from(*b), (seconds - t0) / (t1 - t0))
        }
        (Some((_, a)), None) | (None, Some((_, a))) => Vec3::from(*a),
        (None, None) => Vec3::ONE,
    }
}

pub(super) fn armadillo(rig: &mut Rig<'_>, look: &Look) {
    match look.deed {
        ROLLS_UP => play(rig, &ROLL_UP, look.deed_for, 1.0),
        SCARED => play(rig, &BALL, 0.0, 1.0),
        ROLLS_OUT => play(rig, &ROLL_OUT, look.deed_for, 1.0),
        _ => {}
    }
}

/// Whether only the ball is drawn: from a quarter of a second after it began to roll up until 1.25 seconds
/// after it began to roll out.
pub(super) fn is_ball(look: &Look) -> bool {
    match look.deed {
        ROLLS_UP => look.deed_for >= 0.25,
        SCARED => true,
        ROLLS_OUT => look.deed_for < 1.25,
        _ => false,
    }
}

/// Within 0.001 pixels of 79 ticks of frames.
const CROAK: [Turn; 1] = [(
    "croaking_body",
    Y,
    &[
        line(0.0, 0.0),
        line(0.4167, 0.0),
        line(0.4583, -1.0),
        line(2.9583, -1.0),
        line(3.0, 0.0),
    ],
)];

/// It swells once, then twice in a row.
const CROAK_SIZE: [(f32, [f32; 3]); 16] = [
    (0.0, [0.0, 0.0, 0.0]),
    (0.375, [0.0, 0.0, 0.0]),
    (0.4167, [1.0, 1.0, 1.0]),
    (0.4583, [1.0, 1.0, 1.0]),
    (0.5417, [1.3, 2.1, 1.6]),
    (0.625, [1.3, 2.1, 1.6]),
    (0.7083, [1.0, 1.0, 1.0]),
    (2.25, [1.0, 1.0, 1.0]),
    (2.3333, [1.3, 2.1, 1.6]),
    (2.4167, [1.3, 2.1, 1.6]),
    (2.5, [1.0, 1.0, 1.0]),
    (2.5833, [1.0, 1.0, 1.0]),
    (2.6667, [1.3, 2.1, 1.6]),
    (2.875, [1.3, 2.1, 1.6]),
    (2.9583, [1.0, 1.0, 1.0]),
    (3.0, [0.0, 0.0, 0.0]),
];

/// Within 0.7 degrees where the mouth shuts by 720 degrees a second, else within 0.1.
const TONGUE: [Turn; 2] = [
    (
        "head",
        PITCH,
        &[
            line(0.0, 0.0),
            line(0.0833, -60.0),
            line(0.4167, -60.0),
            line(0.5, 0.0),
        ],
    ),
    (
        "tongue",
        PITCH,
        &[
            line(0.0, 0.0),
            line(0.0833, 0.0),
            line(0.4167, -18.0),
            line(0.5, 0.0),
        ],
    ),
];

/// Half as wide and five times as long after a twelfth of a second.
const TONGUE_SIZE: [(f32, [f32; 3]); 4] = [
    (0.0, [1.0, 1.0, 1.0]),
    (0.0833, [1.0, 1.0, 1.0]),
    (0.1667, [0.5, 1.0, 5.0]),
    (0.4167, [1.0, 1.0, 1.0]),
];

/// A pose that does not move.
const JUMP: [Turn; 7] = [
    ("body", PITCH, &[line(0.0, -22.5)]),
    ("left_arm", PITCH, &[line(0.0, -56.1383)]),
    ("left_arm", Y, &[line(0.0, -1.0)]),
    ("right_arm", PITCH, &[line(0.0, -56.1383)]),
    ("right_arm", Y, &[line(0.0, -1.0)]),
    ("left_leg", PITCH, &[line(0.0, 45.0)]),
    ("right_leg", PITCH, &[line(0.0, 45.0)]),
];

/// Within 0.002 pixels and 0.03 degrees.
const ROLL_UP: [Turn; 24] = [
    (
        "body",
        Y,
        &[
            line(0.0, 0.0),
            line(0.1667, -5.0),
            line(0.2083, -6.0),
            line(0.25, -6.0),
            line(0.375, 1.0),
        ],
    ),
    (
        "body",
        Z,
        &[line(0.0, 0.0), line(0.1667, 0.0), line(0.2083, -1.0)],
    ),
    (
        "head",
        Y,
        &[line(0.0, 0.0), line(0.1667, 1.0), line(0.2083, -2.0)],
    ),
    (
        "head",
        Z,
        &[
            line(0.0, 0.0),
            line(0.1667, 0.0),
            line(0.2083, 1.0),
            line(0.25, 1.0),
            line(0.2917, 6.0),
            line(0.375, 7.0),
        ],
    ),
    (
        "head",
        PITCH,
        &[line(0.0, 0.0), line(0.1667, 17.5), line(0.25, -72.5)],
    ),
    (
        "tail",
        Z,
        &[line(0.0, 0.0), line(0.1667, 0.0), line(0.2083, -2.0)],
    ),
    (
        "cube",
        Y,
        &[
            line(0.0, -3.0),
            line(0.1667, -8.0),
            line(0.2083, -7.0),
            line(0.25, -7.0),
            line(0.375, 0.0),
            line(0.4167, -1.0),
            line(0.4583, -0.6),
            line(0.5, 0.0),
        ],
    ),
    (
        "cube",
        PITCH,
        &[
            line(0.0, 0.0),
            line(0.1667, 0.0),
            line(0.4167, -2.5),
            line(0.4583, 5.0),
            line(0.5, 0.0),
        ],
    ),
    (
        "left_front_leg",
        X,
        &[line(0.0, 0.0), line(0.1667, 0.0), line(0.2083, 1.0)],
    ),
    (
        "right_front_leg",
        X,
        &[line(0.0, 0.0), line(0.1667, 0.0), line(0.2083, -1.0)],
    ),
    (
        "left_front_leg",
        Y,
        &[
            line(0.0, 0.0),
            line(0.125, -3.75),
            line(0.1667, -8.78),
            line(0.2083, -9.0),
            line(0.25, -9.0),
            line(0.375, -2.0),
        ],
    ),
    (
        "right_front_leg",
        Y,
        &[
            line(0.0, 0.0),
            line(0.125, -3.75),
            line(0.1667, -8.78),
            line(0.2083, -9.0),
            line(0.25, -9.0),
            line(0.375, -2.0),
        ],
    ),
    (
        "left_front_leg",
        Z,
        &[
            line(0.0, 0.0),
            line(0.125, 0.0),
            line(0.1667, 0.84),
            line(0.2083, -1.0),
            line(0.25, -1.0),
            line(0.375, 3.0),
        ],
    ),
    (
        "right_front_leg",
        Z,
        &[
            line(0.0, 0.0),
            line(0.125, 0.0),
            line(0.1667, 0.84),
            line(0.2083, -1.0),
            line(0.25, -1.0),
            line(0.375, 3.0),
        ],
    ),
    (
        "left_front_leg",
        PITCH,
        &[
            line(0.0, 0.0),
            line(0.1667, -12.5),
            line(0.2083, -35.0),
            line(0.25, -85.0),
        ],
    ),
    (
        "right_front_leg",
        PITCH,
        &[
            line(0.0, 0.0),
            line(0.1667, -27.5),
            line(0.2083, -32.5),
            line(0.25, -85.0),
        ],
    ),
    (
        "left_hind_leg",
        X,
        &[line(0.0, 0.0), line(0.25, 0.0), line(0.375, -1.0)],
    ),
    (
        "right_hind_leg",
        X,
        &[line(0.0, 0.0), line(0.25, 0.0), line(0.375, 1.0)],
    ),
    (
        "left_hind_leg",
        Y,
        &[
            line(0.0, 0.0),
            line(0.125, -3.75),
            line(0.1667, -6.26),
            line(0.2083, -8.0),
            line(0.25, -8.0),
            line(0.375, -3.0),
        ],
    ),
    (
        "right_hind_leg",
        Y,
        &[
            line(0.0, 0.0),
            line(0.125, -3.75),
            line(0.1667, -6.26),
            line(0.2083, -8.0),
            line(0.25, -8.0),
            line(0.375, -3.0),
        ],
    ),
    (
        "left_hind_leg",
        Z,
        &[
            line(0.0, 0.0),
            line(0.125, -1.5),
            line(0.1667, -2.84),
            line(0.2083, -2.0),
            line(0.25, -2.0),
            line(0.375, -6.0),
        ],
    ),
    (
        "right_hind_leg",
        Z,
        &[
            line(0.0, 0.0),
            line(0.125, -1.5),
            line(0.1667, -2.84),
            line(0.2083, -2.0),
            line(0.25, -2.0),
            line(0.375, -6.0),
        ],
    ),
    (
        "left_hind_leg",
        PITCH,
        &[line(0.0, 0.0), line(0.1667, -45.0)],
    ),
    (
        "right_hind_leg",
        PITCH,
        &[line(0.0, 0.0), line(0.1667, -35.0)],
    ),
];

/// The pose under the ball, for whoever looks at its parts; nothing of it is drawn.
const BALL: [Turn; 15] = [
    ("head", Y, &[line(0.0, -0.1)]),
    ("head", Z, &[line(0.0, 5.2)]),
    ("head", PITCH, &[line(0.0, -70.0)]),
    ("left_front_leg", X, &[line(0.0, 1.0)]),
    ("right_front_leg", X, &[line(0.0, -1.0)]),
    ("left_front_leg", Y, &[line(0.0, -3.0)]),
    ("right_front_leg", Y, &[line(0.0, -3.0)]),
    ("left_front_leg", Z, &[line(0.0, 4.0)]),
    ("right_front_leg", Z, &[line(0.0, 4.0)]),
    ("left_front_leg", PITCH, &[line(0.0, -90.0)]),
    ("right_front_leg", PITCH, &[line(0.0, -90.0)]),
    ("left_hind_leg", Y, &[line(0.0, -3.0)]),
    ("right_hind_leg", Y, &[line(0.0, -3.0)]),
    ("left_hind_leg", Z, &[line(0.0, -2.0)]),
    ("right_hind_leg", Z, &[line(0.0, -2.0)]),
];

/// Within 0.06 pixels and 0.7 degrees. No keys were found
/// for the front legs' turns: their recorded curve, a point every 40th of a second and one where the turn starts, stands in.
const ROLL_OUT: [Turn; 24] = [
    (
        "body",
        Y,
        &[
            line(0.0, 0.0),
            line(1.1, 0.0),
            line(1.2, -4.0),
            line(1.25, -5.0),
            line(1.3, -4.0),
            line(1.4, 1.0),
            line(1.5, 0.0),
        ],
    ),
    (
        "head",
        Y,
        &[
            line(0.0, -1.0),
            line(0.1, -1.0),
            line(0.15, -2.1),
            line(0.25, -1.03),
            line(0.7, -1.1),
            line(0.75, -4.1),
            line(0.85, -5.1),
            line(0.9, -0.1),
            line(0.95, -0.9),
            line(1.05, -0.9),
            line(1.1, -2.6),
            line(1.15, -2.4),
            line(1.2, 0.0),
        ],
    ),
    (
        "head",
        Z,
        &[
            line(0.0, 5.2),
            line(0.05, 0.2),
            line(0.1, 0.2),
            line(0.15, 1.2),
            line(0.25, 0.13),
            line(0.65, 0.13),
            line(0.7, 0.2),
            line(0.75, 2.2),
            line(0.85, 3.2),
            line(0.9, 0.2),
            line(0.95, -0.8),
            line(1.05, 0.0),
            line(1.1, 0.2),
        ],
    ),
    (
        "head",
        PITCH,
        &[
            line(0.0, -50.0),
            line(0.1, -50.0),
            line(0.15, 0.0),
            line(0.7, 0.0),
            line(0.85, -2.5),
            line(0.9, 0.0),
            line(0.95, -7.5),
            line(1.05, 0.0),
            line(1.1, 7.5),
        ],
    ),
    (
        "cube",
        Y,
        &[
            line(0.0, 0.0),
            line(0.05, -1.6),
            line(0.15, -0.5),
            line(0.25, 0.0),
            line(0.7, 0.0),
            line(0.75, -1.2),
            line(0.85, -1.7),
            line(0.9, 0.0),
            line(0.95, -1.3),
            line(1.05, 0.0),
            line(1.2, -5.0),
            line(1.25, -8.0),
            line(1.5, -1.0),
        ],
    ),
    (
        "cube",
        PITCH,
        &[
            line(0.0, 0.0),
            line(0.05, 15.0),
            line(0.15, -7.5),
            line(0.25, 0.0),
            line(0.7, 0.0),
            line(0.75, -17.5),
            line(0.85, -25.0),
            line(0.9, 0.0),
            line(0.95, 12.5),
            line(1.05, 0.0),
        ],
    ),
    (
        "right_front_leg",
        X,
        &[line(0.0, -1.0), line(1.3, -1.0), line(1.4, 0.0)],
    ),
    (
        "right_front_leg",
        Y,
        &[
            line(0.0, -2.0),
            line(1.1, -2.0),
            line(1.2, -7.0),
            line(1.3, -3.0),
            line(1.4, 0.0),
        ],
    ),
    (
        "left_front_leg",
        X,
        &[
            line(0.0, 1.0),
            line(1.1, 1.0),
            smooth(1.2, 1.0),
            smooth(1.25, 1.06),
            smooth(1.3, 1.0),
            smooth(1.4, 0.0),
        ],
    ),
    (
        "left_front_leg",
        Y,
        &[
            line(0.0, -2.0),
            line(0.75, -2.0),
            smooth(0.8, -1.94),
            smooth(0.9, -1.69),
            smooth(0.95, -1.58),
            smooth(1.0, -1.56),
            smooth(1.05, -1.68),
            line(1.1, -1.96),
            smooth(1.2, -8.0),
            smooth(1.25, -5.05),
            line(1.3, -3.02),
            smooth(1.4, 0.0),
        ],
    ),
    (
        "left_hind_leg",
        X,
        &[
            line(0.0, 0.0),
            line(1.2, 0.0),
            line(1.3, 1.0),
            line(1.35, 1.0),
            line(1.4, 0.0),
        ],
    ),
    (
        "right_hind_leg",
        X,
        &[
            line(0.0, 0.0),
            line(1.2, 0.0),
            line(1.3, -1.0),
            line(1.4, 0.0),
        ],
    ),
    (
        "left_hind_leg",
        Y,
        &[
            line(0.0, -3.0),
            line(1.1, -3.0),
            line(1.2, -8.0),
            line(1.3, -3.0),
            line(1.35, -3.0),
            line(1.4, 0.0),
        ],
    ),
    (
        "right_hind_leg",
        Y,
        &[
            line(0.0, -3.0),
            line(1.1, -3.0),
            line(1.2, -8.0),
            line(1.3, -3.0),
            line(1.4, 0.0),
        ],
    ),
    (
        "left_hind_leg",
        Z,
        &[line(0.0, -2.0), line(1.2, -2.0), line(1.3, 0.0)],
    ),
    (
        "right_hind_leg",
        Z,
        &[line(0.0, -2.0), line(1.2, -2.0), line(1.3, 0.0)],
    ),
    (
        "left_hind_leg",
        ROLL,
        &[
            line(0.0, 0.0),
            line(1.1, 0.0),
            line(1.3, -30.0),
            line(1.4, 0.0),
        ],
    ),
    (
        "right_hind_leg",
        ROLL,
        &[
            line(0.0, 0.0),
            line(1.1, 0.0),
            line(1.3, 30.0),
            line(1.4, 0.0),
        ],
    ),
    (
        "left_front_leg",
        Z,
        &[
            line(0.0, 1.99),
            line(0.0354, 2.15),
            line(0.05, 2.02),
            line(0.075, 1.62),
            line(0.1, 1.08),
            line(0.125, 0.49),
            line(0.15, -0.01),
            line(0.175, -0.21),
            line(0.2, -0.54),
            line(0.225, -0.73),
            line(0.25, -1.0),
            line(0.55, -1.0),
            line(0.56, -0.89),
            line(0.575, -0.67),
            line(0.6, -0.21),
            line(0.625, 0.39),
            line(0.65, 0.97),
            line(0.675, 1.5),
            line(0.7, 1.89),
            line(0.725, 2.56),
            line(0.75, 2.67),
            line(0.775, 2.67),
            line(0.8, 2.65),
            line(0.85, 2.57),
            line(0.9, 2.45),
            line(0.925, 2.38),
            line(0.95, 2.32),
            line(1.0, 2.18),
            line(1.025, 2.12),
            line(1.05, 2.07),
            line(1.075, 2.03),
            line(1.1, 2.0),
            line(1.125, 1.96),
            line(1.15, 2.03),
            line(1.175, 2.05),
            line(1.2, 2.03),
            line(1.225, 1.58),
            line(1.25, 1.0),
            line(1.275, 0.43),
            line(1.3, -0.03),
            line(1.325, -0.07),
            line(1.35, -0.06),
            line(1.375, -0.02),
            line(1.4, 0.0),
        ],
    ),
    (
        "left_front_leg",
        PITCH,
        &[
            line(0.0, -89.77),
            line(0.0354, -93.41),
            line(0.05, -90.0),
            line(0.1, -78.74),
            line(0.125, -73.55),
            line(0.15, -67.55),
            line(0.175, -61.75),
            line(0.2, -56.38),
            line(0.225, -50.54),
            line(0.25, -45.0),
            line(0.55, -45.0),
            line(0.56, -51.42),
            line(0.575, -68.59),
            line(0.6, -87.44),
            line(0.625, -88.64),
            line(0.7, -92.03),
            line(0.75, -94.12),
            line(0.775, -95.01),
            line(0.8, -95.83),
            line(0.825, -96.52),
            line(0.85, -97.03),
            line(0.875, -97.42),
            line(0.9, -97.6),
            line(0.925, -97.6),
            line(0.95, -97.31),
            line(0.975, -96.85),
            line(1.0, -96.1),
            line(1.025, -95.03),
            line(1.05, -93.78),
            line(1.075, -92.01),
            line(1.1, -90.16),
            line(1.125, -83.17),
            line(1.15, -72.0),
            line(1.175, -59.1),
            line(1.2, -45.21),
            line(1.225, -31.03),
            line(1.25, -18.19),
            line(1.275, -7.55),
            line(1.3, 0.72),
            line(1.325, 7.33),
            line(1.35, 5.61),
            line(1.375, 2.04),
            line(1.4, -0.01),
        ],
    ),
    (
        "left_front_leg",
        ROLL,
        &[
            line(0.0, 0.0),
            line(0.6, -0.01),
            line(0.65, 0.12),
            line(0.725, 0.69),
            line(0.85, 1.88),
            line(0.875, 2.05),
            line(0.9, 2.16),
            line(0.925, 2.23),
            line(0.95, 2.21),
            line(0.975, 2.12),
            line(1.0, 1.93),
            line(1.025, 1.63),
            line(1.05, 1.25),
            line(1.1, 0.06),
            line(1.125, -2.47),
            line(1.15, -6.77),
            line(1.175, -11.68),
            line(1.2, -16.87),
            line(1.225, -21.96),
            line(1.25, -26.11),
            line(1.275, -28.89),
            line(1.3, -30.52),
            line(1.325, -26.75),
            line(1.35, -16.88),
            line(1.375, -6.7),
            line(1.4, 0.01),
        ],
    ),
    (
        "right_front_leg",
        Z,
        &[
            line(0.0, 1.99),
            line(0.0354, 2.23),
            line(0.05, 2.0),
            line(0.075, 1.63),
            line(0.1, 1.25),
            line(0.125, 0.9),
            line(0.15, 0.5),
            line(0.175, 0.12),
            line(0.2, -0.24),
            line(0.225, -0.63),
            line(0.25, -1.0),
            line(0.55, -1.0),
            line(0.56, -0.85),
            line(0.575, -0.56),
            line(0.6, 0.06),
            line(0.625, 0.86),
            line(0.65, 1.61),
            line(0.675, 2.26),
            line(0.7, 2.65),
            line(0.725, 2.58),
            line(0.75, 2.55),
            line(0.9, 2.31),
            line(0.925, 2.28),
            line(1.1, 2.0),
            line(1.2, 2.0),
            line(1.3, 0.0),
            line(1.4, 0.0),
        ],
    ),
    (
        "right_front_leg",
        PITCH,
        &[
            line(0.0, -89.77),
            line(0.0354, -93.41),
            line(0.05, -90.0),
            line(0.1, -78.74),
            line(0.125, -73.55),
            line(0.15, -67.55),
            line(0.175, -61.75),
            line(0.2, -56.38),
            line(0.225, -50.54),
            line(0.25, -45.0),
            line(0.55, -45.0),
            line(0.56, -52.26),
            line(0.575, -71.97),
            line(0.6, -92.45),
            line(0.625, -93.61),
            line(0.65, -94.67),
            line(0.675, -95.68),
            line(0.7, -96.6),
            line(0.725, -97.43),
            line(0.75, -98.2),
            line(0.775, -98.81),
            line(0.8, -99.31),
            line(0.825, -99.67),
            line(0.85, -99.85),
            line(0.875, -99.89),
            line(0.9, -99.72),
            line(0.925, -99.37),
            line(0.95, -98.76),
            line(0.975, -97.99),
            line(1.0, -96.94),
            line(1.025, -95.59),
            line(1.05, -94.13),
            line(1.1, -90.17),
            line(1.125, -82.9),
            line(1.15, -71.65),
            line(1.175, -58.73),
            line(1.2, -44.9),
            line(1.225, -30.81),
            line(1.25, -18.07),
            line(1.275, -7.52),
            line(1.3, 0.71),
            line(1.325, 7.33),
            line(1.35, 5.61),
            line(1.375, 2.04),
            line(1.4, -0.01),
        ],
    ),
    (
        "right_front_leg",
        ROLL,
        &[
            line(0.0, 0.0),
            line(0.6, 0.01),
            line(0.65, -0.12),
            line(0.725, -0.69),
            line(0.85, -1.88),
            line(0.875, -2.05),
            line(0.9, -2.16),
            line(0.925, -2.23),
            line(0.95, -2.21),
            line(0.975, -2.12),
            line(1.0, -1.93),
            line(1.025, -1.63),
            line(1.05, -1.25),
            line(1.1, -0.06),
            line(1.125, 2.47),
            line(1.15, 6.77),
            line(1.175, 11.68),
            line(1.2, 16.87),
            line(1.225, 21.96),
            line(1.25, 26.11),
            line(1.275, 28.89),
            line(1.3, 30.52),
            line(1.325, 26.75),
            line(1.35, 16.88),
            line(1.375, 6.7),
            line(1.4, -0.01),
        ],
    ),
];
