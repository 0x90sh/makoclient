//! How a camel sits down and gets up: straight and smooth ways between key points, for every part that
//! moves. Times are in game ticks, values are pixels or degrees away from the standing camel.
//!
//! They were read off the recorded joints of a camel (`1.21.11-model-lead-sit/01_sit`, oracle run
//! 52325311378) with the times and the kind of every stretch left open: each time came out within 0.05
//! ticks of a whole one, and the ways pass the frames within 0.02 pixels and 0.1 degrees. The resting sway
//! of head and tail was taken away first.

use super::animal_poses::Rig;
use super::walks::{Key, PITCH, Turn, X, Y, YAW, Z, line, shift, smooth, value};

/// Sitting down. The last points are the pose of a camel that sits.
const SIT_DOWN: [Turn; 14] = [
    (
        "body",
        Y,
        &[
            line(0.0, 0.0),
            line(26.0, 0.0),
            line(36.0, 6.0),
            line(40.0, 19.9),
        ],
    ),
    (
        "body",
        Z,
        &[
            line(0.0, 0.0),
            line(26.0, 1.0),
            line(36.0, 1.0),
            line(40.0, 0.0),
        ],
    ),
    (
        "body",
        PITCH,
        &[
            line(0.0, 0.0),
            line(26.0, 30.0),
            line(36.0, 24.0),
            line(40.0, 0.0),
        ],
    ),
    (
        "head",
        PITCH,
        &[
            line(0.0, 0.0),
            line(14.0, -27.5),
            line(30.0, -21.25),
            line(40.0, 0.0),
        ],
    ),
    (
        "tail",
        PITCH,
        &[
            line(0.0, 5.0),
            line(34.0, 5.0),
            line(38.0, 80.0),
            line(40.0, 50.0),
        ],
    ),
    (
        "front_leg",
        Y,
        &[
            line(0.0, 0.0),
            line(20.0, 2.0),
            line(30.0, 2.0),
            line(34.0, 8.4),
            line(40.0, 20.6),
        ],
    ),
    (
        "front_leg",
        Z,
        &[
            line(0.0, 0.0),
            line(20.0, 11.0),
            line(30.0, 11.0),
            line(40.0, 12.0),
        ],
    ),
    (
        "front_leg",
        PITCH,
        &[line(0.0, 0.0), line(20.0, -30.0), line(30.0, -30.0), FOLDED],
    ),
    (
        "front_leg",
        YAW,
        &[line(0.0, 0.0), line(30.0, 0.0), line(40.0, -10.0)],
    ),
    (
        "hind_leg",
        X,
        &[
            line(0.0, 0.0),
            line(30.0, 0.0),
            line(34.0, 1.0),
            line(38.0, 0.5),
            line(40.0, 1.0),
        ],
    ),
    (
        "hind_leg",
        Y,
        &[
            line(0.0, 0.0),
            line(30.0, 0.0),
            line(34.0, 0.62),
            line(38.0, 11.25),
            line(40.0, 20.5),
        ],
    ),
    (
        "hind_leg",
        Z,
        &[
            line(0.0, 0.0),
            line(10.0, 0.0),
            line(30.0, 1.0),
            line(34.0, 0.25),
            line(38.0, 2.5),
            line(40.0, 5.0),
        ],
    ),
    (
        "hind_leg",
        PITCH,
        &[
            line(0.0, 0.0),
            line(10.0, 0.0),
            line(30.0, -10.0),
            line(34.0, -15.0),
            FOLDED,
        ],
    ),
    (
        "hind_leg",
        YAW,
        &[
            line(0.0, 0.0),
            line(30.0, 0.0),
            line(34.0, -3.0),
            line(38.0, -9.0),
            line(40.0, -15.0),
        ],
    ),
];
const FOLDED: Key = line(40.0, -90.0);

/// Getting up, over after [`UP`] ticks. It begins in the pose of a camel that sits.
const GET_UP: [Turn; 14] = [
    (
        "body",
        Y,
        &[
            line(0.0, 19.9),
            line(14.0, 19.9),
            smooth(28.0, 12.76),
            smooth(36.0, 10.1),
            line(46.0, 2.9),
            line(UP, 0.0),
        ],
    ),
    (
        "body",
        Z,
        &[
            line(0.0, 0.0),
            line(14.0, -3.0),
            smooth(28.0, -4.0),
            smooth(36.0, -4.0),
            line(46.0, -2.0),
            line(UP, 0.0),
        ],
    ),
    (
        "body",
        PITCH,
        &[
            line(0.0, 0.0),
            smooth(14.0, -17.5),
            smooth(36.0, -17.83),
            line(46.0, -5.83),
            line(UP, 0.0),
        ],
    ),
    (
        "head",
        PITCH,
        &[
            line(0.0, 0.0),
            line(6.0, 0.0),
            line(16.0, 55.0),
            line(40.0, 65.0),
            line(48.0, 0.0),
        ],
    ),
    (
        "tail",
        PITCH,
        &[
            line(0.0, 50.0),
            line(8.0, 55.0),
            line(18.0, 55.0),
            line(30.0, 17.5),
            line(UP, 5.0),
        ],
    ),
    (
        "front_leg",
        Y,
        &[
            line(0.0, 20.6),
            line(10.0, 20.6),
            line(22.0, 7.14),
            line(36.0, 1.27),
            line(46.0, 1.27),
            line(UP, 0.0),
        ],
    ),
    (
        "front_leg",
        Z,
        &[
            line(0.0, 12.0),
            line(10.0, 8.0),
            line(22.0, 4.42),
            line(36.0, -1.33),
            line(46.0, -0.33),
            line(UP, 0.0),
        ],
    ),
    (
        "front_leg",
        PITCH,
        &[
            line(0.0, -90.0),
            line(10.0, -90.0),
            line(22.0, -49.06),
            line(36.0, -22.5),
            line(46.0, -25.0),
            line(UP, 0.0),
        ],
    ),
    (
        "front_leg",
        YAW,
        &[line(0.0, -10.0), line(46.0, -10.0), line(UP, 0.0)],
    ),
    (
        "hind_leg",
        X,
        &[
            line(0.0, 1.0),
            line(6.0, -2.0),
            line(38.0, -2.0),
            line(44.0, -1.0),
            line(UP, 0.0),
        ],
    ),
    (
        "hind_leg",
        Y,
        &[
            line(0.0, 20.5),
            line(12.0, 20.5),
            line(22.0, 10.5),
            line(30.0, 0.4),
            line(38.0, 4.3),
            line(44.0, 2.5),
            line(UP, 0.0),
        ],
    ),
    (
        "hind_leg",
        Z,
        &[
            line(0.0, 5.0),
            line(6.0, 3.0),
            line(12.0, 3.0),
            line(22.0, 2.0),
            line(38.0, -9.8),
            line(44.0, -5.0),
            line(UP, 0.0),
        ],
    ),
    (
        "hind_leg",
        PITCH,
        &[
            line(0.0, -90.0),
            line(12.0, -90.0),
            line(22.0, -60.0),
            line(38.0, 35.0),
            line(44.0, 30.0),
            line(UP, 0.0),
        ],
    ),
    ("hind_leg", YAW, &[line(0.0, -15.0), line(6.0, 0.0)]),
];
const UP: f32 = 52.0;

/// Puts the parts of a camel where they are `since` ticks after it began to sit down (`sits`) or to get
/// up. Before it begins a camel keeps the pose it had.
pub(super) fn settle(rig: &mut Rig<'_>, sits: bool, since: f32) {
    let turns: &[Turn] = match sits {
        true if since < 0.0 => return,
        false if since >= UP => return,
        true => &SIT_DOWN,
        false => &GET_UP,
    };
    for (part, axis, keys) in turns {
        let by = value(keys, since.max(0.0));
        if part.ends_with("_leg") {
            // The points are those of the left leg; the right one mirrors them.
            let mirrored = matches!(*axis, X | YAW);
            rig.pair(part, |joint, side| {
                shift(joint, *axis, if mirrored { by * side } else { by });
            });
        } else {
            rig.with(part, |joint| shift(joint, *axis, by));
        }
    }
}
