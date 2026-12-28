//! More passive and neutral mobs of 1.21.11 (bat, allay, amphibians, fish, camel, ...), in the
//! data-driven passive path of [`super::passive_models`]. Box sizes and UVs are checked against
//! the jar textures (`// net:` blocks, see the checklist row); pivots are fitted to real frames.

use std::f32::consts::{FRAC_PI_2, FRAC_PI_4, FRAC_PI_6, FRAC_PI_8, PI};

use super::animal_poses;
use super::deeds;
use super::mob_models::Baby;
use super::passive_models::{
    BASE, DECOR, LEG_SWING, Layer, Layers, Look, NO_CUBES, PAnim, PModel, PPart, SADDLE, STATE_A,
    STATE_B, model, pp,
};
use super::walks;
use super::young;
use crate::mob_parts::{Cube, c};

const HALF_PI: f32 = FRAC_PI_2;

macro_rules! tex {
    ($p:literal) => {
        concat!("assets/minecraft/textures/entity/", $p)
    };
}

// net: bat.png
const BAT_BODY: [Cube; 1] = [c([0.0, 0.0], [-1.5, 0.0, -1.0], [3.0, 5.0, 2.0])];
const BAT_HEAD: [Cube; 1] = [c([0.0, 7.0], [-2.0, -3.0, -1.0], [4.0, 3.0, 2.0])];
const BAT_EAR_R: [Cube; 1] = [c([1.0, 15.0], [-2.5, -4.0, 0.0], [3.0, 5.0, 0.0])];
const BAT_EAR_L: [Cube; 1] = [c([8.0, 15.0], [-0.1, -3.0, 0.0], [3.0, 5.0, 0.0])];
const BAT_WING_R: [Cube; 1] = [c([12.0, 0.0], [-2.0, -2.0, 0.0], [2.0, 7.0, 0.0])];
const BAT_TIP_R: [Cube; 1] = [c([16.0, 0.0], [-6.0, -2.0, 0.0], [6.0, 8.0, 0.0])];
const BAT_WING_L: [Cube; 1] = [c([12.0, 7.0], [0.0, -2.0, 0.0], [2.0, 7.0, 0.0])];
const BAT_TIP_L: [Cube; 1] = [c([16.0, 8.0], [0.0, -2.0, 0.0], [6.0, 8.0, 0.0])];
const BAT_FEET: [Cube; 1] = [c([16.0, 16.0], [-1.5, 0.0, 0.0], [3.0, 2.0, 0.0])];

static BAT_PARTS: [PPart; 9] = [
    pp("body", &BAT_BODY, [0.0, 17.0, 0.0]),
    pp("head", &BAT_HEAD, [0.0, 17.0, 0.0]),
    pp("right_ear", &BAT_EAR_R, [-1.5, -2.0, 0.0]).of(1),
    pp("left_ear", &BAT_EAR_L, [1.1, -3.0, 0.0]).of(1),
    pp("right_wing", &BAT_WING_R, [-1.5, 0.0, 0.0]).of(0),
    pp("right_wing_tip", &BAT_TIP_R, [-2.0, 0.0, 0.0]).of(4),
    pp("left_wing", &BAT_WING_L, [1.5, 0.0, 0.0]).of(0),
    pp("left_wing_tip", &BAT_TIP_L, [2.0, 0.0, 0.0]).of(6),
    pp("feet", &BAT_FEET, [0.0, 5.0, 0.0]).of(0),
];

fn bat_layers(_: &Look, out: &mut Layers) {
    out.push(Layer::base(tex!("bat.png"), [32, 32]));
}

// net: allay/allay.png
const ALLAY_HEAD: [Cube; 1] = [c([0.0, 0.0], [-2.5, -5.0, -2.5], [5.0, 5.0, 5.0])];
const ALLAY_BODY: [Cube; 2] = [
    c([0.0, 10.0], [-1.5, 0.0, -1.0], [3.0, 4.0, 2.0]),
    c([0.0, 16.0], [-1.5, 0.0, -1.0], [3.0, 5.0, 2.0]).grow(-0.2),
];
const ALLAY_ARM_R: [Cube; 1] = [c([23.0, 0.0], [-0.75, -0.5, -1.0], [1.0, 4.0, 2.0])];
const ALLAY_ARM_L: [Cube; 1] = [c([23.0, 6.0], [-0.25, -0.5, -1.0], [1.0, 4.0, 2.0])];
const ALLAY_WING: [Cube; 1] = [c([16.0, 14.0], [0.0, 1.0, 0.0], [0.0, 5.0, 8.0])];

static ALLAY_PARTS: [PPart; 6] = [
    pp("head", &ALLAY_HEAD, [0.0, 19.51, 0.0]).look(),
    pp("body", &ALLAY_BODY, [0.0, 19.5, 0.0]),
    pp("right_arm", &ALLAY_ARM_R, [-1.75, 0.5, 0.0]).of(1),
    pp("left_arm", &ALLAY_ARM_L, [1.75, 0.5, 0.0]).of(1),
    pp("right_wing", &ALLAY_WING, [-0.5, 0.0, 0.6]).of(1),
    pp("left_wing", &ALLAY_WING, [0.5, 0.0, 0.6]).of(1),
];

fn allay_layers(_: &Look, out: &mut Layers) {
    out.push(Layer::base(tex!("allay/allay.png"), [32, 32]));
}

// net: tadpole/tadpole.png
const TADPOLE_BODY: [Cube; 1] = [c([0.0, 0.0], [-1.5, -1.0, 0.0], [3.0, 2.0, 3.0])];
const TADPOLE_TAIL: [Cube; 1] = [c([0.0, 0.0], [0.0, -1.0, 0.0], [0.0, 2.0, 7.0])];

static TADPOLE_PARTS: [PPart; 2] = [
    pp("body", &TADPOLE_BODY, [0.0, 22.0, -3.0]),
    pp("tail", &TADPOLE_TAIL, [0.0, 22.0, 0.0]),
];

fn tadpole_layers(_: &Look, out: &mut Layers) {
    out.push(Layer::base(tex!("tadpole/tadpole.png"), [16, 16]));
}

// net: axolotl/axolotl_wild.png
const AXO_BODY: [Cube; 1] = [c([0.0, 11.0], [-4.0, -2.0, -9.0], [8.0, 4.0, 10.0])];
const AXO_HEAD: [Cube; 1] = [c([0.0, 1.0], [-4.0, -3.0, -5.0], [8.0, 5.0, 5.0])];
const AXO_TAIL: [Cube; 1] = [c([2.0, 19.0], [0.0, -3.0, 0.0], [0.0, 5.0, 12.0])];
const AXO_LEG: [Cube; 1] = [c([2.0, 13.0], [-2.0, 0.0, 0.0], [3.0, 5.0, 0.0])];
const AXO_LEG_L: [Cube; 1] = [c([2.0, 13.0], [-1.0, 0.0, 0.0], [3.0, 5.0, 0.0]).flip()];
const AXO_TOP_GILLS: [Cube; 1] = [c([3.0, 37.0], [-4.0, -3.0, 0.0], [8.0, 3.0, 0.0])];
const AXO_LEFT_GILLS: [Cube; 1] = [c([0.0, 40.0], [0.0, -3.0, 0.0], [3.0, 7.0, 0.0]).flip()];
const AXO_RIGHT_GILLS: [Cube; 1] = [c([11.0, 40.0], [-3.0, -3.0, 0.0], [3.0, 7.0, 0.0])];

static AXOLOTL_PARTS: [PPart; 11] = [
    pp("body", &AXO_BODY, [0.0, 20.0, 5.0]),
    pp("head", &AXO_HEAD, [0.0, 0.0, -9.0]).of(0).look(),
    pp("tail", &AXO_TAIL, [0.0, 0.0, 1.0])
        .of(0)
        .sine(1, 0.2, 0.25, 0.0),
    pp("right_hind_leg", &AXO_LEG, [-3.5, 1.0, 0.0])
        .of(0)
        .rot(0.0, 0.0, 1.0),
    pp("left_hind_leg", &AXO_LEG_L, [3.5, 1.0, 0.0])
        .of(0)
        .rot(0.0, 0.0, -1.0),
    pp("right_front_leg", &AXO_LEG, [-3.5, 1.0, -8.0])
        .of(0)
        .rot(0.0, 0.0, 1.0),
    pp("left_front_leg", &AXO_LEG_L, [3.5, 1.0, -8.0])
        .of(0)
        .rot(0.0, 0.0, -1.0),
    pp("top_gills", &AXO_TOP_GILLS, [0.0, -3.0, -1.0]).of(1),
    pp("left_gills", &AXO_LEFT_GILLS, [4.0, -1.0, -1.0])
        .of(1)
        .rot(0.0, -0.8, 0.0),
    pp("right_gills", &AXO_RIGHT_GILLS, [-4.0, -1.0, -1.0])
        .of(1)
        .rot(0.0, 0.8, 0.0),
    pp("none", &NO_CUBES, [0.0; 3]),
];

const AXOLOTL_TEXTURES: [&str; 5] = [
    tex!("axolotl/axolotl_lucy.png"),
    tex!("axolotl/axolotl_wild.png"),
    tex!("axolotl/axolotl_gold.png"),
    tex!("axolotl/axolotl_cyan.png"),
    tex!("axolotl/axolotl_blue.png"),
];

fn axolotl_layers(look: &Look, out: &mut Layers) {
    let i = usize::from(look.variant).min(AXOLOTL_TEXTURES.len() - 1);
    out.push(Layer::base(AXOLOTL_TEXTURES[i], [64, 64]));
}

// net: frog/temperate_frog.png
const FROG_BODY: [Cube; 2] = [
    c([3.0, 1.0], [-3.5, -2.0, -8.0], [7.0, 3.0, 9.0]),
    c([23.0, 22.0], [-3.5, -1.0, -8.0], [7.0, 0.0, 9.0]),
];
const FROG_HEAD: [Cube; 2] = [
    c([23.0, 13.0], [-3.5, -1.0, -7.0], [7.0, 0.0, 9.0]),
    c([0.0, 13.0], [-3.5, -2.0, -7.0], [7.0, 3.0, 9.0]),
];
const FROG_EYE_R: [Cube; 1] = [c([0.0, 0.0], [-1.5, -1.0, -1.5], [3.0, 2.0, 3.0])];
const FROG_EYE_L: [Cube; 1] = [c([0.0, 5.0], [-1.5, -1.0, -1.5], [3.0, 2.0, 3.0])];
const FROG_ARM_L: [Cube; 1] = [c([0.0, 32.0], [-1.0, 0.0, -1.0], [2.0, 3.0, 3.0])];
const FROG_ARM_R: [Cube; 1] = [c([0.0, 38.0], [-1.0, 0.0, -1.0], [2.0, 3.0, 3.0])];
const FROG_HAND_L: [Cube; 1] = [c([18.0, 40.0], [-4.0, 0.01, -4.0], [8.0, 0.0, 8.0])];
const FROG_HAND_R: [Cube; 1] = [c([2.0, 40.0], [-4.0, 0.01, -5.0], [8.0, 0.0, 8.0])];
const FROG_LEG_L: [Cube; 1] = [c([14.0, 25.0], [-1.0, 0.0, -2.0], [3.0, 3.0, 4.0])];
const FROG_LEG_R: [Cube; 1] = [c([0.0, 25.0], [-2.0, 0.0, -2.0], [3.0, 3.0, 4.0])];
const FROG_FOOT_L: [Cube; 1] = [c([2.0, 32.0], [-4.0, 0.01, -4.0], [8.0, 0.0, 8.0])];
const FROG_FOOT_R: [Cube; 1] = [c([18.0, 32.0], [-4.0, 0.01, -4.0], [8.0, 0.0, 8.0])];
// Both fitted openly to near pictures, the sac to 8 frogs, the tongue to 12 (`1.21.11-shots-poses`, oracle run
// 52357682584): a twentieth of a pixel aside is worse for each number.
const FROG_SAC: [Cube; 1] = [c([26.0, 5.0], [-3.5, -0.1, -2.9], [7.0, 2.0, 3.0]).grow(-0.1)];
const FROG_TONGUE: [Cube; 1] = [c([17.0, 13.0], [-2.0, 0.0, -7.1], [4.0, 0.0, 7.0])];

static FROG_PARTS: [PPart; 14] = [
    pp("body", &FROG_BODY, [0.0, 22.0, 4.0]),
    pp("head", &FROG_HEAD, [0.0, -2.0, -1.0]).of(0),
    pp("right_eye", &FROG_EYE_R, [-2.0, -3.0, -4.5]).of(1),
    pp("left_eye", &FROG_EYE_L, [2.0, -3.0, -4.5]).of(1),
    pp("left_arm", &FROG_ARM_L, [4.0, -1.0, -6.5]).of(0),
    pp("left_hand", &FROG_HAND_L, [0.0, 3.0, -1.0]).of(4),
    pp("right_arm", &FROG_ARM_R, [-4.0, -1.0, -6.5]).of(0),
    pp("right_hand", &FROG_HAND_R, [0.0, 3.0, 0.0]).of(6),
    pp("left_leg", &FROG_LEG_L, [3.5, 21.0, 4.0]),
    pp("left_foot", &FROG_FOOT_L, [2.0, 3.0, 0.0]).of(8),
    pp("right_leg", &FROG_LEG_R, [-3.5, 21.0, 4.0]),
    pp("right_foot", &FROG_FOOT_R, [-2.0, 3.0, 0.0]).of(10),
    pp("croaking_body", &FROG_SAC, [0.0, -1.0, -5.0])
        .of(0)
        .mask(STATE_A)
        .anim(PAnim::Frog),
    pp("tongue", &FROG_TONGUE, [0.0, -1.01, 1.0])
        .of(0)
        .anim(PAnim::Frog),
];

fn frog_layers(look: &Look, out: &mut Layers) {
    let path = match look.variant {
        0 => tex!("frog/cold_frog.png"),
        2 => tex!("frog/warm_frog.png"),
        _ => tex!("frog/temperate_frog.png"),
    };
    // The vocal sac is only there while it croaks.
    let mask = if look.deed == deeds::CROAKS {
        BASE | STATE_A
    } else {
        BASE
    };
    out.push(Layer::base(path, [48, 48]).on(mask, 0.0));
}

// net: turtle/big_sea_turtle.png
const TURTLE_BODY: [Cube; 2] = [
    c([7.0, 37.0], [-9.5, 3.0, -10.0], [19.0, 20.0, 6.0]),
    c([31.0, 1.0], [-5.5, 3.0, -13.0], [11.0, 18.0, 3.0]),
];
const TURTLE_EGG: [Cube; 1] = [c([31.0, 1.0], [-5.5, 3.0, -13.0], [11.0, 18.0, 3.0])];
const TURTLE_HEAD: [Cube; 1] = [c([3.0, 0.0], [-3.0, -1.0, -3.0], [6.0, 5.0, 6.0])];
const TURTLE_HIND_R: [Cube; 1] = [c([1.0, 23.0], [-2.0, 0.0, 0.0], [4.0, 1.0, 10.0])];
const TURTLE_HIND_L: [Cube; 1] = [c([1.0, 12.0], [-2.0, 0.0, 0.0], [4.0, 1.0, 10.0])];
const TURTLE_FRONT_R: [Cube; 1] = [c([27.0, 30.0], [-13.0, 0.0, -2.0], [13.0, 1.0, 5.0])];
const TURTLE_FRONT_L: [Cube; 1] = [c([27.0, 24.0], [0.0, 0.0, -2.0], [13.0, 1.0, 5.0])];

static TURTLE_PARTS: [PPart; 7] = [
    pp("body", &TURTLE_BODY, [0.0, 11.0, -10.0]).rot(HALF_PI, 0.0, 0.0),
    pp("head", &TURTLE_HEAD, [0.0, 19.0, -10.0]).look(),
    pp("right_hind_leg", &TURTLE_HIND_R, [-3.5, 22.0, 11.0]),
    pp("left_hind_leg", &TURTLE_HIND_L, [3.5, 22.0, 11.0]),
    pp("right_front_leg", &TURTLE_FRONT_R, [-5.0, 21.0, -4.0]),
    pp("left_front_leg", &TURTLE_FRONT_L, [5.0, 21.0, -4.0]),
    pp("egg_belly", &TURTLE_EGG, [0.0, 11.0, -10.0])
        .rot(HALF_PI, 0.0, 0.0)
        .mask(0),
];

fn turtle_layers(_: &Look, out: &mut Layers) {
    out.push(Layer::base(tex!("turtle/big_sea_turtle.png"), [128, 64]));
}

// net: dolphin.png
// The joints are the recorded ones. The boxes have the sizes of the texture, and their places draw all
// twelve dolphins of `1.21.11-model-dolphin` (oracle run 52167150875) like the real ones.
const DOLPHIN_BODY: [Cube; 1] = [c([22.0, 0.0], [-4.0, -7.0, 0.0], [8.0, 7.0, 13.0])];
const DOLPHIN_HEAD: [Cube; 1] = [c([0.0, 0.0], [-4.0, -3.0, -3.0], [8.0, 7.0, 6.0])];
const DOLPHIN_NOSE: [Cube; 1] = [c([0.0, 13.0], [-1.0, 2.0, -7.0], [2.0, 2.0, 4.0])];
const DOLPHIN_BACK: [Cube; 1] = [c([51.0, 0.0], [-0.5, 0.0, 8.0], [1.0, 4.0, 5.0])];
const DOLPHIN_TAIL: [Cube; 1] = [c([0.0, 19.0], [-2.0, -2.5, 0.0], [4.0, 5.0, 11.0])];
const DOLPHIN_TAIL_FIN: [Cube; 1] = [c([19.0, 20.0], [-5.0, -0.5, 0.0], [10.0, 1.0, 6.0])];
const DOLPHIN_FIN_L: [Cube; 1] = [c([48.0, 20.0], [-0.5, -4.0, 0.0], [1.0, 4.0, 7.0]).flip()];
const DOLPHIN_FIN_R: [Cube; 1] = [c([48.0, 20.0], [-0.5, -4.0, 0.0], [1.0, 4.0, 7.0])];
const DOLPHIN_FIN_UP: f32 = PI / 3.0;
const DOLPHIN_FIN_OUT: f32 = 2.0 * PI / 3.0;

static DOLPHIN_PARTS: [PPart; 8] = [
    pp("body", &DOLPHIN_BODY, [0.0, 22.0, -5.0]),
    pp("head", &DOLPHIN_HEAD, [0.0, -4.0, -3.0]).of(0),
    pp("nose", &DOLPHIN_NOSE, [0.0; 3]).of(1),
    pp("back_fin", &DOLPHIN_BACK, [0.0; 3])
        .of(0)
        .rot(DOLPHIN_FIN_UP, 0.0, 0.0),
    pp("tail", &DOLPHIN_TAIL, [0.0, -2.5, 11.0])
        .of(0)
        .rot(-0.1047, 0.0, 0.0),
    pp("tail_fin", &DOLPHIN_TAIL_FIN, [0.0, 0.0, 9.0]).of(4),
    pp("left_fin", &DOLPHIN_FIN_L, [2.0, -2.0, 4.0]).of(0).rot(
        DOLPHIN_FIN_UP,
        0.0,
        DOLPHIN_FIN_OUT,
    ),
    pp("right_fin", &DOLPHIN_FIN_R, [-2.0, -2.0, 4.0])
        .of(0)
        .rot(DOLPHIN_FIN_UP, 0.0, -DOLPHIN_FIN_OUT),
];

fn dolphin_layers(_: &Look, out: &mut Layers) {
    out.push(Layer::base(tex!("dolphin.png"), [64, 64]));
}

// net: fish/cod.png
const COD_BODY: [Cube; 1] = [c([0.0, 0.0], [-1.0, -2.0, 0.0], [2.0, 4.0, 7.0])];
const COD_HEAD: [Cube; 1] = [c([11.0, 0.0], [-1.0, -2.0, -3.0], [2.0, 4.0, 3.0])];
const COD_NOSE: [Cube; 1] = [c([0.0, 0.0], [-1.0, -2.0, -1.0], [2.0, 3.0, 1.0])];
const COD_TOP_FIN: [Cube; 1] = [c([20.0, -6.0], [0.0, -1.0, -1.0], [0.0, 1.0, 6.0])];
const COD_FIN_R: [Cube; 1] = [c([22.0, 1.0], [-2.0, 0.0, -1.0], [2.0, 0.0, 2.0])];
const COD_FIN_L: [Cube; 1] = [c([22.0, 4.0], [0.0, 0.0, -1.0], [2.0, 0.0, 2.0])];
const COD_TAIL: [Cube; 1] = [c([22.0, 3.0], [0.0, -2.0, 0.0], [0.0, 4.0, 4.0])];

static COD_PARTS: [PPart; 7] = [
    pp("body", &COD_BODY, [0.0, 22.0, 0.0]),
    pp("head", &COD_HEAD, [0.0, 22.0, 0.0]),
    pp("nose", &COD_NOSE, [0.0, 22.0, -3.0]),
    pp("top_fin", &COD_TOP_FIN, [0.0, 20.0, 0.0]),
    pp("right_fin", &COD_FIN_R, [-1.0, 23.0, 0.0]).rot(0.0, 0.0, -FRAC_PI_4),
    pp("left_fin", &COD_FIN_L, [1.0, 23.0, 0.0]).rot(0.0, 0.0, FRAC_PI_4),
    pp("tail_fin", &COD_TAIL, [0.0, 22.0, 7.0]),
];

fn cod_layers(_: &Look, out: &mut Layers) {
    out.push(Layer::base(tex!("fish/cod.png"), [32, 32]));
}

// net: fish/salmon.png
const SALMON_FRONT: [Cube; 1] = [c([0.0, 0.0], [-1.5, -2.5, 0.0], [3.0, 5.0, 8.0])];
const SALMON_BACK: [Cube; 1] = [c([0.0, 13.0], [-1.5, -2.5, 0.0], [3.0, 5.0, 8.0])];
const SALMON_HEAD: [Cube; 1] = [c([22.0, 0.0], [-1.0, -2.0, -3.0], [2.0, 4.0, 3.0])];
const SALMON_FIN1: [Cube; 1] = [c([2.0, 1.0], [0.0, 0.0, 0.0], [0.0, 2.0, 3.0])];
const SALMON_FIN2: [Cube; 1] = [c([0.0, 2.0], [0.0, 0.0, 0.0], [0.0, 2.0, 4.0])];
const SALMON_TAIL: [Cube; 1] = [c([20.0, 10.0], [0.0, -2.5, 0.0], [0.0, 5.0, 6.0])];
const SALMON_FIN_R: [Cube; 1] = [c([-4.0, 0.0], [-2.0, 0.0, 0.0], [2.0, 0.0, 2.0])];
const SALMON_FIN_L: [Cube; 1] = [c([0.0, 0.0], [0.0, 0.0, 0.0], [2.0, 0.0, 2.0])];

static SALMON_PARTS: [PPart; 8] = [
    pp("body_front", &SALMON_FRONT, [0.0, 20.0, -7.2]),
    pp("body_back", &SALMON_BACK, [0.0, 20.0, 0.8]),
    pp("head", &SALMON_HEAD, [0.0, 20.0, -7.2]),
    pp("back_fin", &SALMON_TAIL, [0.0, 0.0, 8.0]).of(1),
    pp("top_front_fin", &SALMON_FIN1, [0.0, -4.5, 5.0]).of(0),
    pp("top_back_fin", &SALMON_FIN2, [0.0, -4.5, -1.0]).of(1),
    pp("right_fin", &SALMON_FIN_R, [-1.5, 21.5, -7.2]).rot(0.0, 0.0, -FRAC_PI_4),
    pp("left_fin", &SALMON_FIN_L, [1.5, 21.5, -7.2]).rot(0.0, 0.0, FRAC_PI_4),
];

fn salmon_layers(_: &Look, out: &mut Layers) {
    out.push(Layer::base(tex!("fish/salmon.png"), [32, 32]));
}

// net: fish/pufferfish.png
const PUFFER_BIG: [Cube; 1] = [c([0.0, 0.0], [-4.0, -8.0, -4.0], [8.0, 8.0, 8.0])];
const PUFFER_MID: [Cube; 1] = [c([12.0, 22.0], [-2.5, -5.0, -2.5], [5.0, 5.0, 5.0])];
const PUFFER_SMALL: [Cube; 1] = [c([0.0, 27.0], [-1.5, -2.0, -1.5], [3.0, 2.0, 3.0])];
const PUFFER_EYE_R: [Cube; 1] = [c([24.0, 6.0], [-1.5, 0.0, -1.5], [1.0, 1.0, 1.0])];
const PUFFER_EYE_L: [Cube; 1] = [c([28.0, 6.0], [0.5, 0.0, -1.5], [1.0, 1.0, 1.0])];
const PUFFER_BACK: [Cube; 1] = [c([-3.0, 0.0], [-1.5, 0.0, 0.0], [3.0, 0.0, 3.0])];
const PUFFER_SIDE_R: [Cube; 1] = [c([25.0, 0.0], [-1.0, 0.0, 0.0], [1.0, 0.0, 2.0])];
const PUFFER_SIDE_L: [Cube; 1] = [c([25.0, 0.0], [0.0, 0.0, 0.0], [1.0, 0.0, 2.0])];
// The spikes: thin strips along the edges of the body, the texture's lowest rows. Each place in the
// texture was found by drawing the strip over the real pictures (`1.21.11-model-moves/a_fish_*`).
const PUFFER_BLUE_R: [[Cube; 1]; 2] = [
    [c([24.0, 0.0], [-2.0, 0.0, -1.0], [2.0, 1.0, 2.0])],
    [c([24.0, 0.0], [-2.0, 0.0, 0.0], [2.0, 1.0, 2.0])],
];
const PUFFER_BLUE_L: [[Cube; 1]; 2] = [
    [c([24.0, 3.0], [0.0, 0.0, -1.0], [2.0, 1.0, 2.0])],
    [c([24.0, 3.0], [0.0, 0.0, 0.0], [2.0, 1.0, 2.0])],
];
const PUFFER_TOP: [Cube; 1] = [c([15.0, 17.0], [-4.0, -1.0, 0.0], [8.0, 1.0, 0.0])];
const PUFFER_TOP_BACK: [Cube; 1] = [c([23.0, 18.0], [-4.0, -1.0, 0.0], [8.0, 1.0, 0.0])];
const PUFFER_LOW: [Cube; 1] = [c([15.0, 20.0], [-4.0, 0.0, 0.0], [8.0, 1.0, 0.0])];
const PUFFER_R: [[Cube; 1]; 2] = [
    [c([5.0, 17.0], [-1.0, -8.0, 0.0], [1.0, 8.0, 0.0])],
    [c([9.0, 17.0], [-1.0, -8.0, 0.0], [1.0, 8.0, 0.0])],
];
const PUFFER_L: [Cube; 1] = [c([1.0, 17.0], [0.0, -8.0, 0.0], [1.0, 8.0, 0.0])];
const PUFFER_MID_TOP: [[Cube; 1]; 2] = [
    [c([19.0, 17.0], [-2.5, -1.0, 0.0], [5.0, 1.0, 0.0])],
    [c([18.0, 17.0], [-2.5, -1.0, 0.0], [5.0, 1.0, 0.0])],
];
const PUFFER_MID_LOW: [[Cube; 1]; 2] = [
    [c([18.0, 20.0], [-2.5, 0.0, 0.0], [5.0, 1.0, 0.0])],
    [c([18.0, 20.0], [0.0, 0.0, 0.0], [5.0, 1.0, 0.0])],
];
const PUFFER_MID_R: [[Cube; 1]; 2] = [
    [c([5.0, 17.0], [-1.0, -5.0, 0.0], [1.0, 5.0, 0.0])],
    [c([9.0, 17.0], [-1.0, -5.0, 0.0], [1.0, 5.0, 0.0])],
];
const PUFFER_MID_L: [Cube; 1] = [c([1.0, 17.0], [0.0, -5.0, 0.0], [1.0, 5.0, 0.0])];

static PUFFER_PARTS: [PPart; 30] = [
    pp("small", &PUFFER_SMALL, [0.0, 23.0, 0.0]).mask(STATE_A),
    pp("small_right_eye", &PUFFER_EYE_R, [0.0, 20.0, 0.0]).mask(STATE_A),
    pp("small_left_eye", &PUFFER_EYE_L, [0.0, 20.0, 0.0]).mask(STATE_A),
    pp("small_back_fin", &PUFFER_BACK, [0.0, 22.0, 1.5]).mask(STATE_A),
    pp("small_right_fin", &PUFFER_SIDE_R, [-1.5, 22.0, -1.5])
        .rot(0.0, 0.0, -0.5405)
        .mask(STATE_A),
    pp("small_left_fin", &PUFFER_SIDE_L, [1.5, 22.0, -1.5])
        .rot(0.0, 0.0, 0.5405)
        .mask(STATE_A),
    pp("mid", &PUFFER_MID, [0.0, 22.0, 0.0]).mask(STATE_B),
    pp("mid_right_blue_fin", &PUFFER_BLUE_R[1], [-2.5, 18.0, -1.5])
        .rot(0.0, 0.0, -0.5405)
        .mask(STATE_B),
    pp("mid_left_blue_fin", &PUFFER_BLUE_L[1], [2.5, 18.0, -1.5])
        .rot(0.0, 0.0, 0.5405)
        .mask(STATE_B),
    pp("mid_top_front_fin", &PUFFER_MID_TOP[0], [0.0, 17.0, -2.5])
        .rot(FRAC_PI_4, 0.0, 0.0)
        .mask(STATE_B),
    pp("mid_top_back_fin", &PUFFER_MID_TOP[1], [0.0, 17.0, 2.5])
        .rot(-FRAC_PI_4, 0.0, 0.0)
        .mask(STATE_B),
    pp(
        "mid_bottom_front_fin",
        &PUFFER_MID_LOW[0],
        [0.0, 22.0, -2.5],
    )
    .rot(-FRAC_PI_4, 0.0, 0.0)
    .mask(STATE_B),
    pp("mid_bottom_back_fin", &PUFFER_MID_LOW[1], [-2.5, 22.0, 2.5])
        .rot(FRAC_PI_4, 0.0, 0.0)
        .mask(STATE_B),
    pp("mid_right_front_fin", &PUFFER_MID_R[0], [-2.5, 22.0, -2.5])
        .rot(0.0, -FRAC_PI_4, 0.0)
        .mask(STATE_B),
    pp("mid_right_back_fin", &PUFFER_MID_R[1], [-2.5, 22.0, 2.5])
        .rot(0.0, FRAC_PI_4, 0.0)
        .mask(STATE_B),
    pp("mid_left_front_fin", &PUFFER_MID_L, [2.5, 22.0, -2.5])
        .rot(0.0, FRAC_PI_4, 0.0)
        .mask(STATE_B),
    pp("mid_left_back_fin", &PUFFER_MID_L, [2.5, 22.0, 2.5])
        .rot(0.0, -FRAC_PI_4, 0.0)
        .mask(STATE_B),
    pp("big", &PUFFER_BIG, [0.0, 22.0, 0.0]).mask(BASE),
    pp("right_blue_fin", &PUFFER_BLUE_R[0], [-4.0, 15.0, -2.0])
        .rot(0.0, 0.0, -0.5405)
        .mask(BASE),
    pp("left_blue_fin", &PUFFER_BLUE_L[0], [4.0, 15.0, -2.0])
        .rot(0.0, 0.0, 0.5405)
        .mask(BASE),
    pp("top_front_fin", &PUFFER_TOP, [0.0, 14.0, -4.0])
        .rot(FRAC_PI_4, 0.0, 0.0)
        .mask(BASE),
    pp("top_middle_fin", &PUFFER_TOP, [0.0, 14.0, 0.0]).mask(BASE),
    pp("top_back_fin", &PUFFER_TOP_BACK, [0.0, 14.0, 4.0])
        .rot(-FRAC_PI_4, 0.0, 0.0)
        .mask(BASE),
    pp("bottom_front_fin", &PUFFER_LOW, [0.0, 22.0, -4.0])
        .rot(-FRAC_PI_4, 0.0, 0.0)
        .mask(BASE),
    pp("bottom_middle_fin", &PUFFER_LOW, [0.0, 22.0, 0.0]).mask(BASE),
    pp("bottom_back_fin", &PUFFER_LOW, [0.0, 22.0, 4.0])
        .rot(FRAC_PI_4, 0.0, 0.0)
        .mask(BASE),
    pp("right_front_fin", &PUFFER_R[0], [-4.0, 22.0, -4.0])
        .rot(0.0, -FRAC_PI_4, 0.0)
        .mask(BASE),
    pp("right_back_fin", &PUFFER_R[1], [-4.0, 22.0, 4.0])
        .rot(0.0, FRAC_PI_4, 0.0)
        .mask(BASE),
    pp("left_front_fin", &PUFFER_L, [4.0, 22.0, -4.0])
        .rot(0.0, FRAC_PI_4, 0.0)
        .mask(BASE),
    pp("left_back_fin", &PUFFER_L, [4.0, 22.0, 4.0])
        .rot(0.0, -FRAC_PI_4, 0.0)
        .mask(BASE),
];

fn puffer_layers(look: &Look, out: &mut Layers) {
    let mask = match look.puff {
        0 => STATE_A,
        1 => STATE_B,
        _ => BASE,
    };
    out.push(Layer::base(tex!("fish/pufferfish.png"), [32, 32]).on(mask, 0.0));
}

// net: fish/tropical_a.png
const TROP_A_BODY: [Cube; 1] = [c([0.0, 0.0], [-1.0, -1.5, -3.0], [2.0, 3.0, 6.0])];
const TROP_A_TAIL: [Cube; 1] = [c([22.0, -6.0], [0.0, -1.5, 0.0], [0.0, 3.0, 6.0])];
const TROP_FIN_R: [Cube; 1] = [c([2.0, 16.0], [-2.0, -1.0, 0.0], [2.0, 2.0, 0.0])];
const TROP_FIN_L: [Cube; 1] = [c([2.0, 12.0], [0.0, -1.0, 0.0], [2.0, 2.0, 0.0])];
const TROP_A_TOP: [Cube; 1] = [c([10.0, -5.0], [0.0, -3.0, 0.0], [0.0, 3.0, 6.0])];

// net: fish/tropical_b.png
const TROP_B_BODY: [Cube; 1] = [c([0.0, 20.0], [-1.0, -3.0, -3.0], [2.0, 6.0, 6.0])];
const TROP_B_TAIL: [Cube; 1] = [c([21.0, 16.0], [0.0, -3.0, 0.0], [0.0, 6.0, 5.0])];
const TROP_B_TOP: [Cube; 1] = [c([20.0, 11.0], [0.0, -4.0, 0.0], [0.0, 4.0, 6.0])];
const TROP_B_LOW: [Cube; 1] = [c([20.0, 21.0], [0.0, 0.0, 0.0], [0.0, 5.0, 6.0])];

static TROP_PARTS: [PPart; 11] = [
    pp("body", &TROP_A_BODY, [0.0, 22.0, 0.0]),
    pp("tail", &TROP_A_TAIL, [0.0, 22.0, 3.0]),
    pp("right_fin", &TROP_FIN_R, [-1.0, 22.5, 0.0]).rot(0.0, FRAC_PI_4, 0.0),
    pp("left_fin", &TROP_FIN_L, [1.0, 22.5, 0.0]).rot(0.0, -FRAC_PI_4, 0.0),
    pp("top_fin", &TROP_A_TOP, [0.0, 20.5, -3.0]),
    pp("b_body", &TROP_B_BODY, [0.0, 19.0, 0.0]).mask(STATE_A),
    pp("b_tail", &TROP_B_TAIL, [0.0, 19.0, 3.0]).mask(STATE_A),
    pp("b_right_fin", &TROP_FIN_R, [-1.0, 20.0, 0.0])
        .mask(STATE_A)
        .rot(0.0, FRAC_PI_4, 0.0),
    pp("b_left_fin", &TROP_FIN_L, [1.0, 20.0, 0.0])
        .mask(STATE_A)
        .rot(0.0, -FRAC_PI_4, 0.0),
    pp("b_top_fin", &TROP_B_TOP, [0.0, 16.0, -3.0]).mask(STATE_A),
    pp("b_bottom_fin", &TROP_B_LOW, [0.0, 22.0, -3.0]).mask(STATE_A),
];

const TROP_A_PATTERNS: [&str; 6] = [
    tex!("fish/tropical_a_pattern_1.png"),
    tex!("fish/tropical_a_pattern_2.png"),
    tex!("fish/tropical_a_pattern_3.png"),
    tex!("fish/tropical_a_pattern_4.png"),
    tex!("fish/tropical_a_pattern_5.png"),
    tex!("fish/tropical_a_pattern_6.png"),
];
const TROP_B_PATTERNS: [&str; 6] = [
    tex!("fish/tropical_b_pattern_1.png"),
    tex!("fish/tropical_b_pattern_2.png"),
    tex!("fish/tropical_b_pattern_3.png"),
    tex!("fish/tropical_b_pattern_4.png"),
    tex!("fish/tropical_b_pattern_5.png"),
    tex!("fish/tropical_b_pattern_6.png"),
];

/// Tropical fish: `variant` is 0 for the small shape, 1 for the large one; `marking` the pattern.
fn tropical_layers(look: &Look, out: &mut Layers) {
    let large = look.variant != 0;
    let (base, patterns) = if large {
        (tex!("fish/tropical_b.png"), &TROP_B_PATTERNS)
    } else {
        (tex!("fish/tropical_a.png"), &TROP_A_PATTERNS)
    };
    let mask = if large { STATE_A } else { BASE };
    out.push(
        Layer::base(base, [32, 32])
            .on(mask, 0.0)
            .tinted(dye_rgb(look.body_colour)),
    );
    out.push(
        Layer::base(
            patterns[usize::from(look.marking).min(patterns.len() - 1)],
            [32, 32],
        )
        .on(mask, 0.0)
        .tinted(dye_rgb(look.pattern_colour)),
    );
}

fn dye_rgb(index: u8) -> [f32; 3] {
    super::passive_models::dye(i8::try_from(index.min(15)).unwrap_or(0))
}

// net: panda/panda.png
const PANDA_HEAD: [Cube; 2] = [
    c([0.0, 6.0], [-6.5, -5.0, -4.0], [13.0, 10.0, 9.0]),
    c([45.0, 16.0], [-3.5, 0.0, -6.0], [7.0, 5.0, 2.0]),
];
const PANDA_EAR_R: [Cube; 1] = [c([52.0, 25.0], [-6.5, -8.0, -1.0], [5.0, 4.0, 1.0])];
const PANDA_EAR_L: [Cube; 1] = [c([52.0, 25.0], [1.5, -8.0, -1.0], [5.0, 4.0, 1.0]).flip()];
const PANDA_BODY: [Cube; 1] = [c([0.0, 25.0], [-9.5, -13.0, -6.5], [19.0, 26.0, 13.0])];
const PANDA_LEG: [Cube; 1] = [c([40.0, 0.0], [-3.0, 0.0, -3.0], [6.0, 9.0, 6.0])];

static PANDA_PARTS: [PPart; 8] = [
    pp("head", &PANDA_HEAD, [0.0, 11.5, -17.0]).look(),
    pp("right_ear", &PANDA_EAR_R, [0.0, 0.0, 0.0]).of(0),
    pp("left_ear", &PANDA_EAR_L, [0.0, 0.0, 0.0]).of(0),
    pp("body", &PANDA_BODY, [0.0, 10.0, 0.0]).rot(HALF_PI, 0.0, 0.0),
    pp("right_hind_leg", &PANDA_LEG, [-5.5, 15.0, 9.0]).limb(0.0, LEG_SWING),
    pp("left_hind_leg", &PANDA_LEG, [5.5, 15.0, 9.0]).limb(PI, LEG_SWING),
    pp("right_front_leg", &PANDA_LEG, [-5.5, 15.0, -9.0]).limb(PI, LEG_SWING),
    pp("left_front_leg", &PANDA_LEG, [5.5, 15.0, -9.0]).limb(0.0, LEG_SWING),
];

const PANDA_TEXTURES: [&str; 7] = [
    tex!("panda/panda.png"),
    tex!("panda/lazy_panda.png"),
    tex!("panda/worried_panda.png"),
    tex!("panda/playful_panda.png"),
    tex!("panda/brown_panda.png"),
    tex!("panda/weak_panda.png"),
    tex!("panda/aggressive_panda.png"),
];

fn panda_layers(look: &Look, out: &mut Layers) {
    let i = usize::from(look.variant).min(PANDA_TEXTURES.len() - 1);
    out.push(Layer::base(PANDA_TEXTURES[i], [64, 64]));
}

// net: camel/camel.png
const CAMEL_BODY: [Cube; 1] = [c([0.0, 25.0], [-7.5, -12.0, -23.5], [15.0, 12.0, 27.0])];
const CAMEL_HUMP: [Cube; 1] = [c([74.0, 0.0], [-4.5, -5.0, -5.5], [9.0, 5.0, 11.0])];
const CAMEL_TAIL: [Cube; 1] = [c([122.0, 0.0], [-1.5, 0.0, 0.0], [3.0, 14.0, 0.0])];
const CAMEL_HEAD: [Cube; 3] = [
    c([60.0, 24.0], [-3.5, -7.0, -15.0], [7.0, 8.0, 19.0]),
    c([21.0, 0.0], [-3.5, -21.0, -15.0], [7.0, 14.0, 7.0]),
    c([50.0, 0.0], [-2.5, -21.0, -21.0], [5.0, 5.0, 6.0]),
];
const CAMEL_EAR_L: [Cube; 1] = [c([45.0, 0.0], [-0.5, 0.0, -1.0], [3.0, 1.0, 2.0])];
const CAMEL_EAR_R: [Cube; 1] = [c([67.0, 0.0], [-2.5, 0.0, -1.0], [3.0, 1.0, 2.0])];
const CAMEL_LEG_HL: [Cube; 1] = [c([58.0, 16.0], [-2.5, 2.0, -2.5], [5.0, 21.0, 5.0])];
const CAMEL_LEG_HR: [Cube; 1] = [c([94.0, 16.0], [-2.5, 2.0, -2.5], [5.0, 21.0, 5.0])];
const CAMEL_LEG_FL: [Cube; 1] = [c([0.0, 0.0], [-2.5, 2.0, -2.5], [5.0, 21.0, 5.0])];
const CAMEL_LEG_FR: [Cube; 1] = [c([0.0, 26.0], [-2.5, 2.0, -2.5], [5.0, 21.0, 5.0])];

// net: equipment/camel_saddle/saddle.png (59 uncovered pixels of 948: straps and reins)
const CAMEL_SADDLE_A: [Cube; 1] =
    [c([74.0, 64.0], [-4.5, -17.0, -15.5], [9.0, 5.0, 11.0]).grow(0.1)];
const CAMEL_SADDLE_B: [Cube; 1] =
    [c([92.0, 114.0], [-3.5, -20.0, -15.5], [7.0, 3.0, 11.0]).grow(0.1)];
const CAMEL_BLANKET: [Cube; 1] =
    [c([0.0, 89.0], [-7.5, -12.0, -23.5], [15.0, 12.0, 27.0]).grow(0.05)];
const CAMEL_BRIDLE: [Cube; 3] = [
    c([60.0, 87.0], [-3.5, -7.0, -15.0], [7.0, 8.0, 19.0]).grow(0.05),
    c([21.0, 64.0], [-3.5, -21.0, -15.0], [7.0, 14.0, 7.0]).grow(0.05),
    c([50.0, 81.0], [-2.5, -21.0, -21.0], [5.0, 5.0, 6.0]).grow(0.05),
];

static CAMEL_PARTS: [PPart; 14] = [
    pp("body", &CAMEL_BODY, [0.0, 4.0, 9.5]),
    pp("hump", &CAMEL_HUMP, [0.0, -12.0, -10.0]).of(0),
    pp("tail", &CAMEL_TAIL, [0.0, -9.0, 3.5])
        .of(0)
        .rot(5.0 * (PI / 180.0), 0.0, 0.0),
    pp("head", &CAMEL_HEAD, [0.0, -3.0, -19.5]).of(0).look(),
    pp("left_ear", &CAMEL_EAR_L, [2.5, -21.0, -9.5])
        .of(3)
        .rot(0.0, 0.0, -FRAC_PI_4),
    pp("right_ear", &CAMEL_EAR_R, [-2.5, -21.0, -9.5])
        .of(3)
        .rot(0.0, 0.0, FRAC_PI_4),
    pp("left_hind_leg", &CAMEL_LEG_HL, [4.9, 1.0, 9.5]),
    pp("right_hind_leg", &CAMEL_LEG_HR, [-4.9, 1.0, 9.5]),
    pp("left_front_leg", &CAMEL_LEG_FL, [4.9, 1.0, -10.5]),
    pp("right_front_leg", &CAMEL_LEG_FR, [-4.9, 1.0, -10.5]),
    pp("saddle", &CAMEL_SADDLE_A, [0.0; 3]).of(0).mask(SADDLE),
    pp("saddle_top", &CAMEL_SADDLE_B, [0.0; 3])
        .of(0)
        .mask(SADDLE),
    pp("blanket", &CAMEL_BLANKET, [0.0; 3]).of(0).mask(SADDLE),
    pp("bridle", &CAMEL_BRIDLE, [0.0; 3]).of(3).mask(SADDLE),
];

fn camel_layers(look: &Look, out: &mut Layers) {
    out.push(Layer::base(tex!("camel/camel.png"), [128, 128]));
    if look.saddled {
        out.push(
            Layer::base(tex!("equipment/camel_saddle/saddle.png"), [128, 128]).on(SADDLE, 0.0),
        );
    }
}

fn camel_husk_layers(look: &Look, out: &mut Layers) {
    out.push(Layer::base(tex!("camel/camel_husk.png"), [128, 128]));
    if look.saddled {
        out.push(
            Layer::base(tex!("equipment/camel_husk_saddle/saddle.png"), [128, 128]).on(SADDLE, 0.0),
        );
    }
}

// net: armadillo.png
const ARMA_SHELL: [Cube; 1] = [c([0.0, 20.0], [-4.0, -7.0, -10.0], [8.0, 8.0, 12.0]).grow(0.3)];
const ARMA_BODY: [Cube; 1] = [c([0.0, 40.0], [-4.0, -7.0, -10.0], [8.0, 8.0, 12.0])];
const ARMA_CUBE: [Cube; 1] = [c([0.0, 0.0], [-5.0, -10.0, -6.0], [10.0, 10.0, 10.0])];
const ARMA_HEAD: [Cube; 1] = [c([43.0, 15.0], [-1.5, -1.0, -1.0], [3.0, 5.0, 2.0])];
const ARMA_EAR_R: [Cube; 1] = [c([43.0, 10.0], [-2.0, -3.0, 0.0], [2.0, 5.0, 0.0])];
const ARMA_EAR_L: [Cube; 1] = [c([47.0, 10.0], [0.0, -3.0, 0.0], [2.0, 5.0, 0.0])];
const ARMA_TAIL: [Cube; 1] = [c([44.0, 53.0], [-0.5, -0.0865, 0.0933], [1.0, 6.0, 1.0])];
const ARMA_LEG_HR: [Cube; 1] = [c([51.0, 31.0], [-1.0, 0.0, -1.0], [2.0, 3.0, 2.0])];
const ARMA_LEG_HL: [Cube; 1] = [c([42.0, 31.0], [-1.0, 0.0, -1.0], [2.0, 3.0, 2.0])];
const ARMA_LEG_FR: [Cube; 1] = [c([51.0, 43.0], [-1.0, 0.0, -1.0], [2.0, 3.0, 2.0])];
const ARMA_LEG_FL: [Cube; 1] = [c([42.0, 43.0], [-1.0, 0.0, -1.0], [2.0, 3.0, 2.0])];

static ARMADILLO_PARTS: [PPart; 14] = [
    pp("body", &ARMA_BODY, [0.0, 21.0, 4.0]),
    pp("shell", &ARMA_SHELL, [0.0; 3]).of(0),
    pp("head", &NO_CUBES, [0.0, -2.0, -11.0]).of(0).look(),
    pp("head_cube", &ARMA_HEAD, [0.0; 3])
        .of(2)
        .rot(-FRAC_PI_8, 0.0, 0.0),
    pp("right_ear", &NO_CUBES, [-1.0, -1.0, 0.0]).of(2),
    pp("right_ear_cube", &ARMA_EAR_R, [-0.5, 0.0, -0.6])
        .of(4)
        .rot(0.1886, -0.3864, -0.0718),
    pp("left_ear", &NO_CUBES, [1.0, -2.0, 0.0]).of(2),
    pp("left_ear_cube", &ARMA_EAR_L, [0.5, 1.0, -0.6])
        .of(6)
        .rot(0.1886, 0.3864, 0.0718),
    pp("tail", &ARMA_TAIL, [0.0, -3.0, 1.0])
        .of(0)
        .rot(0.5061, 0.0, 0.0),
    pp("right_hind_leg", &ARMA_LEG_HR, [-2.0, 21.0, 4.0]),
    pp("left_hind_leg", &ARMA_LEG_HL, [2.0, 21.0, 4.0]),
    pp("right_front_leg", &ARMA_LEG_FR, [-2.0, 21.0, -4.0]),
    pp("left_front_leg", &ARMA_LEG_FL, [2.0, 21.0, -4.0]),
    pp("cube", &ARMA_CUBE, [0.0, 24.0, 0.0]).mask(STATE_A),
];

fn armadillo_layers(look: &Look, out: &mut Layers) {
    // Rolled up only the ball is drawn.
    let mask = if deeds::is_ball(look) { STATE_A } else { BASE };
    out.push(Layer::base(tex!("armadillo.png"), [64, 64]).on(mask, 0.0));
}

// net: goat/goat.png
const GOAT_BODY: [Cube; 2] = [
    c([1.0, 1.0], [-4.0, -17.0, -7.0], [9.0, 11.0, 16.0]),
    c([0.0, 28.0], [-5.0, -18.0, -8.0], [11.0, 14.0, 11.0]),
];
const GOAT_NOSE: [Cube; 1] = [c([34.0, 46.0], [-3.0, -4.0, -8.0], [5.0, 7.0, 10.0])];
// The ears and the beard.
const GOAT_HEAD: [Cube; 3] = [
    c([2.0, 61.0], [-6.0, -11.0, -10.0], [3.0, 2.0, 1.0]),
    c([2.0, 61.0], [2.0, -11.0, -10.0], [3.0, 2.0, 1.0]).flip(),
    c([23.0, 52.0], [-0.5, -3.0, -14.0], [0.0, 7.0, 5.0]),
];
const GOAT_HORN_R: [Cube; 1] = [c([12.0, 55.0], [-2.99, -16.0, -10.0], [2.0, 7.0, 2.0])];
const GOAT_HORN_L: [Cube; 1] = [c([12.0, 55.0], [-0.01, -16.0, -10.0], [2.0, 7.0, 2.0])];
const GOAT_LEG_FL: [Cube; 1] = [c([35.0, 2.0], [0.0, 0.0, 0.0], [3.0, 10.0, 3.0])];
const GOAT_LEG_FR: [Cube; 1] = [c([49.0, 2.0], [0.0, 0.0, 0.0], [3.0, 10.0, 3.0])];
const GOAT_LEG_HL: [Cube; 1] = [c([36.0, 29.0], [0.0, 4.0, 0.0], [3.0, 6.0, 3.0])];
const GOAT_LEG_HR: [Cube; 1] = [c([49.0, 29.0], [0.0, 4.0, 0.0], [3.0, 6.0, 3.0])];

static GOAT_PARTS: [PPart; 9] = [
    pp("body", &GOAT_BODY, [0.0, 24.0, 0.0]),
    pp("head", &GOAT_HEAD, [1.0, 14.0, 0.0]).look(),
    pp("nose", &GOAT_NOSE, [0.0, -8.0, -8.0])
        .of(1)
        .rot(0.9599, 0.0, 0.0),
    pp("right_horn", &GOAT_HORN_R, [0.0; 3]).of(1).mask(STATE_A),
    pp("left_horn", &GOAT_HORN_L, [0.0; 3]).of(1).mask(STATE_B),
    pp("left_front_leg", &GOAT_LEG_FL, [1.0, 14.0, -6.0]).limb(0.0, LEG_SWING),
    pp("right_front_leg", &GOAT_LEG_FR, [-3.0, 14.0, -6.0]).limb(PI, LEG_SWING),
    pp("left_hind_leg", &GOAT_LEG_HL, [1.0, 14.0, 4.0]).limb(PI, LEG_SWING),
    pp("right_hind_leg", &GOAT_LEG_HR, [-3.0, 14.0, 4.0]).limb(0.0, LEG_SWING),
];

fn goat_layers(look: &Look, out: &mut Layers) {
    let mask = BASE
        | if look.horns & 1 != 0 { STATE_A } else { 0 }
        | if look.horns & 2 != 0 { STATE_B } else { 0 };
    out.push(Layer::base(tex!("goat/goat.png"), [64, 64]).on(mask, 0.0));
}

// net: strider/strider.png
const STRIDER_BODY: [Cube; 1] = [c([0.0, 0.0], [-8.0, -6.0, -8.0], [16.0, 14.0, 16.0])];
const STRIDER_LEG_R: [Cube; 1] = [c([0.0, 32.0], [-2.0, 0.0, -2.0], [4.0, 16.0, 4.0])];
const STRIDER_LEG_L: [Cube; 1] = [c([0.0, 55.0], [-2.0, 0.0, -2.0], [4.0, 16.0, 4.0])];

// net: strider/strider.png (the bristles are 12 x 0 x 16 planes)
const STRIDER_BRISTLE_R: [[Cube; 1]; 3] = [
    [c([16.0, 33.0], [-12.0, 0.0, 0.0], [12.0, 0.0, 16.0]).flip()],
    [c([16.0, 49.0], [-12.0, 0.0, 0.0], [12.0, 0.0, 16.0]).flip()],
    [c([16.0, 65.0], [-12.0, 0.0, 0.0], [12.0, 0.0, 16.0]).flip()],
];
const STRIDER_BRISTLE_L: [[Cube; 1]; 3] = [
    [c([16.0, 33.0], [0.0, 0.0, 0.0], [12.0, 0.0, 16.0])],
    [c([16.0, 49.0], [0.0, 0.0, 0.0], [12.0, 0.0, 16.0])],
    [c([16.0, 65.0], [0.0, 0.0, 0.0], [12.0, 0.0, 16.0])],
];
const STRIDER_SADDLE: [Cube; 1] = [c([0.0, 0.0], [-8.0, -6.0, -8.0], [16.0, 14.0, 16.0]).grow(0.5)];

const fn bristle(name: &'static str, cubes: &'static [Cube], x: f32, y: f32, droop: f32) -> PPart {
    pp(name, cubes, [x, y, -8.0]).of(0).rot(0.0, 0.0, droop)
}

static STRIDER_PARTS: [PPart; 10] = [
    pp("body", &STRIDER_BODY, [0.0, 2.0, 0.0]),
    pp("right_leg", &STRIDER_LEG_R, [-4.0, 8.0, 0.0]),
    pp("left_leg", &STRIDER_LEG_L, [4.0, 8.0, 0.0]),
    bristle(
        "right_top_bristle",
        &STRIDER_BRISTLE_R[0],
        -8.0,
        -5.0,
        -0.8727,
    ),
    bristle(
        "right_middle_bristle",
        &STRIDER_BRISTLE_R[1],
        -8.0,
        -1.0,
        -1.1345,
    ),
    bristle(
        "right_bottom_bristle",
        &STRIDER_BRISTLE_R[2],
        -8.0,
        4.0,
        -1.2217,
    ),
    bristle("left_top_bristle", &STRIDER_BRISTLE_L[0], 8.0, -6.0, 0.8727),
    bristle(
        "left_middle_bristle",
        &STRIDER_BRISTLE_L[1],
        8.0,
        -2.0,
        1.1345,
    ),
    bristle(
        "left_bottom_bristle",
        &STRIDER_BRISTLE_L[2],
        8.0,
        3.0,
        1.2217,
    ),
    pp("saddle", &STRIDER_SADDLE, [0.0; 3]).of(0).mask(SADDLE),
];

fn strider_layers(look: &Look, out: &mut Layers) {
    let path = if look.flag {
        tex!("strider/strider_cold.png")
    } else {
        tex!("strider/strider.png")
    };
    out.push(Layer::base(path, [64, 128]));
    if look.saddled {
        out.push(
            Layer::base(tex!("equipment/strider_saddle/saddle.png"), [64, 128]).on(SADDLE, 0.0),
        );
    }
}

// net: sniffer/sniffer.png
const SNIFFER_BODY: [Cube; 2] = [
    c([62.0, 68.0], [-12.5, -14.0, -20.0], [25.0, 28.0, 40.0]),
    c([62.0, 0.0], [-12.5, -14.0, -20.0], [25.0, 29.0, 40.0]).grow(0.5),
];
const SNIFFER_LEG_R: [Cube; 1] = [c([32.0, 87.0], [-3.5, -1.0, -4.0], [7.0, 10.0, 8.0])];
const SNIFFER_LEG_RM: [Cube; 1] = [c([32.0, 105.0], [-3.5, -1.0, -4.0], [7.0, 10.0, 8.0])];
const SNIFFER_LEG_RH: [Cube; 1] = [c([32.0, 123.0], [-3.5, -1.0, -4.0], [7.0, 10.0, 8.0])];
const SNIFFER_LEG_L: [Cube; 1] = [c([0.0, 87.0], [-3.5, -1.0, -4.0], [7.0, 10.0, 8.0])];
const SNIFFER_LEG_LM: [Cube; 1] = [c([0.0, 105.0], [-3.5, -1.0, -4.0], [7.0, 10.0, 8.0])];
const SNIFFER_LEG_LH: [Cube; 1] = [c([0.0, 123.0], [-3.5, -1.0, -4.0], [7.0, 10.0, 8.0])];
const SNIFFER_HEAD: [Cube; 2] = [
    c([8.0, 15.0], [-6.5, -7.5, -11.5], [13.0, 18.0, 11.0]),
    c([8.0, 4.0], [-6.5, 7.5, -11.5], [13.0, 0.0, 11.0]),
];
const SNIFFER_NOSE: [Cube; 1] = [c([10.0, 45.0], [-6.5, -2.0, -9.0], [13.0, 2.0, 9.0])];
const SNIFFER_BEAK: [Cube; 1] = [c([10.0, 57.0], [-6.5, -7.0, -8.0], [13.0, 12.0, 9.0])];
const SNIFFER_EAR_L: [Cube; 1] = [c([2.0, 0.0], [0.0, 0.0, -3.0], [1.0, 19.0, 7.0])];
const SNIFFER_EAR_R: [Cube; 1] = [c([48.0, 0.0], [-1.0, 0.0, -3.0], [1.0, 19.0, 7.0])];

static SNIFFER_PARTS: [PPart; 12] = [
    pp("body", &SNIFFER_BODY, [0.0, 5.0, 0.0]),
    pp("head", &SNIFFER_HEAD, [0.0, 6.5, -19.48]).of(0).look(),
    pp("left_ear", &SNIFFER_EAR_L, [6.51, -7.5, -4.51]).of(1),
    pp("right_ear", &SNIFFER_EAR_R, [-6.51, -7.5, -4.51]).of(1),
    pp("nose", &SNIFFER_NOSE, [0.0, -4.5, -11.5]).of(1),
    pp("lower_beak", &SNIFFER_BEAK, [0.0, 2.5, -12.5]).of(1),
    pp("right_front_leg", &SNIFFER_LEG_R, [-7.5, 15.0, -15.0]),
    pp("right_mid_leg", &SNIFFER_LEG_RM, [-7.5, 15.0, 0.0]),
    pp("right_hind_leg", &SNIFFER_LEG_RH, [-7.5, 15.0, 15.0]),
    pp("left_front_leg", &SNIFFER_LEG_L, [7.5, 15.0, -15.0]),
    pp("left_mid_leg", &SNIFFER_LEG_LM, [7.5, 15.0, 0.0]),
    pp("left_hind_leg", &SNIFFER_LEG_LH, [7.5, 15.0, 15.0]),
];

fn sniffer_layers(_: &Look, out: &mut Layers) {
    out.push(Layer::base(tex!("sniffer/sniffer.png"), [192, 192]));
}

// net: cow/red_mooshroom.png
const MOO_HEAD: [Cube; 4] = [
    c([1.0, 33.0], [-3.0, 1.0, -7.0], [6.0, 3.0, 1.0]),
    c([0.0, 0.0], [-4.0, -4.0, -6.0], [8.0, 8.0, 6.0]),
    c([22.0, 0.0], [-5.0, -5.0, -5.0], [1.0, 3.0, 1.0]),
    c([22.0, 0.0], [4.0, -5.0, -5.0], [1.0, 3.0, 1.0]),
];
const MOO_BODY: [Cube; 2] = [
    c([18.0, 4.0], [-6.0, -10.0, -7.0], [12.0, 18.0, 10.0]),
    c([52.0, 0.0], [-2.0, 2.0, -8.0], [4.0, 6.0, 1.0]),
];
const MOO_LEG: [Cube; 1] = [c([0.0, 16.0], [-2.0, 0.0, -2.0], [4.0, 12.0, 4.0])];
const MOO_LEG_L: [Cube; 1] = [c([0.0, 16.0], [-2.0, 0.0, -2.0], [4.0, 12.0, 4.0]).flip()];

// The mushrooms on a mooshroom are blocks of full size: two planes of the block texture, crossed,
// each twice so both sides show. Places and turns are those of the recorded block matrices.
const MUSH_PLANE: [Cube; 1] = [c([0.0, 0.0], [-8.0, -16.0, 0.0], [16.0, 16.0, 0.0])];
/// The planes of `block/cross.json` reach from 0.8 to 15.2 pixels before they are turned by 45
/// degrees and stretched to the block's corners.
const MUSH_WIDTH: f32 = 14.4 * std::f32::consts::SQRT_2 / 16.0;
const fn mush(name: &'static str, pivot: [f32; 3], degrees: f32) -> PPart {
    pp(name, &MUSH_PLANE, pivot)
        .rot(0.0, degrees * (PI / 180.0), 0.0)
        .stretched([MUSH_WIDTH, 1.0, 1.0])
        .mask(DECOR)
}

static MOOSHROOM_PARTS: [PPart; 18] = [
    pp("head", &MOO_HEAD, [0.0, 4.0, -8.0]).look(),
    pp("body", &MOO_BODY, [0.0, 5.0, 2.0]).rot(HALF_PI, 0.0, 0.0),
    pp("right_hind_leg", &MOO_LEG, [-4.0, 12.0, 7.0]).limb(0.0, LEG_SWING),
    pp("left_hind_leg", &MOO_LEG_L, [4.0, 12.0, 7.0]).limb(PI, LEG_SWING),
    pp("right_front_leg", &MOO_LEG, [-4.0, 12.0, -5.0]).limb(PI, LEG_SWING),
    pp("left_front_leg", &MOO_LEG_L, [4.0, 12.0, -5.0]).limb(0.0, LEG_SWING),
    mush("m1_0", [3.2, 2.4, 8.0], 87.0),
    mush("m1_1", [3.2, 2.4, 8.0], 177.0),
    mush("m1_2", [3.2, 2.4, 8.0], 267.0),
    mush("m1_3", [3.2, 2.4, 8.0], 357.0),
    mush("m2_0", [-2.04, 2.4, -0.2], 39.0),
    mush("m2_1", [-2.04, 2.4, -0.2], 129.0),
    mush("m2_2", [-2.04, 2.4, -0.2], 219.0),
    mush("m2_3", [-2.04, 2.4, -0.2], 309.0),
    mush("m3_0", [0.0, -3.2, -3.2], 57.0).of(0),
    mush("m3_1", [0.0, -3.2, -3.2], 147.0).of(0),
    mush("m3_2", [0.0, -3.2, -3.2], 237.0).of(0),
    mush("m3_3", [0.0, -3.2, -3.2], 327.0).of(0),
];

fn mooshroom_layers(look: &Look, out: &mut Layers) {
    let path = if look.variant == 0 {
        tex!("cow/red_mooshroom.png")
    } else {
        tex!("cow/brown_mooshroom.png")
    };
    out.push(Layer::base(path, [64, 64]));
    // A baby has no mushrooms (look.flag).
    if !look.flag {
        let mushroom = if look.variant == 0 {
            "assets/minecraft/textures/block/red_mushroom.png"
        } else {
            "assets/minecraft/textures/block/brown_mushroom.png"
        };
        out.push(Layer::base(mushroom, [16, 16]).on(DECOR, 0.0));
    }
}

// net: wandering_trader.png
const TRADER_HEAD: [Cube; 2] = [
    c([0.0, 0.0], [-4.0, -10.0, -4.0], [8.0, 10.0, 8.0]),
    c([32.0, 0.0], [-4.0, -10.0, -4.0], [8.0, 10.0, 8.0]).grow(0.5),
];
const TRADER_NOSE: [Cube; 1] = [c([24.0, 0.0], [-1.0, -1.0, -6.0], [2.0, 4.0, 2.0])];
const TRADER_BODY: [Cube; 2] = [
    c([16.0, 20.0], [-4.0, 0.0, -3.0], [8.0, 12.0, 6.0]),
    c([0.0, 38.0], [-4.0, 0.0, -3.0], [8.0, 18.0, 6.0]).grow(0.5),
];
const TRADER_ARMS: [Cube; 3] = [
    c([44.0, 22.0], [-8.0, -2.0, -2.0], [4.0, 8.0, 4.0]),
    c([44.0, 22.0], [4.0, -2.0, -2.0], [4.0, 8.0, 4.0]).flip(),
    c([40.0, 38.0], [-4.0, 2.0, -2.0], [8.0, 4.0, 4.0]),
];
const TRADER_LEG_R: [Cube; 1] = [c([0.0, 22.0], [-2.0, 0.0, -2.0], [4.0, 12.0, 4.0])];
const TRADER_LEG_L: [Cube; 1] = [c([0.0, 22.0], [-2.0, 0.0, -2.0], [4.0, 12.0, 4.0]).flip()];

static TRADER_PARTS: [PPart; 6] = [
    pp("head", &TRADER_HEAD, [0.0, 0.0, 0.0]).look(),
    pp("nose", &TRADER_NOSE, [0.0, -2.0, 0.0]).of(0),
    pp("body", &TRADER_BODY, [0.0, 0.0, 0.0]),
    pp("arms", &TRADER_ARMS, [0.0, 3.0, -1.0]).rot(-0.75, 0.0, 0.0),
    pp("right_leg", &TRADER_LEG_R, [-2.0, 12.0, 0.0]).limb(0.0, LEG_SWING * 0.5),
    pp("left_leg", &TRADER_LEG_L, [2.0, 12.0, 0.0]).limb(PI, LEG_SWING * 0.5),
];

fn trader_layers(_: &Look, out: &mut Layers) {
    out.push(Layer::base(tex!("wandering_trader.png"), [64, 64]));
}

// net: copper_golem/copper_golem.png (0 uncovered, 0 overlapped, 0 covered-transparent)
const CG_HEAD: [Cube; 1] = [c([0.0, 0.0], [-4.0, -5.0, -5.0], [8.0, 5.0, 10.0])];
const CG_NOSE: [Cube; 1] = [c([56.0, 0.0], [-1.0, -2.0, -6.0], [2.0, 3.0, 2.0])];
const CG_ROD: [Cube; 1] = [c([37.0, 8.0], [-1.0, -9.0, -1.0], [2.0, 4.0, 2.0])];
const CG_BALL: [Cube; 1] = [c([37.0, 0.0], [-2.0, -13.0, -2.0], [4.0, 4.0, 4.0])];
const CG_BODY: [Cube; 1] = [c([0.0, 15.0], [-4.0, -6.0, -3.0], [8.0, 6.0, 6.0])];
const CG_ARM_R: [Cube; 1] = [c([36.0, 16.0], [-3.0, -1.0, -2.0], [3.0, 10.0, 4.0])];
const CG_ARM_L: [Cube; 1] = [c([50.0, 16.0], [0.0, -1.0, -2.0], [3.0, 10.0, 4.0])];
const CG_LEG_R: [Cube; 1] = [c([0.0, 27.0], [-4.0, 0.0, -2.0], [4.0, 5.0, 4.0])];
const CG_LEG_L: [Cube; 1] = [c([16.0, 27.0], [0.0, 0.0, -2.0], [4.0, 5.0, 4.0])];

static COPPER_GOLEM_PARTS: [PPart; 9] = [
    pp("body", &CG_BODY, [0.0, 19.0, 0.0]),
    pp("head", &CG_HEAD, [0.0, 13.0, 0.0]).look(),
    pp("nose", &CG_NOSE, [0.0, 0.0, 0.0]).of(1),
    pp("rod", &CG_ROD, [0.0, 0.0, 0.0]).of(1),
    pp("ball", &CG_BALL, [0.0, 0.0, 0.0]).of(1),
    pp("right_arm", &CG_ARM_R, [-4.0, 13.0, 0.0]).limb(PI, 1.0),
    pp("left_arm", &CG_ARM_L, [4.0, 13.0, 0.0]).limb(0.0, 1.0),
    pp("right_leg", &CG_LEG_R, [0.0, 19.0, 0.0]).limb(0.0, 1.0),
    pp("left_leg", &CG_LEG_L, [0.0, 19.0, 0.0]).limb(PI, 1.0),
];

const COPPER_GOLEM_TEXTURES: [(&str, &str); 4] = [
    (
        tex!("copper_golem/copper_golem.png"),
        tex!("copper_golem/copper_golem_eyes.png"),
    ),
    (
        tex!("copper_golem/exposed_copper_golem.png"),
        tex!("copper_golem/exposed_copper_golem_eyes.png"),
    ),
    (
        tex!("copper_golem/weathered_copper_golem.png"),
        tex!("copper_golem/weathered_copper_golem_eyes.png"),
    ),
    (
        tex!("copper_golem/oxidized_copper_golem.png"),
        tex!("copper_golem/oxidized_copper_golem_eyes.png"),
    ),
];

fn copper_golem_layers(look: &Look, out: &mut Layers) {
    let (body, eyes) = COPPER_GOLEM_TEXTURES[usize::from(look.variant).min(3)];
    out.push(Layer::base(body, [64, 64]));
    out.push(Layer::base(eyes, [64, 64]).glowing());
}

// The pig: the same boxes as the mob table's pig (checked against `pig/temperate_pig.png`), here
// with its variants and the saddle.
const PIG_HEAD: [Cube; 2] = [
    c([0.0, 0.0], [-4.0, -4.0, -8.0], [8.0, 8.0, 8.0]),
    c([16.0, 16.0], [-2.0, 0.0, -9.0], [4.0, 3.0, 1.0]),
];
const PIG_BODY: [Cube; 1] = [c([28.0, 8.0], [-5.0, -10.0, -7.0], [10.0, 16.0, 8.0])];
const COLD_PIG_COAT: [Cube; 1] =
    [c([28.0, 32.0], [-5.0, -10.0, -7.0], [10.0, 16.0, 8.0]).grow(0.5)];
const PIG_SADDLE: [Cube; 1] = [c([28.0, 8.0], [-5.0, -10.0, -7.0], [10.0, 16.0, 8.0]).grow(0.5)];
const PIG_LEG: [Cube; 1] = [c([0.0, 16.0], [-2.0, 0.0, -2.0], [4.0, 6.0, 4.0])];

static PIG_PARTS: [PPart; 8] = [
    pp("head", &PIG_HEAD, [0.0, 12.0, -6.0]).look(),
    pp("body", &PIG_BODY, [0.0, 11.0, 2.0]).rot(HALF_PI, 0.0, 0.0),
    pp("right_hind_leg", &PIG_LEG, [-3.0, 18.0, 7.0]).limb(0.0, LEG_SWING),
    pp("left_hind_leg", &PIG_LEG, [3.0, 18.0, 7.0]).limb(PI, LEG_SWING),
    pp("right_front_leg", &PIG_LEG, [-3.0, 18.0, -5.0]).limb(PI, LEG_SWING),
    pp("left_front_leg", &PIG_LEG, [3.0, 18.0, -5.0]).limb(0.0, LEG_SWING),
    pp("saddle", &PIG_SADDLE, [0.0, 11.0, 2.0])
        .rot(HALF_PI, 0.0, 0.0)
        .mask(SADDLE),
    pp("cold_coat", &COLD_PIG_COAT, [0.0; 3])
        .of(1)
        .mask(STATE_A),
];

fn pig_layers(look: &Look, out: &mut Layers) {
    // A pig from a cold place has a coat, which sits like a cow's (`farm_animals`).
    let (path, own) = match look.variant {
        0 => (tex!("pig/cold_pig.png"), STATE_A),
        2 => (tex!("pig/warm_pig.png"), 0),
        _ => (tex!("pig/temperate_pig.png"), 0),
    };
    out.push(Layer::base(path, [64, 64]).on(BASE | own, 0.0));
    if look.saddled {
        out.push(Layer::base(tex!("equipment/pig_saddle/saddle.png"), [64, 64]).on(SADDLE, 0.0));
    }
}

pub static MORE_MODELS: &[PModel] = &[
    model("minecraft:bat", 1.0, &BAT_PARTS, bat_layers, 0.25).acting(animal_poses::bat),
    model("minecraft:allay", 1.0, &ALLAY_PARTS, allay_layers, 0.2).acting(animal_poses::allay),
    model(
        "minecraft:tadpole",
        1.0,
        &TADPOLE_PARTS,
        tadpole_layers,
        0.14,
    )
    .acting(animal_poses::tadpole),
    model(
        "minecraft:axolotl",
        1.0,
        &AXOLOTL_PARTS,
        axolotl_layers,
        0.4,
    )
    .with_baby(Baby::Whole),
    model("minecraft:frog", 1.0, &FROG_PARTS, frog_layers, 0.3).acting(animal_poses::frog),
    model("minecraft:turtle", 1.0, &TURTLE_PARTS, turtle_layers, 0.7)
        .with_young(&young::TURTLE)
        .acting(animal_poses::turtle),
    model(
        "minecraft:dolphin",
        1.0,
        &DOLPHIN_PARTS,
        dolphin_layers,
        0.0,
    )
    .with_baby(Baby::Whole)
    .acting(animal_poses::dolphin),
    model("minecraft:cod", 1.0, &COD_PARTS, cod_layers, 0.3).acting(animal_poses::cod),
    model("minecraft:salmon", 1.0, &SALMON_PARTS, salmon_layers, 0.4).acting(animal_poses::salmon),
    model(
        "minecraft:pufferfish",
        1.0,
        &PUFFER_PARTS,
        puffer_layers,
        0.3,
    )
    .acting(animal_poses::pufferfish),
    model("minecraft:panda", 1.0, &PANDA_PARTS, panda_layers, 0.9)
        .with_young(&young::PANDA)
        .acting(animal_poses::panda),
    model("minecraft:camel", 1.0, &CAMEL_PARTS, camel_layers, 0.7)
        .with_young(&young::CAMEL)
        .acting(animal_poses::camel),
    model(
        "minecraft:camel_husk",
        1.0,
        &CAMEL_PARTS,
        camel_husk_layers,
        0.7,
    )
    .with_young(&young::CAMEL)
    .acting(animal_poses::camel),
    model(
        "minecraft:armadillo",
        1.0,
        &ARMADILLO_PARTS,
        armadillo_layers,
        0.35,
    )
    .with_young(&young::ARMADILLO)
    .acting(walks::armadillo),
    model("minecraft:goat", 1.0, &GOAT_PARTS, goat_layers, 0.7)
        .with_young(&young::GOAT)
        .acting(animal_poses::goat),
    model(
        "minecraft:strider",
        1.0,
        &STRIDER_PARTS,
        strider_layers,
        0.5,
    )
    .with_baby(Baby::Whole)
    .acting(animal_poses::strider),
    model(
        "minecraft:sniffer",
        1.0,
        &SNIFFER_PARTS,
        sniffer_layers,
        0.95,
    )
    .with_young(&young::SNIFFER)
    .acting(walks::sniffer),
    model(
        "minecraft:mooshroom",
        1.0,
        &MOOSHROOM_PARTS,
        mooshroom_layers,
        0.7,
    )
    .with_young(&young::MOOSHROOM),
    model(
        "minecraft:wandering_trader",
        0.9375,
        &TRADER_PARTS,
        trader_layers,
        0.3,
    ),
    model(
        "minecraft:tropical_fish",
        1.0,
        &TROP_PARTS,
        tropical_layers,
        0.15,
    )
    .acting(animal_poses::tropical_fish),
    model("minecraft:pig", 1.0, &PIG_PARTS, pig_layers, 0.7).with_young(&young::PIG),
    model(
        "minecraft:copper_golem",
        1.0,
        &COPPER_GOLEM_PARTS,
        copper_golem_layers,
        0.3,
    )
    .acting(animal_poses::copper_golem),
];

#[allow(dead_code)]
const _UNUSED: (f32, f32, f32) = (LEG_SWING, FRAC_PI_6, FRAC_PI_4);
#[allow(dead_code)]
const _PA: PAnim = PAnim::Static;
