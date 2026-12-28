//! Cows, chickens, sheep and shulkers: what their colour and kind changes. The boxes have the sizes of the
//! textures' nets. Where the horns, coats, the crest and the tail feathers sit was searched with pictures of
//! the real client from eight sides (`1.21.11-shots-kinds`, oracle run 52193586833); the joints are
//! recorded (`1.21.11-shots-zoo`, oracle run 52192576991).

use std::f32::consts::{FRAC_PI_2, PI, TAU};

use glam::{Mat3, Mat4, Vec3};

use super::animal_poses::Rig;
use super::mob_models::MobPose;
use super::passive_models::{
    BASE, DECOR, LEG_SWING, Layer, Layers, Look, PModel, PPart, STATE_A, STATE_B, dye, model, pp,
};
use super::young;
use crate::mob_parts::{Cube, c};

macro_rules! tex {
    ($p:literal) => {
        concat!("assets/minecraft/textures/entity/", $p)
    };
}

/// What only a cow or chicken from a cold place has, and one from a warm place; `DECOR` holds what only
/// the common cow has.
const COLD: u8 = STATE_A;
const WARM: u8 = STATE_B;

const LONG_LEG: [Cube; 1] = [c([0.0, 16.0], [-2.0, 0.0, -2.0], [4.0, 12.0, 4.0])];

const COW_HEAD: [Cube; 1] = [c([0.0, 0.0], [-4.0, -4.0, -6.0], [8.0, 8.0, 6.0])];
const COW_BODY: [Cube; 2] = [
    c([18.0, 4.0], [-6.0, -10.0, -7.0], [12.0, 18.0, 10.0]),
    c([52.0, 0.0], [-2.0, 2.0, -8.0], [4.0, 6.0, 1.0]),
];
const COW_HORNS: [Cube; 3] = [
    c([22.0, 0.0], [-5.0, -5.0, -4.0], [1.0, 3.0, 1.0]),
    c([22.0, 0.0], [4.0, -5.0, -4.0], [1.0, 3.0, 1.0]),
    c([1.0, 33.0], [-3.0, 1.0, -7.0], [6.0, 3.0, 1.0]),
];
const COLD_COW_MUZZLE: [Cube; 1] = [c([9.0, 33.0], [-3.0, 1.0, -7.0], [6.0, 3.0, 1.0])];
const COLD_COW_HORN_L: [Cube; 1] = [c([0.0, 40.0], [-1.5, -3.0, -0.5], [2.0, 6.0, 2.0])];
const COLD_COW_HORN_R: [Cube; 1] = [c([0.0, 32.0], [-1.5, -4.5, -0.5], [2.0, 6.0, 2.0])];
const COLD_COW_COAT: [Cube; 1] =
    [c([20.0, 32.0], [-6.0, -10.0, -7.0], [12.0, 18.0, 10.0]).grow(0.5)];
const WARM_COW_HORNS: [Cube; 5] = [
    c([1.0, 33.0], [-3.0, 1.0, -7.0], [6.0, 3.0, 1.0]),
    c([27.0, 0.0], [-8.0, -3.0, -5.0], [4.0, 2.0, 2.0]),
    c([39.0, 0.0], [-8.0, -5.0, -5.0], [2.0, 2.0, 2.0]),
    c([27.0, 0.0], [4.0, -3.0, -5.0], [4.0, 2.0, 2.0]).flip(),
    c([39.0, 0.0], [6.0, -5.0, -5.0], [2.0, 2.0, 2.0]).flip(),
];

static COW_PARTS: [PPart; 12] = [
    pp("head", &COW_HEAD, [0.0, 4.0, -8.0]).look(),
    pp("body", &COW_BODY, [0.0, 5.0, 2.0]).rot(FRAC_PI_2, 0.0, 0.0),
    pp("right_hind_leg", &LONG_LEG, [-4.0, 12.0, 7.0]).limb(0.0, LEG_SWING),
    pp("left_hind_leg", &LONG_LEG, [4.0, 12.0, 7.0]).limb(PI, LEG_SWING),
    pp("right_front_leg", &LONG_LEG, [-4.0, 12.0, -5.0]).limb(PI, LEG_SWING),
    pp("left_front_leg", &LONG_LEG, [4.0, 12.0, -5.0]).limb(0.0, LEG_SWING),
    pp("common_horns", &COW_HORNS, [0.0; 3]).of(0).mask(DECOR),
    pp("cold_muzzle", &COLD_COW_MUZZLE, [0.0; 3])
        .of(0)
        .mask(COLD),
    pp("cold_left_horn", &COLD_COW_HORN_L, [5.5, -2.5, -5.0])
        .rot(FRAC_PI_2, 0.0, 0.0)
        .of(0)
        .mask(COLD),
    pp("cold_right_horn", &COLD_COW_HORN_R, [-4.5, -2.5, -3.5])
        .rot(FRAC_PI_2, 0.0, 0.0)
        .of(0)
        .mask(COLD),
    pp("cold_coat", &COLD_COW_COAT, [0.0; 3]).of(1).mask(COLD),
    pp("warm_horns", &WARM_COW_HORNS, [0.0; 3]).of(0).mask(WARM),
];

fn cow_layers(look: &Look, out: &mut Layers) {
    let (path, own) = match look.variant {
        0 => (tex!("cow/cold_cow.png"), COLD),
        2 => (tex!("cow/warm_cow.png"), WARM),
        _ => (tex!("cow/temperate_cow.png"), DECOR),
    };
    out.push(Layer::base(path, [64, 64]).on(BASE | own, 0.0));
}

const CHICKEN_HEAD: [Cube; 1] = [c([0.0, 0.0], [-2.0, -6.0, -2.0], [4.0, 6.0, 3.0])];
const CHICKEN_BEAK: [Cube; 1] = [c([14.0, 0.0], [-2.0, -4.0, -4.0], [4.0, 2.0, 2.0])];
const CHICKEN_WATTLE: [Cube; 1] = [c([14.0, 4.0], [-1.0, -2.0, -3.0], [2.0, 2.0, 2.0])];
const CHICKEN_BODY: [Cube; 1] = [c([0.0, 9.0], [-3.0, -4.0, -3.0], [6.0, 8.0, 6.0])];
const CHICKEN_LEG: [Cube; 1] = [c([26.0, 0.0], [-1.0, 0.0, -3.0], [3.0, 5.0, 3.0])];
const CHICKEN_WING_R: [Cube; 1] = [c([24.0, 13.0], [0.0, 0.0, -3.0], [1.0, 4.0, 6.0])];
const CHICKEN_WING_L: [Cube; 1] = [c([24.0, 13.0], [-1.0, 0.0, -3.0], [1.0, 4.0, 6.0])];
const COLD_CHICKEN_CREST: [Cube; 1] = [c([44.0, 0.0], [-3.0, -7.0, -2.0], [6.0, 3.0, 4.0])];
const COLD_CHICKEN_TAIL: [Cube; 1] = [c([38.0, 9.0], [0.0, 3.0, -1.0], [0.0, 3.0, 5.0])];

static CHICKEN_PARTS: [PPart; 10] = [
    pp("head", &CHICKEN_HEAD, [0.0, 15.0, -4.0]).look(),
    pp("body", &CHICKEN_BODY, [0.0, 16.0, 0.0]).rot(FRAC_PI_2, 0.0, 0.0),
    pp("beak", &CHICKEN_BEAK, [0.0; 3]).of(0),
    pp("red_thing", &CHICKEN_WATTLE, [0.0; 3]).of(0),
    pp("right_leg", &CHICKEN_LEG, [-2.0, 19.0, 1.0]).limb(0.0, LEG_SWING),
    pp("left_leg", &CHICKEN_LEG, [1.0, 19.0, 1.0]).limb(PI, LEG_SWING),
    pp("right_wing", &CHICKEN_WING_R, [-4.0, 13.0, 0.0]),
    pp("left_wing", &CHICKEN_WING_L, [4.0, 13.0, 0.0]),
    pp("cold_crest", &COLD_CHICKEN_CREST, [0.0; 3])
        .of(0)
        .mask(COLD),
    pp("cold_tail", &COLD_CHICKEN_TAIL, [0.0; 3])
        .of(1)
        .mask(COLD),
];

fn chicken_layers(look: &Look, out: &mut Layers) {
    let (path, own) = match look.variant {
        0 => (tex!("chicken/cold_chicken.png"), COLD),
        2 => (tex!("chicken/warm_chicken.png"), 0),
        _ => (tex!("chicken/temperate_chicken.png"), 0),
    };
    out.push(Layer::base(path, [64, 32]).on(BASE | own, 0.0));
}

fn chicken(rig: &mut Rig<'_>, pose: &MobPose, _: &Look) {
    if !pose.on_ground {
        let flap = (pose.age * 0.9).sin() + 1.0;
        rig.with("right_wing", |j| j.angles.z = flap);
        rig.with("left_wing", |j| j.angles.z = -flap);
    }
}

const SHEEP_HEAD: [Cube; 1] = [c([0.0, 0.0], [-3.0, -4.0, -6.0], [6.0, 6.0, 8.0])];
const SHEEP_BODY: [Cube; 1] = [c([28.0, 8.0], [-4.0, -10.0, -7.0], [8.0, 16.0, 6.0])];
const WOOL_HEAD: [Cube; 1] = [c([0.0, 0.0], [-3.0, -4.0, -4.0], [6.0, 6.0, 6.0]).grow(0.6)];
const WOOL_BODY: [Cube; 1] = [c([28.0, 8.0], [-4.0, -10.0, -7.0], [8.0, 16.0, 6.0]).grow(1.75)];
const WOOL_LEG: [Cube; 1] = [c([0.0, 16.0], [-2.0, 0.0, -2.0], [4.0, 6.0, 4.0]).grow(0.5)];

static SHEEP_PARTS: [PPart; 12] = [
    pp("head", &SHEEP_HEAD, [0.0, 6.0, -8.0]).look(),
    pp("body", &SHEEP_BODY, [0.0, 5.0, 2.0]).rot(FRAC_PI_2, 0.0, 0.0),
    pp("right_hind_leg", &LONG_LEG, [-3.0, 12.0, 7.0]).limb(0.0, LEG_SWING),
    pp("left_hind_leg", &LONG_LEG, [3.0, 12.0, 7.0]).limb(PI, LEG_SWING),
    pp("right_front_leg", &LONG_LEG, [-3.0, 12.0, -5.0]).limb(PI, LEG_SWING),
    pp("left_front_leg", &LONG_LEG, [3.0, 12.0, -5.0]).limb(0.0, LEG_SWING),
    pp("wool_head", &WOOL_HEAD, [0.0; 3]).of(0).mask(DECOR),
    pp("wool_body", &WOOL_BODY, [0.0; 3]).of(1).mask(DECOR),
    pp("wool_right_hind_leg", &WOOL_LEG, [0.0; 3])
        .of(2)
        .mask(DECOR),
    pp("wool_left_hind_leg", &WOOL_LEG, [0.0; 3])
        .of(3)
        .mask(DECOR),
    pp("wool_right_front_leg", &WOOL_LEG, [0.0; 3])
        .of(4)
        .mask(DECOR),
    pp("wool_left_front_leg", &WOOL_LEG, [0.0; 3])
        .of(5)
        .mask(DECOR),
];

/// The colour of a sheep's wool: three quarters of the dye's, and 230 of 255 for white. Measured on sheep of
/// all sixteen colours against our own without a colour, pixel by pixel.
pub fn wool(colour: u8) -> [f32; 3] {
    match colour & 15 {
        0 => [230.0 / 255.0; 3],
        colour => dye(colour as i8).map(|c| c * 0.75),
    }
}

/// The wool of a sheep named `jeb_` that is `age` ticks old: from one colour to the next in 25 ticks. Fitted
/// to 34 pictures over 166 ticks (`1.21.11-shots-kinds/jeb`, oracle run 52193586833).
pub fn rainbow_wool(age: f32) -> [f32; 3] {
    const TICKS: f32 = 25.0;
    let step = (age.max(0.0) / TICKS) % 16.0;
    let (from, to) = (wool(step as u8), wool(step as u8 + 1));
    let share = step.fract();
    [0, 1, 2].map(|i| from[i] + (to[i] - from[i]) * share)
}

fn sheep_layers(look: &Look, out: &mut Layers) {
    let size = [64, 32];
    out.push(Layer::base(tex!("sheep/sheep.png"), size));
    if look.wool != wool(0) {
        out.push(Layer::base(tex!("sheep/sheep_wool_undercoat.png"), size).tinted(look.wool));
    }
    if !look.flag {
        out.push(
            Layer::base(tex!("sheep/sheep_wool.png"), size)
                .on(DECOR, 0.0)
                .tinted(look.wool),
        );
    }
}

/// The head goes down 9 pixels to the grass, that of a baby half as far.
fn sheep(rig: &mut Rig<'_>, pose: &MobPose, look: &Look) {
    if look.grazes > 0.0 {
        let deep = if pose.baby { 4.5 } else { 9.0 };
        rig.with("head", |j| {
            j.pivot.y += deep * look.grazes;
            j.angles.x = look.chews;
        });
    }
}

const SHULKER_LID: [Cube; 1] = [c([0.0, 0.0], [-8.0, -16.0, -8.0], [16.0, 12.0, 16.0])];
const SHULKER_BASE: [Cube; 1] = [c([0.0, 28.0], [-8.0, -8.0, -8.0], [16.0, 8.0, 16.0])];
const SHULKER_HEAD: [Cube; 1] = [c([0.0, 52.0], [-3.0, 0.0, -3.0], [6.0, 6.0, 6.0])];

static SHULKER_PARTS: [PPart; 3] = [
    // Lid and base share their planes where they overlap, and what is drawn last stays: the base, as in
    // the real client.
    pp("lid", &SHULKER_LID, [0.0, 24.0, 0.0]),
    pp("base", &SHULKER_BASE, [0.0, 24.0, 0.0]),
    pp("head", &SHULKER_HEAD, [0.0, 12.0, 0.0]).look(),
];

/// By dye, and without one.
const SHULKER_TEXTURES: [&str; 17] = [
    tex!("shulker/shulker_white.png"),
    tex!("shulker/shulker_orange.png"),
    tex!("shulker/shulker_magenta.png"),
    tex!("shulker/shulker_light_blue.png"),
    tex!("shulker/shulker_yellow.png"),
    tex!("shulker/shulker_lime.png"),
    tex!("shulker/shulker_pink.png"),
    tex!("shulker/shulker_gray.png"),
    tex!("shulker/shulker_light_gray.png"),
    tex!("shulker/shulker_cyan.png"),
    tex!("shulker/shulker_purple.png"),
    tex!("shulker/shulker_blue.png"),
    tex!("shulker/shulker_brown.png"),
    tex!("shulker/shulker_green.png"),
    tex!("shulker/shulker_red.png"),
    tex!("shulker/shulker_black.png"),
    tex!("shulker/shulker.png"),
];

fn shulker_layers(look: &Look, out: &mut Layers) {
    let path = SHULKER_TEXTURES[usize::from(look.variant).min(16)];
    out.push(Layer::base(path, [64, 64]));
}

/// The lid of a shulker that is `look.lid` open: it rises in half a wave, makes one turn and floats up and
/// down when more than half open. Within 0.001 pixels and 0.001 radians of 67 recorded frames
/// (`1.21.11-shots-zoo/near_shulker`, oracle run 52192576991). Where it sits is read off the recorded
/// matrices of all six sides (`1.21.11-shots-kinds2/shulker_faces_*`, oracle run 52197354986).
fn shulker(rig: &mut Rig<'_>, pose: &MobPose, look: &Look) {
    let middle = Vec3::Y * 0.5;
    rig.lean = Mat4::from_rotation_y(PI)
        * Mat4::from_translation(middle)
        * Mat4::from_mat3(shulker_turn(look.side))
        * Mat4::from_translation(-middle);
    // Its head looks where it did before the body was turned round.
    rig.with("head", |j| j.angles.y -= PI);
    let open = (1.0 - (look.lid * PI).cos()) / 2.0;
    let float = if look.lid > 0.5 {
        (pose.age * 0.1).sin() * 0.7
    } else {
        0.0
    };
    rig.with("lid", |j| {
        j.pivot.y = 24.0 - 16.0 * open + float;
        j.angles.y = if look.lid > 0.3 {
            open.powi(4) * TAU
        } else {
            0.0
        };
    });
}

/// Turns a shulker about the middle of its block, away from the side it sits on.
fn shulker_turn(side: u8) -> Mat3 {
    let turn = |right: Vec3, up: Vec3| Mat3::from_cols(right, up, right.cross(up));
    match side {
        1 => turn(Vec3::X, -Vec3::Y),
        2 => turn(Vec3::X, Vec3::Z),
        3 => turn(-Vec3::X, -Vec3::Z),
        4 => turn(-Vec3::Z, Vec3::X),
        5 => turn(Vec3::Z, -Vec3::X),
        _ => Mat3::IDENTITY,
    }
}

pub static FARM_MODELS: &[PModel] = &[
    model("minecraft:cow", 1.0, &COW_PARTS, cow_layers, 0.7).with_young(&young::COW),
    model(
        "minecraft:chicken",
        1.0,
        &CHICKEN_PARTS,
        chicken_layers,
        0.3,
    )
    .with_young(&young::CHICKEN)
    .acting(chicken),
    model("minecraft:sheep", 1.0, &SHEEP_PARTS, sheep_layers, 0.7)
        .with_young(&young::SHEEP)
        .acting(sheep),
    model(
        "minecraft:shulker",
        1.0,
        &SHULKER_PARTS,
        shulker_layers,
        0.0,
    )
    .acting(shulker),
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mob_parts::MAX_PARTS;

    /// Place and turn of the recorded lid at an age and an opening.
    #[test]
    fn a_shulkers_lid_moves_like_the_recorded_one() {
        let model = super::super::passive_models::passive_model("minecraft:shulker").unwrap();
        let lid = model.part_index("lid").unwrap();
        for (age, open, y, turn) in [
            (1.02, 0.001, 24.0, 0.0),
            (5.12, 0.206, 22.3825, 0.0),
            (7.12, 0.306, 20.5795, 0.0131),
            (9.04, 0.402, 18.4248, 0.0926),
            (38.78, 1.0, 7.5299, TAU),
        ] {
            let look = Look {
                lid: open,
                ..Look::default()
            };
            let pose = MobPose {
                age,
                ..MobPose::default()
            };
            let mut mats = [Mat4::IDENTITY; MAX_PARTS];
            model.pose_parts(&pose, &look, &mut mats);
            let place = mats[lid].transform_point3(Vec3::ZERO);
            assert!((1.501 - place.y - y / 16.0).abs() < 1e-3, "{open}: {place}");
            let front = mats[lid].transform_vector3(Vec3::Z);
            let shut = mats[model.part_index("base").unwrap()].transform_vector3(Vec3::Z);
            let angle = front.angle_between(shut);
            assert!(
                (angle - (turn % TAU)).abs() < 1e-2 || turn == TAU,
                "{open}: {angle}"
            );
        }
    }

    /// Where the lid of an open shulker goes, seen from the middle of its block.
    #[test]
    fn a_shulker_opens_away_from_the_side_it_sits_on() {
        let model = super::super::passive_models::passive_model("minecraft:shulker").unwrap();
        let lid = model.part_index("lid").unwrap();
        for (side, away) in [
            (0, Vec3::Y),
            (1, -Vec3::Y),
            (2, Vec3::Z),
            (3, -Vec3::Z),
            (4, Vec3::X),
            (5, -Vec3::X),
        ] {
            let place = |lid_open: f32| {
                let look = Look {
                    lid: lid_open,
                    side,
                    ..Look::default()
                };
                let mut mats = [Mat4::IDENTITY; MAX_PARTS];
                model.pose_parts(&MobPose::default(), &look, &mut mats);
                mats[lid].transform_point3(Vec3::ZERO) - Vec3::Y * 0.5
            };
            assert!((place(0.0) + away * 0.5).length() < 2e-3, "{side}");
            assert!((place(1.0) - away * 0.5).length() < 2e-3, "{side}");
        }
    }

    #[test]
    fn wool_goes_through_all_colours() {
        assert_eq!(rainbow_wool(0.0), wool(0));
        assert_eq!(rainbow_wool(25.0 * 15.0), wool(15));
        assert_eq!(rainbow_wool(400.0), wool(0));
        let half = rainbow_wool(12.5);
        assert!((half[1] - (wool(0)[1] + wool(1)[1]) / 2.0).abs() < 1e-6);
        assert!(rainbow_wool(f32::NAN)[0].is_finite());
    }
}
