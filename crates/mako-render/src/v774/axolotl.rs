//! The pose of an axolotl. It lies, crawls, hovers, swims or plays dead, and is a mix of them on the way
//! from one to the other. Read off the recorded parts of `1.21.11-model-mobs` (oracle runs 52115108719 and
//! 52117287179): every angle of every pose with its frequency left open, then the mix. In all 1,848 frames
//! the worst angle is 0.0002 radians off.

use std::f32::consts::{FRAC_PI_2, FRAC_PI_4};

use glam::Vec3;

use super::animal_poses::Rig;
use super::mob_models::MobPose;
use super::passive_models::Look;

/// How far an axolotl plays dead, is in the water, on the ground and moves, 0 to 1.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct AxolotlLook {
    pub dead: f32,
    pub water: f32,
    pub ground: f32,
    pub moving: f32,
}

/// Angles in radians, those of the paired parts for the left one.
#[derive(Debug, Clone, Copy, Default)]
struct Stance {
    lift: f32,
    pitch: f32,
    roll: f32,
    head: Vec3,
    tail: f32,
    side_gills: f32,
    top_gills: f32,
    front_leg: Vec3,
    hind_leg: Vec3,
}

impl Stance {
    fn add(&mut self, share: f32, other: Self) {
        self.lift += share * other.lift;
        self.pitch += share * other.pitch;
        self.roll += share * other.roll;
        self.head += share * other.head;
        self.tail += share * other.tail;
        self.side_gills += share * other.side_gills;
        self.top_gills += share * other.top_gills;
        self.front_leg += share * other.front_leg;
        self.hind_leg += share * other.hind_leg;
    }
}

fn lies(age: f32) -> Stance {
    let (sin, twice) = ((age * 0.09).sin(), (age * 0.18).cos());
    let gills = 0.625 - 0.15 * sin + 0.025 * twice;
    Stance {
        head: Vec3::new(-0.045 + 0.18 * sin + 0.045 * twice, 0.0, -0.2),
        tail: -0.05 - 0.2 * sin - 0.05 * twice,
        side_gills: -gills,
        top_gills: gills,
        front_leg: Vec3::new(0.8, 2.3, -0.5),
        hind_leg: Vec3::new(1.1, 1.0, 0.0),
        ..Stance::default()
    }
}

/// Crawling, and the right legs, which step in turn with the left ones.
fn crawls(age: f32) -> (Stance, [Vec3; 2]) {
    let ((sin, cos), twice) = ((age * 0.11).sin_cos(), (age * 0.22).cos());
    let gills = 0.56 - 0.16 * sin - 0.04 * twice;
    let step = 0.4 * cos - 0.1 * twice;
    let stance = Stance {
        head: Vec3::Y * 0.09 * cos,
        tail: 0.09 * cos,
        side_gills: -gills,
        top_gills: gills,
        front_leg: Vec3::new(1.0996, FRAC_PI_2 - 0.7 * cos, 0.0),
        hind_leg: Vec3::new(0.9425, 1.4 + step, -0.1),
        ..Stance::default()
    };
    let right = [
        Vec3::new(1.0996, -FRAC_PI_2 - 0.7 * cos, 0.0),
        Vec3::new(0.9425, -1.1 + step, 0.0),
    ];
    (stance, right)
}

fn hovers(age: f32) -> Stance {
    let (sin, cos) = (age * 0.075).sin_cos();
    Stance {
        lift: -0.15 * sin,
        pitch: -0.15 + 0.075 * cos,
        head: Vec3::X * (0.15 - 0.075 * cos),
        tail: 0.5 * cos,
        side_gills: -0.19 - 0.3 * cos,
        top_gills: 0.2 * cos,
        front_leg: Vec3::new(FRAC_PI_4 - 0.2 * cos, 2.042, 0.0),
        hind_leg: Vec3::new(2.3562 - 0.11 * cos, 0.4712, 1.7279),
        ..Stance::default()
    }
}

/// Swimming along the look, `pitch` radians down.
fn swims(age: f32, pitch: f32) -> Stance {
    let (sin, cos) = (age * 0.33).sin_cos();
    Stance {
        lift: -0.45 * cos,
        pitch: pitch + 0.13 * sin,
        head: Vec3::X * -0.234 * sin,
        tail: 0.3 * (age * 0.297).cos(),
        side_gills: 0.9 + 0.3 * sin,
        top_gills: -0.8 - 0.5 * sin,
        front_leg: Vec3::new(1.885, -0.1 - 0.2 * cos, FRAC_PI_2),
        hind_leg: Vec3::new(1.885, -0.4 * sin, FRAC_PI_2),
        ..Stance::default()
    }
}

const DEAD: Stance = Stance {
    lift: 0.0,
    pitch: -0.15,
    roll: 0.35,
    head: Vec3::ZERO,
    tail: 0.0,
    side_gills: 0.0,
    top_gills: 0.0,
    front_leg: Vec3::new(FRAC_PI_4, 2.042, 0.0),
    hind_leg: Vec3::new(1.4137, 1.0996, FRAC_PI_4),
};

pub(super) fn axolotl(rig: &mut Rig<'_>, pose: &MobPose, look: &Look) {
    let AxolotlLook {
        dead,
        water,
        ground,
        moving,
    } = look.axolotl;
    let still = 1.0 - moving;
    let crawl = ground.min(moving);
    let (crawling, right_legs) = crawls(pose.age);
    let mut stance = Stance::default();
    for (share, part) in [
        (dead, DEAD),
        (water.min(still), hovers(pose.age)),
        (
            water.min(moving),
            swims(pose.age, pose.head_pitch.to_radians()),
        ),
        (ground.min(still), lies(pose.age)),
        (crawl, crawling),
    ] {
        stance.add(share, part);
    }
    // The whole body turns where the head of others does.
    rig.with("body", |body| {
        body.pivot.y += stance.lift;
        body.angles = Vec3::new(stance.pitch, pose.head_yaw.to_radians(), stance.roll);
    });
    rig.with("head", |head| head.angles = stance.head);
    rig.with("tail", |tail| tail.angles.y = stance.tail);
    rig.with("top_gills", |gills| gills.angles.x = stance.top_gills);
    rig.pair("gills", |gills, side| {
        gills.angles.y = side * stance.side_gills;
    });
    let legs = [stance.front_leg, stance.hind_leg];
    for ((name, left), right) in ["front_leg", "hind_leg"]
        .into_iter()
        .zip(legs)
        .zip(right_legs)
    {
        rig.pair(name, |leg, side| {
            leg.angles = if side > 0.0 {
                left
            } else {
                // A right leg takes the mirrored left one's place, then goes on to its own step.
                let mirrored = Vec3::new(left.x, -left.y, -left.z);
                mirrored + (right - mirrored) * crawl
            };
        });
    }
}
