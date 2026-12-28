//! The happy ghast, the nautilus and the zombie nautilus of 1.21.11, in the data-driven passive
//! path of [`super::passive_models`].
//!
//! Pivots, angles and motions are the ones the real client's parts take (`record_model` of
//! `1.21.11-shots-newmobs`); box sizes and UVs are read off the jar textures (`// net:` lines)
//! and placed by drawing them over the pictures of the same scenes.

use std::f32::consts::{FRAC_PI_2, FRAC_PI_4, PI};

use glam::Vec3;

use super::mob_models::MobQuad;
use super::passive_models::{
    BODY_ARMOUR, Layer, Layers, Look, NO_CUBES, PAnim, PModel, PPart, RIDDEN, SADDLE, STATE_A,
    model, pp,
};
use crate::mob_parts::{Cube, c};

macro_rules! tex {
    ($p:literal) => {
        concat!("assets/minecraft/textures/entity/", $p)
    };
}

/// Texels of the happy ghast's nets; the grown-up's picture has two pixels to a texel.
const GHAST_NET: [u32; 2] = [64, 64];
const GHAST_SCALE: f32 = 4.0;
/// `ageScale` 0.2375 of the recorded state times the grown-up's scale.
const GHAST_BABY_SCALE: f32 = 0.95;
/// The body shrinks inside a harness.
const HARNESSED: f32 = 0.9375;

// net: ghast/happy_ghast.png, equipment/happy_ghast_body/*_harness.png
const GHAST_BODY: [Cube; 1] = [c([0.0, 0.0], [-8.0, -8.0, -8.0], [16.0, 16.0, 16.0])];
// net: ghast/happy_ghast_baby.png: a second box shows through the holes of the first
const GHAST_BABY_BODY: [Cube; 2] = [
    c([0.0, 0.0], [-8.0, -8.0, -8.0], [16.0, 16.0, 16.0]),
    c([0.0, 32.0], [-8.0, -8.0, -8.0], [16.0, 16.0, 16.0]).grow(-0.5),
];
const GHAST_GOGGLES: [Cube; 1] = [c([0.0, 32.0], [-8.0, -2.5, -2.5], [16.0, 5.0, 5.0]).grow(0.15)];

const fn tentacle<const LENGTH: u32>() -> [Cube; 1] {
    [c([0.0, 0.0], [-1.0, 0.0, -1.0], [2.0, LENGTH as f32, 2.0])]
}
const TENTACLE_4: [Cube; 1] = tentacle::<4>();
const TENTACLE_5: [Cube; 1] = tentacle::<5>();
const TENTACLE_7: [Cube; 1] = tentacle::<7>();
const TENTACLE_8: [Cube; 1] = tentacle::<8>();

const TENTACLES: [(&str, [f32; 3]); 9] = [
    ("tentacle0", [-3.75, 7.0, -5.0]),
    ("tentacle1", [1.25, 7.0, -5.0]),
    ("tentacle2", [6.25, 7.0, -5.0]),
    ("tentacle3", [-6.25, 7.0, 0.0]),
    ("tentacle4", [-1.25, 7.0, 0.0]),
    ("tentacle5", [3.75, 7.0, 0.0]),
    ("tentacle6", [-3.75, 7.0, 5.0]),
    ("tentacle7", [1.25, 7.0, 5.0]),
    ("tentacle8", [6.25, 7.0, 5.0]),
];

const fn ghast_parts<const N: usize>(
    body: PPart,
    tentacles: [&'static [Cube; 1]; 9],
    rest: &[PPart],
) -> [PPart; N] {
    let mut parts = [body; N];
    let mut i = 0;
    while i < TENTACLES.len() {
        parts[i + 1] = pp(TENTACLES[i].0, tentacles[i], TENTACLES[i].1)
            .of(0)
            .rot(0.4, 0.0, 0.0)
            .sine(0, 0.3, 0.2, i as f32);
        i += 1;
    }
    let mut i = 0;
    while i < rest.len() {
        parts[i + 1 + TENTACLES.len()] = rest[i];
        i += 1;
    }
    parts
}

const GROWN_TENTACLES: [&[Cube; 1]; 9] = [
    &TENTACLE_5,
    &TENTACLE_5,
    &TENTACLE_4,
    &TENTACLE_5,
    &TENTACLE_5,
    &TENTACLE_5,
    &TENTACLE_5,
    &TENTACLE_5,
    &TENTACLE_5,
];
const BABY_TENTACLES: [&[Cube; 1]; 9] = [
    &TENTACLE_5,
    &TENTACLE_7,
    &TENTACLE_4,
    &TENTACLE_5,
    &TENTACLE_5,
    &TENTACLE_7,
    &TENTACLE_8,
    &TENTACLE_7,
    &TENTACLE_5,
];

const GHAST_ROOT: PPart = pp("body", &GHAST_BODY, [0.0, 16.0, 0.0]);

static GHAST_PARTS: [PPart; 10] = ghast_parts(GHAST_ROOT, GROWN_TENTACLES, &[]);
static GHAST_BABY_PARTS: [PPart; 10] = ghast_parts(
    pp("body", &GHAST_BABY_BODY, [0.0, 16.0, 0.0]),
    BABY_TENTACLES,
    &[],
);
static GHAST_HARNESS_PARTS: [PPart; 13] = ghast_parts(
    GHAST_ROOT.scaled(HARNESSED),
    GROWN_TENTACLES,
    &[
        pp("harness", &GHAST_BODY, [0.0, 16.0, 0.0]).mask(BODY_ARMOUR),
        // The goggles lie on the forehead until somebody rides.
        pp("goggles_up", &GHAST_GOGGLES, [0.0, 9.0, -5.5])
            .rot(-FRAC_PI_4, 0.0, 0.0)
            .mask(STATE_A),
        pp("goggles", &GHAST_GOGGLES, [0.0, 14.0, -5.5]).mask(RIDDEN),
    ],
);

macro_rules! harness_tex {
    ($($dye:literal),*) => {
        [$(concat!(
            "assets/minecraft/textures/entity/equipment/happy_ghast_body/",
            $dye,
            "_harness.png"
        )),*]
    };
}
/// In the order of the dye ids, as [`Look::body_item`] counts them from [`FIRST_DYE`].
const HARNESSES: [&str; 16] = harness_tex!(
    "white",
    "orange",
    "magenta",
    "light_blue",
    "yellow",
    "lime",
    "pink",
    "gray",
    "light_gray",
    "cyan",
    "purple",
    "blue",
    "brown",
    "green",
    "red",
    "black"
);
const FIRST_DYE: u8 = 8;

fn harness(look: &Look) -> Option<&'static str> {
    HARNESSES
        .get(usize::from(look.body_item.checked_sub(FIRST_DYE)?))
        .copied()
}

fn ghast_layers(_: &Look, out: &mut Layers) {
    out.push(Layer::base(tex!("ghast/happy_ghast.png"), GHAST_NET));
}

fn ghast_baby_layers(_: &Look, out: &mut Layers) {
    out.push(Layer::base(tex!("ghast/happy_ghast_baby.png"), GHAST_NET));
}

fn ghast_harness_layers(look: &Look, out: &mut Layers) {
    ghast_layers(look, out);
    if let Some(path) = harness(look) {
        let goggles = if look.ridden { RIDDEN } else { STATE_A };
        out.push(Layer::base(path, GHAST_NET).on(BODY_ARMOUR | goggles, 0.0));
    }
}

const UNDER_SHELL: f32 = 0.02;

// net: nautilus/nautilus.png (plates close the shell and the body behind the mouth)
const NAUTILUS_SHELL: [Cube; 3] = [
    c([0.0, 0.0], [-7.0, -10.0, -7.0], [14.0, 10.0, 16.0]),
    c([0.0, 26.0], [-7.0, 0.0, -7.0], [14.0, 8.0, 20.0]),
    c([48.0, 26.0], [-7.0, 0.0, 6.0], [14.0, 8.0, 0.0]),
];
// The body ends in one plane with the shell, which is what shows from below: the body stops a
// little short of it, or rounding would decide.
const NAUTILUS_BODY: [Cube; 2] = [
    c([0.0, 54.0], [-5.0, -4.5, -3.0], [10.0, 8.0, 14.0]).grow(-UNDER_SHELL),
    c([0.0, 76.0], [-5.0, -4.5, 7.0], [10.0, 8.0, 0.0]),
];
const NAUTILUS_UPPER: [Cube; 1] = [c([54.0, 54.0], [-5.0, -2.0, 0.5], [10.0, 4.0, 4.0])];
const NAUTILUS_LOWER: [Cube; 1] = [c([54.0, 62.0], [-5.0, -2.0, 0.5], [10.0, 4.0, 4.0])];
const NAUTILUS_INNER: [Cube; 1] = [c([54.0, 70.0], [-3.0, -2.0, -0.2], [6.0, 4.0, 4.0])];

/// How far the head's pitch tips the body (degrees); its yaw never does, because the whole
/// nautilus turns with its look.
const TIPPED: f32 = 10.0;

/// What moves on a nautilus: every 50 ticks its mouth opens and shuts while the soft parts stretch
/// and shrink, faster and further while it swims. Fitted to the angles and scales recorded in
/// `1.21.11-shots-newmobs/nautilus_*` (run 52106490191); the largest error is 0.002.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum NautilusPart {
    Body,
    InnerMouth,
    /// Opens to the top (1) or the bottom (-1).
    Mouth(f32),
}

impl NautilusPart {
    /// The cycle's value at 0 and after 25, 37.5 and 43.75 ticks, straight lines between.
    fn cycle(age: f32, walked: f32, amount: f32, [open, shut]: [f32; 2]) -> f32 {
        let t = (age + 5.0 * walked).rem_euclid(50.0);
        let value = if t < 25.0 {
            open * t / 25.0
        } else if t < 37.5 {
            open + (shut - open) * (t - 25.0) / 12.5
        } else {
            shut * (1.0 - (t - 37.5) / 6.25).max(0.0)
        };
        value * (5.0 * (amount + 0.2)).min(5.0 / 3.0)
    }

    /// The part's turn about its side axis (radians).
    pub fn turn(self, age: f32, walked: f32, amount: f32, pitch: f32) -> f32 {
        match self {
            Self::Body => pitch.clamp(-TIPPED, TIPPED).to_radians(),
            Self::InnerMouth => 0.0,
            Self::Mouth(side) => side * Self::cycle(age, walked, amount, [PI / 10.0, 0.0]),
        }
    }

    pub fn stretch(self, age: f32, walked: f32, amount: f32) -> Vec3 {
        let cycle = |ends| Self::cycle(age, walked, amount, ends);
        let long = match self {
            Self::Body => [0.12, -0.06],
            Self::InnerMouth => [0.0, -0.06],
            Self::Mouth(_) => [0.24, -0.06],
        };
        let wide = if self == Self::InnerMouth {
            cycle([-0.12, 0.0])
        } else {
            0.0
        };
        Vec3::ONE + Vec3::new(wide, wide, cycle(long))
    }
}

const fn nautilus_parts<const N: usize>(rest: &[PPart]) -> [PPart; N] {
    let shell = pp("shell", &NAUTILUS_SHELL, [0.0, -13.0, 5.0]).of(0);
    let mut parts = [shell; N];
    let base = [
        pp("root", &NO_CUBES, [0.0, 29.0, -6.0]),
        pp("body", &NAUTILUS_BODY, [0.0, -8.5, 12.3])
            .of(0)
            .anim(PAnim::Nautilus(NautilusPart::Body)),
        pp("inner_mouth", &NAUTILUS_INNER, [0.0, -0.51, 7.5])
            .of(1)
            .anim(PAnim::Nautilus(NautilusPart::InnerMouth)),
        pp("lower_mouth", &NAUTILUS_LOWER, [0.0, 1.49, 7.0])
            .of(1)
            .anim(PAnim::Nautilus(NautilusPart::Mouth(-1.0))),
        pp("upper_mouth", &NAUTILUS_UPPER, [0.0, -2.51, 7.0])
            .of(1)
            .anim(PAnim::Nautilus(NautilusPart::Mouth(1.0))),
        shell,
        pp("armour", &NAUTILUS_SHELL, [0.0, -13.0, 5.0])
            .of(0)
            .mask(BODY_ARMOUR),
        pp("saddle", &NAUTILUS_SHELL, [0.0, -13.0, 5.0])
            .of(0)
            .mask(SADDLE),
    ];
    let mut i = 0;
    while i < base.len() {
        parts[i] = base[i];
        i += 1;
    }
    let mut i = 0;
    while i < rest.len() {
        parts[i + base.len()] = rest[i];
        i += 1;
    }
    parts
}

static NAUTILUS_PARTS: [PPart; 8] = nautilus_parts(&[]);

// net: nautilus/zombie_nautilus_coral.png (flat pieces, each drawn crossed)
const CORAL_YELLOW: [Cube; 1] = [c([0.0, 85.0], [-4.5, -3.5, 0.0], [6.0, 8.0, 0.0])];
const CORAL_PINK: [Cube; 1] = [c([-8.0, 94.0], [-4.5, 4.5, 0.0], [6.0, 0.0, 8.0])];
const CORAL_PINK_2: [Cube; 1] = [c([-8.0, 94.0], [-3.0, 0.0, -4.0], [6.0, 0.0, 8.0])];
const CORAL_BLUE: [Cube; 1] = [c([0.0, 102.0], [-3.5, -5.5, 0.0], [5.0, 10.0, 0.0])];
const CORAL_RED: [Cube; 1] = [c([0.0, 112.0], [-2.5, -5.5, 0.0], [4.0, 10.0, 0.0])];

/// The part the corals hang on, in the shell; they follow the eight parts of the nautilus.
const CORALS: u8 = 8;

// The pivots are the sum of the recorded ones of a coral and of its half. The red coral has a
// second half that no picture shows.
static CORAL_PARTS: [PPart; 16] = nautilus_parts(&[
    pp("corals", &NO_CUBES, [8.0, 4.5, -8.0]).of(5),
    pp("blue_coral", &CORAL_BLUE, [-14.0, 0.0, 5.5])
        .of(CORALS)
        .rot(0.0, -FRAC_PI_4, 0.0),
    pp("blue_coral_2", &CORAL_BLUE, [-14.0, 0.0, 3.5])
        .of(CORALS)
        .rot(0.0, FRAC_PI_4, 0.0),
    pp("pink_coral", &CORAL_PINK, [-12.5, -18.0, 11.0]).of(CORALS),
    pp("pink_coral_2", &CORAL_PINK_2, [-14.0, -13.5, 15.0])
        .of(CORALS)
        .rot(0.0, 0.0, FRAC_PI_2),
    pp("red_coral", &CORAL_RED, [-0.5, -1.0, 1.5])
        .of(CORALS)
        .rot(0.0, -0.829, 0.0),
    pp("yellow_coral", &CORAL_YELLOW, [0.0, -11.0, 11.0])
        .of(CORALS)
        .rot(0.0, FRAC_PI_4, 0.0),
    pp("yellow_coral_2", &CORAL_YELLOW, [0.0, -11.0, 13.0])
        .of(CORALS)
        .rot(0.0, -FRAC_PI_4, 0.0),
]);

// net: nautilus/nautilus_baby.png
const BABY_SHELL: [Cube; 3] = [
    c([0.0, 0.0], [-6.0, -4.0, -1.0], [7.0, 4.0, 7.0]),
    c([0.0, 11.0], [-6.0, 0.0, -1.0], [7.0, 4.0, 9.0]),
    c([23.0, 11.0], [-6.0, 0.0, 5.0], [7.0, 4.0, 0.0]),
];
const BABY_BODY: [Cube; 2] = [
    c([0.0, 24.0], [-2.5, -3.0, -1.0], [5.0, 4.0, 7.0]).grow(-UNDER_SHELL),
    c([0.0, 35.0], [-2.5, -3.0, 4.0], [5.0, 4.0, 0.0]),
];
const BABY_UPPER: [Cube; 1] = [c([24.0, 24.0], [-2.5, -1.0, 0.1], [5.0, 2.0, 2.0])];
const BABY_LOWER: [Cube; 1] = [c([24.0, 28.0], [-2.5, -1.0, 0.1], [5.0, 2.0, 2.0])];
const BABY_INNER: [Cube; 1] = [c([24.0, 32.0], [-1.5, -1.0, -0.8], [3.0, 2.0, 2.0])];

static NAUTILUS_BABY_PARTS: [PPart; 6] = [
    pp("root", &NO_CUBES, [-0.5, 28.0, -0.5]),
    pp("body", &BABY_BODY, [0.5, -5.0, 3.0])
        .of(0)
        .anim(PAnim::Nautilus(NautilusPart::Body)),
    pp("inner_mouth", &BABY_INNER, [0.0, -1.01, 4.9])
        .of(1)
        .anim(PAnim::Nautilus(NautilusPart::InnerMouth)),
    pp("lower_mouth", &BABY_LOWER, [0.0, -0.01, 3.9])
        .of(1)
        .anim(PAnim::Nautilus(NautilusPart::Mouth(-1.0))),
    pp("upper_mouth", &BABY_UPPER, [0.0, -2.01, 3.9])
        .of(1)
        .anim(PAnim::Nautilus(NautilusPart::Mouth(1.0))),
    pp("shell", &BABY_SHELL, [3.0, -8.0, -2.0]).of(0),
];

const NAUTILUS_NET: [u32; 2] = [128, 128];
/// The inflation of the saddle over the shell (pixels), fitted to a picture; the armour has none.
const SADDLE_GROW: f32 = 0.2;

/// The nautilus armours in the order of [`Look::body_item`], which counts them from 1.
const NAUTILUS_ARMOUR: [&str; 5] = [
    tex!("equipment/nautilus_body/iron.png"),
    tex!("equipment/nautilus_body/gold.png"),
    tex!("equipment/nautilus_body/diamond.png"),
    tex!("equipment/nautilus_body/netherite.png"),
    tex!("equipment/nautilus_body/copper.png"),
];

fn worn_layers(look: &Look, out: &mut Layers) {
    let armour = look
        .body_item
        .checked_sub(1)
        .and_then(|i| NAUTILUS_ARMOUR.get(usize::from(i)));
    if let Some(path) = armour {
        out.push(Layer::base(path, NAUTILUS_NET).on(BODY_ARMOUR, 0.0));
    }
    if look.saddled {
        out.push(
            Layer::base(tex!("equipment/nautilus_saddle/saddle.png"), NAUTILUS_NET)
                .on(SADDLE, SADDLE_GROW),
        );
    }
}

fn nautilus_layers(look: &Look, out: &mut Layers) {
    out.push(Layer::base(tex!("nautilus/nautilus.png"), NAUTILUS_NET));
    worn_layers(look, out);
}

fn nautilus_baby_layers(_: &Look, out: &mut Layers) {
    out.push(Layer::base(tex!("nautilus/nautilus_baby.png"), [64, 64]));
}

fn zombie_layers(look: &Look, out: &mut Layers) {
    out.push(Layer::base(
        tex!("nautilus/zombie_nautilus.png"),
        NAUTILUS_NET,
    ));
    worn_layers(look, out);
}

fn coral_layers(look: &Look, out: &mut Layers) {
    out.push(Layer::base(
        tex!("nautilus/zombie_nautilus_coral.png"),
        NAUTILUS_NET,
    ));
    worn_layers(look, out);
}

const GHAST: usize = 0;
const NAUTILUS: usize = 1;
const ZOMBIE_NAUTILUS: usize = 2;
pub(super) static GHAST_NAUTILUS_MODELS: [PModel; 3] = [
    model(
        "minecraft:happy_ghast",
        GHAST_SCALE,
        &GHAST_PARTS,
        ghast_layers,
        2.0,
    ),
    model(
        "minecraft:nautilus",
        1.0,
        &NAUTILUS_PARTS,
        nautilus_layers,
        0.7,
    )
    .two_sided(),
    model(
        "minecraft:zombie_nautilus",
        1.0,
        &NAUTILUS_PARTS,
        zombie_layers,
        0.7,
    )
    .two_sided(),
];

static GHAST_HARNESSED: PModel = model(
    "minecraft:happy_ghast",
    GHAST_SCALE,
    &GHAST_HARNESS_PARTS,
    ghast_harness_layers,
    2.0,
)
.two_sided();
static GHAST_BABY: PModel = model(
    "minecraft:happy_ghast",
    GHAST_BABY_SCALE,
    &GHAST_BABY_PARTS,
    ghast_baby_layers,
    // The recorded radius is 0.475, and a baby's shadow is drawn half as wide.
    0.95,
);
static NAUTILUS_BABY: PModel = model(
    "minecraft:nautilus",
    1.0,
    &NAUTILUS_BABY_PARTS,
    nautilus_baby_layers,
    0.7,
)
.two_sided();
static ZOMBIE_CORAL: PModel = model(
    "minecraft:zombie_nautilus",
    1.0,
    &CORAL_PARTS,
    coral_layers,
    0.7,
)
.two_sided();

/// The model `model` changes to for a baby, a harness or a variant: those have parts of their
/// own. Any other model stays as it is.
pub fn state_model(model: &'static PModel, look: &Look, baby: bool) -> &'static PModel {
    let is = |index: usize| std::ptr::eq(model, &GHAST_NAUTILUS_MODELS[index]);
    if is(GHAST) {
        if baby {
            &GHAST_BABY
        } else if harness(look).is_some() {
            &GHAST_HARNESSED
        } else {
            model
        }
    } else if is(NAUTILUS) && baby {
        &NAUTILUS_BABY
    } else if is(ZOMBIE_NAUTILUS) && look.variant != 0 {
        &ZOMBIE_CORAL
    } else {
        model
    }
}

/// The real client shows the underside of a nautilus's lower mouth from below only; every other
/// face shows from both sides.
pub fn drop_lower_lip(quads: &mut Vec<MobQuad>, eye: Vec3) {
    quads.retain(|quad| {
        quad.part != "lower_mouth"
            || quad.normal.y > -0.7
            || quad.normal.dot(eye - quad.corners[0]) > 0.0
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn babies_harnesses_and_variants_have_models_of_their_own() {
        let [ghast, nautilus, zombie] = &GHAST_NAUTILUS_MODELS;
        let plain = Look::default();
        let harnessed = Look {
            body_item: FIRST_DYE + 14,
            ..plain
        };
        assert!(std::ptr::eq(state_model(ghast, &plain, false), ghast));
        assert_eq!(state_model(ghast, &harnessed, false).parts.len(), 13);
        assert_eq!(state_model(ghast, &plain, true).scale, GHAST_BABY_SCALE);
        assert_eq!(state_model(nautilus, &plain, true).parts.len(), 6);
        let warm = Look {
            variant: 1,
            ..plain
        };
        assert_eq!(state_model(zombie, &warm, false).parts.len(), 16);
        let layers = state_model(ghast, &harnessed, false).layers_of(&harnessed);
        assert!(layers.as_slice()[1].path.ends_with("red_harness.png"));
    }

    #[test]
    fn a_nautilus_breathes_like_the_recorded_ones() {
        // Age, walk position and speed, then the upper mouth's angle and how long the body, the
        // mouth and the inner mouth are and how wide the last is (run 52106490191).
        for [age, walked, amount, angle, body, mouth, inner, wide] in [
            [7.96, 0.0, 0.0, 0.0999, 1.0382, 1.0763, 1.0, 0.9618],
            [24.76, 0.0, 0.0, 0.311, 1.1188, 1.2376, 1.0, 0.8812],
            [31.16, 0.0, 0.0, 0.1596, 1.0314, 1.0924, 0.9705, 0.939],
            [40.86, 0.0, 0.0, 0.0, 0.9722, 0.9722, 0.9722, 1.0],
            [47.92, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0],
            [
                55.88, 14.5687, 0.2343, 0.3686, 1.1112, 1.252, 0.9704, 0.8592,
            ],
            [55.3, 4.3459, 0.1026, 0.3993, 1.138, 1.2905, 0.9855, 0.8475],
        ] {
            let turn = NautilusPart::Mouth(1.0).turn(age, walked, amount, 0.0);
            let long = |part: NautilusPart| part.stretch(age, walked, amount);
            for (ours, real) in [
                (turn, angle),
                (long(NautilusPart::Body).z, body),
                (long(NautilusPart::Mouth(1.0)).z, mouth),
                (long(NautilusPart::InnerMouth).z, inner),
                (long(NautilusPart::InnerMouth).x, wide),
            ] {
                assert!((ours - real).abs() < 0.0025, "{age}: {ours} not {real}");
            }
        }
    }

    #[test]
    fn unknown_body_items_draw_no_armour() {
        for body_item in [6, 7, 24, 255] {
            let look = Look {
                body_item,
                ..Look::default()
            };
            for model in &GHAST_NAUTILUS_MODELS {
                assert_eq!(model.layers_of(&look).as_slice().len(), 1);
            }
        }
    }
}
