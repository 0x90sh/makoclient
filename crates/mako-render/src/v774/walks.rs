//! The walks of the camel, the sniffer and the armadillo and the sway of a resting camel: key points in
//! time for every part that moves. They were fitted to the parts recorded in the real client while the
//! animals walked in circles at an even pace, grown up and as babies (`1.21.11-model-walks`, oracle run
//! 52176242891). The keys go through the 4630 recorded frames within 0.3 degrees and 0.03 pixels.

use std::f32::consts::PI;

use glam::{Mat4, Vec3};

use super::animal_poses::Rig;
use super::mob_models::MobPose;
use super::passive_models::Look;
use super::young;
use crate::player_model::Joint;

/// A point of a motion: seconds, the value there, and whether the way to it is smooth or a line.
#[derive(Debug, Clone, Copy)]
pub(super) struct Key {
    at: f32,
    value: f32,
    smooth: bool,
}

pub(super) const fn line(at: f32, value: f32) -> Key {
    Key {
        at,
        value,
        smooth: false,
    }
}

pub(super) const fn smooth(at: f32, value: f32) -> Key {
    Key {
        at,
        value,
        smooth: true,
    }
}

/// A part, what of it moves, and how.
pub(super) type Turn = (&'static str, usize, &'static [Key]);

/// Pixels along the axes, then degrees about them.
pub(super) const X: usize = 0;
pub(super) const Y: usize = 1;
pub(super) const Z: usize = 2;
pub(super) const PITCH: usize = 3;
pub(super) const YAW: usize = 4;
const ROLL: usize = 5;

/// The value at `seconds`. A smooth way is the cubic through the two keys before and the two after.
pub(super) fn value(keys: &[Key], seconds: f32) -> f32 {
    let next = keys.partition_point(|key| key.at <= seconds);
    let (Some(to), Some(from)) = (
        keys.get(next),
        next.checked_sub(1).and_then(|i| keys.get(i)),
    ) else {
        return keys.last().map_or(0.0, |key| key.value);
    };
    let t = (seconds - from.at) / (to.at - from.at);
    let (b, c) = (from.value, to.value);
    if !to.smooth {
        return b + (c - b) * t;
    }
    let a = keys[next.saturating_sub(2)].value;
    let d = keys[(next + 1).min(keys.len() - 1)].value;
    0.5 * (2.0 * b
        + (c - a) * t
        + (2.0 * a - 5.0 * b + 4.0 * c - d) * t * t
        + (3.0 * b - a - 3.0 * c + d) * t * t * t)
}

fn play(rig: &mut Rig<'_>, turns: &[Turn], seconds: f32, amount: f32) {
    for (part, axis, keys) in turns {
        let by = value(keys, seconds) * amount;
        rig.with(part, |joint| shift(joint, *axis, by));
    }
}

/// Moves a joint along an axis or turns it about one.
pub(super) fn shift(joint: &mut Joint, axis: usize, by: f32) {
    match axis {
        X => joint.pivot.x += by,
        Y => joint.pivot.y += by,
        Z => joint.pivot.z += by,
        PITCH => joint.angles.x += by * PI / 180.0,
        YAW => joint.angles.y += by * PI / 180.0,
        _ => joint.angles.z += by * PI / 180.0,
    }
}

/// 1.5 seconds over 15 units of walking, full at two fifths of a run.
pub(super) fn camel(rig: &mut Rig<'_>, pose: &MobPose, look: &Look) {
    let seconds = (pose.limb_swing * 0.1).rem_euclid(1.5);
    let amount = (pose.limb_amount * 2.5).min(1.0);
    play(rig, &CAMEL, seconds, amount);
    let roll = (value(&CAMEL_ROLL, seconds) * amount).to_radians();
    let size = pose.scale * if pose.baby { young::CAMEL.whole } else { 1.0 };
    let middle = Vec3::Y * ORIGIN * size;
    rig.lean = Mat4::from_translation(middle)
        * Mat4::from_rotation_z(roll)
        * Mat4::from_translation(-middle);
    play(rig, &CAMEL_IDLE, look.idle, 1.0);
    if let Some(seconds) = look.dash {
        play(rig, &CAMEL_DASH, seconds.rem_euclid(DASH), 1.0);
    }
    rig.with("head", |head| {
        head.angles.x += (TIRED * look.tired).to_radians()
    });
}

/// 2 seconds over 4.4 units; it lifts its feet all the way however slowly it goes.
pub(super) fn sniffer(rig: &mut Rig<'_>, pose: &MobPose, _: &Look) {
    let seconds = (pose.limb_swing * 0.45).rem_euclid(2.0);
    play(rig, &SNIFFER, seconds, (pose.limb_amount * 100.0).min(1.0));
}

/// 1.4583 seconds over 1.8 units, full at two fifths of a run.
pub(super) fn armadillo(rig: &mut Rig<'_>, pose: &MobPose, _: &Look) {
    let seconds = (pose.limb_swing * 0.825).rem_euclid(1.4583);
    play(rig, &ARMADILLO, seconds, (pose.limb_amount * 2.5).min(1.0));
}

/// The whole camel rolls about the origin of its model, which is so many blocks above its feet.
const ORIGIN: f32 = 1.501;
const CAMEL_ROLL: [Key; 3] = [smooth(0.0, 2.5), smooth(1.0, -2.5), smooth(1.5, 2.5)];

const CAMEL: [Turn; 14] = [
    (
        "left_front_leg",
        Y,
        &[
            smooth(0.0, 0.0),
            smooth(0.75, 0.0),
            smooth(1.2083, -4.0),
            smooth(1.5, 0.0),
        ],
    ),
    (
        "left_front_leg",
        PITCH,
        &[smooth(0.0, -22.5), smooth(0.75, 22.5), smooth(1.5, -22.5)],
    ),
    (
        "right_front_leg",
        Y,
        &[
            smooth(0.0, 0.0),
            smooth(0.4583, -4.0),
            smooth(0.75, 0.0),
            smooth(1.5, 0.0),
        ],
    ),
    (
        "right_front_leg",
        PITCH,
        &[smooth(0.0, 22.5), smooth(0.75, -22.5), smooth(1.5, 22.5)],
    ),
    (
        "left_hind_leg",
        Y,
        &[
            smooth(0.0, 0.21),
            smooth(0.75, 0.0),
            smooth(1.0833, -4.0),
            line(1.375, 0.0),
            line(1.5, 0.21),
        ],
    ),
    (
        "left_hind_leg",
        PITCH,
        &[
            smooth(0.0, -20.44),
            smooth(0.75, 22.5),
            line(1.375, -22.5),
            line(1.5, -20.44),
        ],
    ),
    (
        "right_hind_leg",
        Y,
        &[
            smooth(0.0, 0.0),
            smooth(0.375, -4.0),
            smooth(0.625, 0.0),
            smooth(1.5, 0.0),
        ],
    ),
    (
        "right_hind_leg",
        PITCH,
        &[smooth(0.0, 22.5), smooth(0.625, -22.5), smooth(1.5, 22.5)],
    ),
    (
        "head",
        PITCH,
        &[
            smooth(0.0, 2.5),
            smooth(0.375, -2.5),
            smooth(0.75, 2.5),
            smooth(1.125, -2.5),
            smooth(1.5, 2.5),
        ],
    ),
    ("tail", PITCH, &[line(0.0, 15.94), line(1.5, 15.94)]),
    (
        "tail",
        YAW,
        &[smooth(0.0, -8.43), smooth(0.75, 8.43), smooth(1.5, -8.43)],
    ),
    (
        "tail",
        ROLL,
        &[smooth(0.0, 20.94), smooth(0.75, -20.94), smooth(1.5, 20.94)],
    ),
    (
        "left_ear",
        ROLL,
        &[
            smooth(0.0, 0.0),
            smooth(0.375, -22.5),
            smooth(0.75, 0.0),
            smooth(1.125, -22.5),
            smooth(1.5, 0.0),
        ],
    ),
    (
        "right_ear",
        ROLL,
        &[
            smooth(0.0, 0.0),
            smooth(0.375, 22.5),
            smooth(0.75, 0.0),
            smooth(1.125, 22.5),
            smooth(1.5, 0.0),
        ],
    ),
];

/// Four seconds of a sway of head and tail; the ears flick twice in the middle.
const CAMEL_IDLE: [Turn; 5] = [
    (
        "head",
        PITCH,
        &[smooth(0.0, 0.0), smooth(2.0, -2.5), smooth(4.0, 0.0)],
    ),
    (
        "tail",
        YAW,
        &[
            smooth(0.0, 0.0),
            smooth(1.0, 0.43),
            smooth(3.0, -0.29),
            smooth(4.0, 0.0),
        ],
    ),
    (
        "tail",
        ROLL,
        &[
            smooth(0.0, 0.0),
            smooth(1.0, -4.98),
            smooth(3.0, 3.37),
            smooth(4.0, 0.0),
        ],
    ),
    (
        "left_ear",
        ROLL,
        &[
            line(0.0, 0.0),
            line(2.5, 0.0),
            smooth(2.625, 67.5),
            smooth(2.75, 0.0),
            smooth(2.875, 67.5),
            smooth(3.0, 0.0),
            line(4.0, 0.0),
        ],
    ),
    (
        "right_ear",
        ROLL,
        &[
            line(0.0, 0.0),
            line(2.5, 0.0),
            smooth(2.625, -67.5),
            smooth(2.75, 0.0),
            smooth(2.875, -67.5),
            smooth(3.0, 0.0),
            line(4.0, 0.0),
        ],
    ),
];

/// A camel's dash: there and back twice in half a second, over and over until it ends. The keys go through
/// the recorded frames of `1.21.11-model-dash` (oracle run 52334807539).
const DASH: f32 = 0.5;
const fn there_and_back(rest: f32, middle: f32) -> [Key; 5] {
    [
        smooth(0.0, rest),
        smooth(0.125, middle),
        smooth(0.25, rest),
        smooth(0.375, middle),
        smooth(DASH, rest),
    ]
}
const CAMEL_DASH: [Turn; 13] = [
    ("body", PITCH, &[line(0.0, 5.0)]),
    ("head", PITCH, &there_and_back(10.0, 0.0)),
    ("left_ear", YAW, &[line(0.0, -67.5)]),
    ("right_ear", YAW, &[line(0.0, 67.5)]),
    ("tail", PITCH, &there_and_back(67.5, 112.5)),
    ("left_front_leg", PITCH, &there_and_back(-90.0, 45.0)),
    ("left_front_leg", YAW, &there_and_back(0.0, -1.78)),
    ("left_front_leg", ROLL, &there_and_back(0.0, 1.78)),
    ("right_front_leg", PITCH, &there_and_back(45.0, -90.0)),
    ("right_front_leg", YAW, &there_and_back(1.78, 0.0)),
    ("right_front_leg", ROLL, &there_and_back(-1.78, 0.0)),
    ("left_hind_leg", PITCH, &there_and_back(90.0, -45.0)),
    ("right_hind_leg", PITCH, &there_and_back(-45.0, 90.0)),
];
/// How far the head hangs down right after the dash began, in degrees.
const TIRED: f32 = 45.0;

const SNIFFER: [Turn; 24] = [
    (
        "body",
        Y,
        &[
            line(0.0, 0.0),
            line(0.2083, 0.0),
            line(0.375, 1.0),
            line(1.0, 0.0),
            line(1.2083, 0.0),
            line(1.375, 1.0),
            line(2.0, 0.0),
        ],
    ),
    (
        "body",
        PITCH,
        &[
            line(0.0, 1.0),
            line(0.5, -1.0),
            line(1.0, 1.0),
            line(1.5, -1.0),
            line(2.0, 1.0),
        ],
    ),
    (
        "body",
        ROLL,
        &[line(0.0, -2.5), line(1.0, 2.5), line(2.0, -2.5)],
    ),
    (
        "head",
        PITCH,
        &[
            smooth(0.0, 7.5),
            smooth(0.1667, 9.0),
            smooth(0.875, -1.0),
            smooth(1.25, 7.0),
            smooth(1.75, 5.0),
            smooth(2.0, 7.5),
        ],
    ),
    (
        "left_ear",
        ROLL,
        &[
            smooth(0.0, -2.5),
            smooth(0.5, -7.5),
            smooth(1.0, -2.5),
            smooth(1.5, -7.5),
            smooth(2.0, -2.5),
        ],
    ),
    (
        "right_ear",
        ROLL,
        &[
            smooth(0.0, 2.5),
            smooth(0.5, 7.5),
            smooth(1.0, 2.5),
            smooth(1.5, 7.5),
            smooth(2.0, 2.5),
        ],
    ),
    (
        "left_front_leg",
        Y,
        &[
            line(0.0, 0.0),
            line(1.0, 0.0),
            line(1.75, -4.0),
            line(2.0, 0.0),
        ],
    ),
    (
        "left_front_leg",
        Z,
        &[
            line(0.0, 0.0),
            line(0.1667, -1.0),
            line(1.0, 3.0),
            line(1.75, -1.0),
            line(2.0, 0.0),
        ],
    ),
    (
        "left_front_leg",
        PITCH,
        &[
            line(0.0, -35.0),
            line(0.1667, 0.0),
            line(1.0, 0.0),
            line(1.5833, 35.0),
            line(2.0, -35.0),
        ],
    ),
    (
        "right_front_leg",
        Y,
        &[
            line(0.0, 0.0),
            line(0.75, -4.0),
            line(1.0, 0.0),
            line(2.0, 0.0),
        ],
    ),
    (
        "right_front_leg",
        Z,
        &[
            line(0.0, 3.0),
            line(0.75, -1.0),
            line(1.0, 0.0),
            line(1.1667, -1.0),
            line(2.0, 3.0),
        ],
    ),
    (
        "right_front_leg",
        PITCH,
        &[
            line(0.0, 0.0),
            line(0.5833, 35.0),
            line(1.0, -35.0),
            line(1.1667, 0.0),
            line(2.0, 0.0),
        ],
    ),
    (
        "left_mid_leg",
        Y,
        &[
            line(0.0, 0.0),
            line(0.1667, 0.0),
            line(0.9167, -4.0),
            line(1.1667, 0.0),
            line(2.0, 0.0),
        ],
    ),
    (
        "left_mid_leg",
        Z,
        &[
            line(0.0, 2.0),
            line(0.1667, 3.0),
            line(0.9167, -1.0),
            line(1.1667, 0.0),
            line(1.3333, -2.0),
            line(2.0, 2.0),
        ],
    ),
    (
        "left_mid_leg",
        PITCH,
        &[
            line(0.0, 0.0),
            line(0.1667, 0.0),
            line(0.75, 35.0),
            line(1.1667, -35.0),
            line(1.3333, 0.0),
            line(2.0, 0.0),
        ],
    ),
    (
        "right_mid_leg",
        Y,
        &[
            line(0.0, -2.67),
            line(0.1667, 0.0),
            line(1.1667, 0.0),
            line(1.9167, -4.0),
            line(2.0, -2.67),
        ],
    ),
    (
        "right_mid_leg",
        Z,
        &[
            line(0.0, -0.67),
            line(0.1667, 0.0),
            line(0.3333, -2.0),
            line(1.1667, 3.0),
            line(1.9167, -1.0),
            line(2.0, -0.67),
        ],
    ),
    (
        "right_mid_leg",
        PITCH,
        &[
            line(0.0, -7.0),
            line(0.1667, -35.0),
            line(0.3333, 0.0),
            line(1.1667, 0.0),
            line(1.75, 35.0),
            line(2.0, -7.0),
        ],
    ),
    (
        "left_hind_leg",
        Y,
        &[
            line(0.0, -2.22),
            line(0.3333, -4.0),
            line(0.5833, 0.0),
            line(1.5833, 0.0),
            line(2.0, -2.22),
        ],
    ),
    (
        "left_hind_leg",
        Z,
        &[
            line(0.0, 0.78),
            line(0.3333, -1.0),
            line(0.5833, 0.0),
            line(0.75, -2.0),
            line(1.0, -0.5),
            line(1.5833, 2.0),
            line(2.0, 0.78),
        ],
    ),
    (
        "left_hind_leg",
        PITCH,
        &[
            line(0.0, 25.0),
            line(0.1667, 35.0),
            line(0.5833, -35.0),
            line(0.75, 0.0),
            line(1.5833, 0.0),
            line(2.0, 25.0),
        ],
    ),
    (
        "right_hind_leg",
        Y,
        &[
            line(0.0, 0.0),
            line(0.5833, 0.0),
            line(1.3333, -4.0),
            line(1.5833, 0.0),
            line(2.0, 0.0),
        ],
    ),
    (
        "right_hind_leg",
        Z,
        &[
            line(0.0, -0.5),
            line(0.5833, 2.0),
            line(1.0, 0.78),
            line(1.3333, -1.0),
            line(1.5833, 0.0),
            line(1.75, -2.0),
            line(2.0, -0.5),
        ],
    ),
    (
        "right_hind_leg",
        PITCH,
        &[
            line(0.0, 0.0),
            line(0.5833, 0.0),
            line(1.1667, 35.0),
            line(1.5833, -35.0),
            line(1.75, 0.0),
            line(2.0, 0.0),
        ],
    ),
];

const ARMADILLO: [Turn; 16] = [
    (
        "body",
        Y,
        &[
            smooth(0.0, 0.0),
            smooth(0.25, 0.2),
            smooth(0.5, 0.0),
            smooth(0.7083, 0.0),
            smooth(0.9583, 0.2),
            smooth(1.25, 0.0),
            smooth(1.4583, 0.0),
        ],
    ),
    (
        "body",
        ROLL,
        &[
            smooth(0.0, 0.0),
            smooth(0.25, 4.58),
            smooth(0.2917, 6.85),
            smooth(0.5, 0.0),
            smooth(0.7083, 0.0),
            smooth(0.9583, -4.58),
            smooth(1.0, -6.85),
            smooth(1.25, 0.0),
            smooth(1.4583, 0.0),
        ],
    ),
    (
        "head",
        ROLL,
        &[
            line(0.0, 0.0),
            line(0.25, -2.5),
            line(0.5, 0.0),
            line(0.7083, 0.0),
            line(1.0, 2.5),
            line(1.25, 0.0),
            line(1.4583, 0.0),
        ],
    ),
    (
        "tail",
        PITCH,
        &[
            line(0.0, 0.0),
            line(0.5, -9.17),
            line(0.75, 5.0),
            line(1.2083, -8.23),
            line(1.4583, 0.0),
        ],
    ),
    (
        "left_front_leg",
        Y,
        &[
            line(0.0, 0.0),
            line(1.0, 0.0),
            line(1.2917, -1.0),
            line(1.4583, 0.0),
        ],
    ),
    (
        "left_front_leg",
        Z,
        &[
            line(0.0, 0.0),
            line(0.25, -0.5),
            line(0.5, 0.0),
            line(1.0, -0.5),
            line(1.4583, 0.0),
        ],
    ),
    (
        "left_front_leg",
        PITCH,
        &[
            line(0.0, -50.0),
            line(0.25, 0.0),
            line(0.5, 0.0),
            line(0.75, 50.0),
            line(1.0, 50.0),
            line(1.2917, -20.0),
            line(1.4583, -50.0),
        ],
    ),
    (
        "right_hind_leg",
        Y,
        &[
            line(0.0, 0.0),
            line(1.0, 0.0),
            line(1.2917, -1.0),
            line(1.4583, 0.0),
        ],
    ),
    (
        "right_hind_leg",
        Z,
        &[
            line(0.0, 0.0),
            line(0.25, -0.5),
            line(0.5, 0.0),
            line(1.0, -0.5),
            line(1.4583, 0.0),
        ],
    ),
    (
        "right_hind_leg",
        PITCH,
        &[
            line(0.0, -50.0),
            line(0.25, 0.0),
            line(0.5, 0.0),
            line(0.75, 50.0),
            line(1.0, 50.0),
            line(1.2917, -20.0),
            line(1.4583, -50.0),
        ],
    ),
    (
        "right_front_leg",
        Y,
        &[
            line(0.0, 0.0),
            line(0.25, 0.0),
            line(0.5417, -1.0),
            line(0.7083, 0.0),
            line(1.4583, 0.0),
        ],
    ),
    (
        "right_front_leg",
        Z,
        &[
            line(0.0, -0.25),
            line(0.25, -0.5),
            line(0.7083, 0.0),
            line(0.9583, -0.5),
            line(1.2083, 0.0),
            line(1.4583, -0.25),
        ],
    ),
    (
        "right_front_leg",
        PITCH,
        &[
            line(0.0, 50.0),
            line(0.2917, 50.0),
            line(0.5417, -20.0),
            line(0.7083, -50.0),
            line(0.9583, 0.0),
            line(1.2083, 0.0),
            line(1.4583, 50.0),
        ],
    ),
    (
        "left_hind_leg",
        Y,
        &[
            line(0.0, 0.0),
            line(0.25, 0.0),
            line(0.5417, -1.0),
            line(0.7083, 0.0),
            line(1.4583, 0.0),
        ],
    ),
    (
        "left_hind_leg",
        Z,
        &[
            line(0.0, -0.25),
            line(0.25, -0.5),
            line(0.7083, 0.0),
            line(0.9583, -0.5),
            line(1.2083, 0.0),
            line(1.4583, -0.25),
        ],
    ),
    (
        "left_hind_leg",
        PITCH,
        &[
            line(0.0, 50.0),
            line(0.25, 50.0),
            line(0.5417, -20.0),
            line(0.7083, -50.0),
            line(0.9583, 0.0),
            line(1.2083, 0.0),
            line(1.4583, 50.0),
        ],
    ),
];
