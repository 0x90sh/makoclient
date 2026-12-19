//! Models of the passive and neutral mobs of 1.21.11 (horses, cats, fish, golems, ...).
//!
//! They live apart from `mob_models` (which holds the table of the models with a fixed texture
//! cell): these models draw layered, variant-dependent textures (coat and markings, collars,
//! saddles, patterns) that the client loads on demand into a ring of cells, so a model here has
//! no fixed cell. The geometry is fitted to real 1.21.11 frames (see the checklist row for the
//! numbers); the texture nets (box sizes and UVs) come from the game's own textures.

use std::f32::consts::{FRAC_PI_2, FRAC_PI_4, FRAC_PI_6, FRAC_PI_8, PI};

use glam::{Mat4, Vec3};

use super::mob_models::{Baby, MobPose, MobQuad, baby_matrices, push_cube};
use crate::mob_parts::{Cube, MAX_PARTS, NO_PARENT, c};
use crate::player_model::{Joint, MODEL_LIFT};

const HALF_PI: f32 = FRAC_PI_2;
const LIMB_FREQUENCY: f32 = 0.6662;

/// The geometry layer of the base model; equipment layers use the higher bits.
pub const BASE: u8 = 1;
pub const SADDLE: u8 = 2;
pub const BODY_ARMOUR: u8 = 4;
pub const DECOR: u8 = 8;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PAnim {
    Static,
    /// The head follows the look direction (replaces the part's angles).
    Look,
    /// The look direction is added to the part's own angles (a horse's head group).
    LookAdd,
    /// Leg swing: `cos(stride + phase) * gain * amount` around X.
    Limb {
        phase: f32,
        gain: f32,
    },
    /// `sin(age * speed + phase) * amp` added to angle `axis` (0 x, 1 y, 2 z), always.
    Sine {
        axis: u8,
        speed: f32,
        amp: f32,
        phase: f32,
    },
    /// Like `Sine`, scaled by the walk amount (`limb_amount`) and driven by the stride.
    Stride {
        axis: u8,
        phase: f32,
        gain: f32,
    },
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PPart {
    pub name: &'static str,
    pub cubes: &'static [Cube],
    pub pivot: [f32; 3],
    pub angles: [f32; 3],
    pub parent: u8,
    pub head: bool,
    /// Bit mask of the geometry layers the part belongs to ([`BASE`], [`SADDLE`], ...).
    pub mask: u8,
    pub anim: PAnim,
}

pub const fn pp(name: &'static str, cubes: &'static [Cube], pivot: [f32; 3]) -> PPart {
    PPart {
        name,
        cubes,
        pivot,
        angles: [0.0; 3],
        parent: NO_PARENT,
        head: false,
        mask: BASE,
        anim: PAnim::Static,
    }
}

impl PPart {
    pub const fn rot(mut self, x: f32, y: f32, z: f32) -> Self {
        self.angles = [x, y, z];
        self
    }

    pub const fn of(mut self, parent: u8) -> Self {
        self.parent = parent;
        self
    }

    /// The part moves with the head when the model is a baby (the baby head is scaled apart).
    pub const fn head(mut self) -> Self {
        self.head = true;
        self
    }

    pub const fn mask(mut self, mask: u8) -> Self {
        self.mask = mask;
        self
    }

    pub const fn anim(mut self, anim: PAnim) -> Self {
        self.anim = anim;
        self
    }

    pub const fn look(mut self) -> Self {
        self.head = true;
        self.anim = PAnim::Look;
        self
    }

    pub const fn limb(mut self, phase: f32, gain: f32) -> Self {
        self.anim = PAnim::Limb { phase, gain };
        self
    }

    pub const fn sine(mut self, axis: u8, speed: f32, amp: f32, phase: f32) -> Self {
        self.anim = PAnim::Sine {
            axis,
            speed,
            amp,
            phase,
        };
        self
    }
}

/// What the entity data says about a mob, reduced to what its drawing needs.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Look {
    /// Index of the coat / colour / variant in the model's own texture list.
    pub variant: u8,
    /// Index of the second variant axis (horse markings, tropical fish pattern), 0 for none.
    pub marking: u8,
    pub tame: bool,
    pub angry: bool,
    /// Dye colour index of a collar, or -1 for none.
    pub collar: i8,
    /// Colours of a tropical fish body and pattern, as dye indices.
    pub body_colour: u8,
    pub pattern_colour: u8,
    /// 0 none, then the horse armour material (1 leather ... 6 netherite, 7 copper), or a carpet
    /// dye + 8 on a llama.
    pub body_item: u8,
    pub saddled: bool,
    pub chested: bool,
    /// Pufferfish puff state 0 to 2.
    pub puff: u8,
    pub sitting: bool,
    pub sleeping: bool,
    pub lying: bool,
    pub hanging: bool,
    /// The entity is out of water (fish lie on their side).
    pub flop: bool,
    /// The mob has a mushroom / charged / sheared style flag of its own.
    pub flag: bool,
}

impl Default for Look {
    fn default() -> Self {
        Self {
            variant: 0,
            marking: 0,
            tame: false,
            angry: false,
            collar: -1,
            body_colour: 0,
            pattern_colour: 0,
            body_item: 0,
            saddled: false,
            chested: false,
            puff: 0,
            sitting: false,
            sleeping: false,
            lying: false,
            hanging: false,
            flop: false,
            flag: false,
        }
    }
}

/// One textured draw of the model: a jar texture, which geometry layer it covers and how.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Layer {
    pub path: &'static str,
    pub tex_size: [u32; 2],
    pub tint: [f32; 3],
    /// Geometry layers drawn with this texture ([`BASE`], [`SADDLE`], ...).
    pub mask: u8,
    /// How far each cube is inflated for this layer (pixels).
    pub grow: f32,
    /// Drawn at full brightness without shading (glowing eyes, the glow squid).
    pub emissive: bool,
}

impl Layer {
    pub const fn base(path: &'static str, tex_size: [u32; 2]) -> Self {
        Self {
            path,
            tex_size,
            tint: [1.0; 3],
            mask: BASE,
            grow: 0.0,
            emissive: false,
        }
    }

    pub const fn on(mut self, mask: u8, grow: f32) -> Self {
        self.mask = mask;
        self.grow = grow;
        self
    }

    pub const fn tinted(mut self, tint: [f32; 3]) -> Self {
        self.tint = tint;
        self
    }

    pub const fn glowing(mut self) -> Self {
        self.emissive = true;
        self
    }
}

pub const MAX_LAYERS: usize = 6;

/// The layers of one mob, in draw order.
#[derive(Debug, Clone, Copy)]
pub struct Layers {
    items: [Layer; MAX_LAYERS],
    len: usize,
}

impl Layers {
    pub const fn new() -> Self {
        Self {
            items: [Layer::base("", [0, 0]); MAX_LAYERS],
            len: 0,
        }
    }

    pub fn push(&mut self, layer: Layer) {
        if self.len < MAX_LAYERS {
            self.items[self.len] = layer;
            self.len += 1;
        }
    }

    pub fn as_slice(&self) -> &[Layer] {
        &self.items[..self.len]
    }
}

impl Default for Layers {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Clone, Copy)]
pub struct PModel {
    pub name: &'static str,
    pub scale: f32,
    pub baby: Baby,
    pub parts: &'static [PPart],
    pub layers: fn(&Look, &mut Layers),
    /// The shadow radius on the ground (blocks); 0 draws none.
    pub shadow: f32,
}

impl std::fmt::Debug for PModel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PModel").field("name", &self.name).finish()
    }
}

pub(super) const fn model(
    name: &'static str,
    scale: f32,
    parts: &'static [PPart],
    layers: fn(&Look, &mut Layers),
    shadow: f32,
) -> PModel {
    PModel {
        name,
        scale,
        baby: Baby::None,
        parts,
        layers,
        shadow,
    }
}

impl PModel {
    pub(super) const fn with_baby(mut self, baby: Baby) -> Self {
        self.baby = baby;
        self
    }

    pub fn part_index(&self, name: &str) -> Option<usize> {
        self.parts.iter().position(|p| p.name == name)
    }

    pub fn layers_of(&self, look: &Look) -> Layers {
        let mut layers = Layers::new();
        (self.layers)(look, &mut layers);
        layers
    }

    /// The part matrices of the model in `pose` (block units, entity-relative like the quads).
    pub fn pose_parts(&self, pose: &MobPose, look: &Look, mats: &mut [Mat4; MAX_PARTS]) {
        let mut joints = [Joint {
            pivot: Vec3::ZERO,
            angles: Vec3::ZERO,
        }; MAX_PARTS];
        for (joint, part) in joints.iter_mut().zip(self.parts) {
            joint.pivot = Vec3::from(part.pivot);
            joint.angles = Vec3::from(part.angles);
        }
        animate(&mut joints, self.parts, pose, look);
        let whole_baby = if pose.baby && self.baby == Baby::Whole {
            0.5
        } else {
            1.0
        };
        let scale = self.scale * pose.scale * whole_baby;
        let lean = if look.flop {
            // Out of water a fish lies on its side.
            Mat4::from_translation(Vec3::new(0.0, 0.1, 0.0)) * Mat4::from_rotation_z(HALF_PI)
        } else {
            Mat4::IDENTITY
        };
        let root = Mat4::from_translation(pose.position)
            * Mat4::from_rotation_y((180.0 - pose.body_yaw).to_radians())
            * lean
            * Mat4::from_scale(Vec3::new(-scale, -scale, scale))
            * Mat4::from_translation(Vec3::new(0.0, -MODEL_LIFT, 0.0));
        let babied = if pose.baby {
            baby_matrices(self.baby)
        } else {
            None
        };
        for (i, part) in self.parts.iter().enumerate().take(MAX_PARTS) {
            let group = if part.parent == NO_PARENT {
                match (babied, part.head) {
                    (Some((head, _)), true) => root * head,
                    (Some((_, body)), false) => root * body,
                    (None, _) => root,
                }
            } else {
                mats[usize::from(part.parent)]
            };
            mats[i] = group * joints[i].matrix();
        }
    }

    /// The quads of the parts in `mask`, each cube inflated by `grow` pixels, on the matrices
    /// from [`Self::pose_parts`]. `uv_shift` is added to every UV (the texture sits in a corner
    /// of its sheet cell).
    pub fn emit(
        &self,
        mats: &[Mat4; MAX_PARTS],
        mask: u8,
        grow: f32,
        tex_size: [u32; 2],
        out: &mut Vec<MobQuad>,
    ) {
        out.clear();
        let inv = [1.0 / tex_size[0] as f32, 1.0 / tex_size[1] as f32];
        for (i, part) in self.parts.iter().enumerate().take(MAX_PARTS) {
            if part.mask & mask == 0 {
                continue;
            }
            for cube in part.cubes {
                if grow == 0.0 {
                    push_cube(out, mats[i], cube, inv, part.name, false, false);
                } else {
                    let mut grown = *cube;
                    grown.inflate += grow;
                    push_cube(out, mats[i], &grown, inv, part.name, false, false);
                }
            }
        }
    }

    pub fn quad_count(&self) -> usize {
        self.parts
            .iter()
            .filter(|p| p.mask & BASE != 0)
            .flat_map(|p| p.cubes.iter())
            .filter(|cb| cb.size != [0.0; 3])
            .count()
            * 6
    }
}

fn animate(joints: &mut [Joint], parts: &[PPart], pose: &MobPose, look: &Look) {
    let stride = pose.limb_swing * LIMB_FREQUENCY;
    let amount = pose.limb_amount;
    let _ = look;
    for (i, part) in parts.iter().enumerate() {
        let a = &mut joints[i].angles;
        match part.anim {
            PAnim::Static => {}
            PAnim::Look => {
                a.y = pose.head_yaw.to_radians();
                a.x = pose.head_pitch.to_radians();
            }
            PAnim::LookAdd => {
                a.y += pose.head_yaw.to_radians();
                a.x += pose.head_pitch.to_radians();
            }
            PAnim::Limb { phase, gain } => {
                a.x = (stride + phase).cos() * gain * amount;
            }
            PAnim::Sine {
                axis,
                speed,
                amp,
                phase,
            } => {
                let v = (pose.age * speed + phase).sin() * amp;
                add_axis(a, axis, v);
            }
            PAnim::Stride { axis, phase, gain } => {
                let v = (stride + phase).sin() * gain * amount;
                add_axis(a, axis, v);
            }
        }
    }
}

fn add_axis(a: &mut Vec3, axis: u8, v: f32) {
    match axis {
        0 => a.x += v,
        1 => a.y += v,
        _ => a.z += v,
    }
}

pub(super) const LEG_SWING: f32 = 1.4;

macro_rules! tex {
    ($p:literal) => {
        concat!("assets/minecraft/textures/entity/", $p)
    };
}

/// The colours of the sixteen dyes (collars, carpets), as multipliers.
pub const DYE_COLOURS: [[f32; 3]; 16] = [
    [0.976, 1.0, 0.996],
    [0.976, 0.502, 0.114],
    [0.780, 0.306, 0.741],
    [0.227, 0.702, 0.855],
    [0.996, 0.847, 0.239],
    [0.502, 0.780, 0.122],
    [0.953, 0.545, 0.667],
    [0.278, 0.310, 0.322],
    [0.616, 0.616, 0.592],
    [0.086, 0.612, 0.612],
    [0.537, 0.196, 0.722],
    [0.235, 0.267, 0.667],
    [0.514, 0.329, 0.196],
    [0.369, 0.486, 0.086],
    [0.690, 0.180, 0.149],
    [0.114, 0.114, 0.129],
];

pub(super) fn dye(index: i8) -> [f32; 3] {
    DYE_COLOURS[usize::try_from(index).unwrap_or(0).min(15)]
}

pub(super) const NO_CUBES: [Cube; 0] = [];

fn none(_: &Look, _: &mut Layers) {}

// net: cat/tabby.png
const CAT_HEAD: [Cube; 4] = [
    c([0.0, 0.0], [-2.5, -2.0, -3.0], [5.0, 4.0, 5.0]),
    c([0.0, 24.0], [-1.5, -0.001, -4.0], [3.0, 2.0, 2.0]),
    c([0.0, 10.0], [-2.0, -3.0, 0.0], [1.0, 1.0, 2.0]),
    c([6.0, 10.0], [1.0, -3.0, 0.0], [1.0, 1.0, 2.0]),
];
const CAT_BODY: [Cube; 1] = [c([20.0, 0.0], [-2.0, 3.0, -8.0], [4.0, 16.0, 6.0])];
const CAT_TAIL1: [Cube; 1] = [c([0.0, 15.0], [-0.5, 0.0, 0.0], [1.0, 8.0, 1.0])];
const CAT_TAIL2: [Cube; 1] = [c([4.0, 15.0], [-0.5, 0.0, 0.0], [1.0, 8.0, 1.0])];
const CAT_BACK_LEG: [Cube; 1] = [c([8.0, 13.0], [-1.0, 0.0, 1.0], [2.0, 6.0, 2.0])];
const CAT_FRONT_LEG: [Cube; 1] = [c([40.0, 0.0], [-1.0, 0.0, 0.0], [2.0, 10.0, 2.0])];

static CAT_PARTS: [PPart; 8] = [
    pp("head", &CAT_HEAD, [0.0, 15.0, -9.0]).look(),
    pp("body", &CAT_BODY, [0.0, 12.0, -10.0]).rot(HALF_PI, 0.0, 0.0),
    pp("tail1", &CAT_TAIL1, [0.0, 15.0, 8.0]).rot(0.9, 0.0, 0.0),
    pp("tail2", &CAT_TAIL2, [0.0, 20.0, 14.0]).rot(1.7278, 0.0, 0.0),
    pp("back_left_leg", &CAT_BACK_LEG, [1.1, 18.0, 5.0]).limb(PI, LEG_SWING),
    pp("back_right_leg", &CAT_BACK_LEG, [-1.1, 18.0, 5.0]).limb(0.0, LEG_SWING),
    pp("front_left_leg", &CAT_FRONT_LEG, [1.2, 14.1, -5.0]).limb(0.0, LEG_SWING),
    pp("front_right_leg", &CAT_FRONT_LEG, [-1.2, 14.1, -5.0]).limb(PI, LEG_SWING),
];

/// The cat coats in the order of the variant registry's names (see `cat_variant_index`).
pub const CAT_NAMES: [&str; 11] = [
    "tabby",
    "black",
    "red",
    "siamese",
    "british_shorthair",
    "calico",
    "persian",
    "ragdoll",
    "white",
    "jellie",
    "all_black",
];
const CAT_TEXTURES: [&str; 11] = [
    tex!("cat/tabby.png"),
    tex!("cat/black.png"),
    tex!("cat/red.png"),
    tex!("cat/siamese.png"),
    tex!("cat/british_shorthair.png"),
    tex!("cat/calico.png"),
    tex!("cat/persian.png"),
    tex!("cat/ragdoll.png"),
    tex!("cat/white.png"),
    tex!("cat/jellie.png"),
    tex!("cat/all_black.png"),
];

fn cat_layers(look: &Look, out: &mut Layers) {
    let path = CAT_TEXTURES[usize::from(look.variant).min(CAT_TEXTURES.len() - 1)];
    out.push(Layer::base(path, [64, 32]));
    if look.collar >= 0 {
        out.push(
            Layer::base(tex!("cat/cat_collar.png"), [64, 32])
                .on(BASE, 0.01)
                .tinted(dye(look.collar)),
        );
    }
}

fn ocelot_layers(_: &Look, out: &mut Layers) {
    out.push(Layer::base(tex!("cat/ocelot.png"), [64, 32]));
}

// net: rabbit/brown.png
const RABBIT_FOOT: [Cube; 1] = [c([26.0, 24.0], [-1.0, 5.5, -3.7], [2.0, 1.0, 7.0])];
const RABBIT_FOOT_R: [Cube; 1] = [c([8.0, 24.0], [-1.0, 5.5, -3.7], [2.0, 1.0, 7.0])];
const RABBIT_HAUNCH_L: [Cube; 1] = [c([30.0, 15.0], [-1.0, 0.0, 0.0], [2.0, 4.0, 5.0])];
const RABBIT_HAUNCH_R: [Cube; 1] = [c([16.0, 15.0], [-1.0, 0.0, 0.0], [2.0, 4.0, 5.0])];
const RABBIT_BODY: [Cube; 1] = [c([0.0, 0.0], [-3.0, -2.0, -10.0], [6.0, 5.0, 10.0])];
const RABBIT_FRONT_L: [Cube; 1] = [c([8.0, 15.0], [-1.0, 0.0, -1.0], [2.0, 7.0, 2.0])];
const RABBIT_FRONT_R: [Cube; 1] = [c([0.0, 15.0], [-1.0, 0.0, -1.0], [2.0, 7.0, 2.0])];
const RABBIT_HEAD: [Cube; 2] = [
    c([32.0, 0.0], [-2.5, -4.0, -5.0], [5.0, 4.0, 5.0]),
    c([32.0, 9.0], [-0.5, -2.5, -5.5], [1.0, 1.0, 1.0]),
];
const RABBIT_EAR_R: [Cube; 1] = [c([52.0, 0.0], [-2.5, -9.0, -1.0], [2.0, 5.0, 1.0])];
const RABBIT_EAR_L: [Cube; 1] = [c([58.0, 0.0], [0.5, -9.0, -1.0], [2.0, 5.0, 1.0])];
const RABBIT_TAIL: [Cube; 1] = [c([52.0, 6.0], [-1.5, -1.5, 0.0], [3.0, 3.0, 2.0])];

static RABBIT_PARTS: [PPart; 11] = [
    pp("head", &RABBIT_HEAD, [0.0, 16.0, -1.0]).look(),
    pp("body", &RABBIT_BODY, [0.0, 19.0, 8.0]).rot(-FRAC_PI_8, 0.0, 0.0),
    pp("left_foot", &RABBIT_FOOT, [3.0, 17.5, 3.7]),
    pp("right_foot", &RABBIT_FOOT_R, [-3.0, 17.5, 3.7]),
    pp("left_haunch", &RABBIT_HAUNCH_L, [3.0, 17.5, 3.7]),
    pp("right_haunch", &RABBIT_HAUNCH_R, [-3.0, 17.5, 3.7]),
    pp("left_front_leg", &RABBIT_FRONT_L, [3.0, 17.0, -1.0]),
    pp("right_front_leg", &RABBIT_FRONT_R, [-3.0, 17.0, -1.0]),
    pp("right_ear", &RABBIT_EAR_R, [0.0, 16.0, -1.0])
        .rot(0.0, -0.2618, 0.0)
        .head(),
    pp("left_ear", &RABBIT_EAR_L, [0.0, 16.0, -1.0])
        .rot(0.0, 0.2618, 0.0)
        .head(),
    pp("tail", &RABBIT_TAIL, [0.0, 20.0, 7.0]).rot(-0.3491, 0.0, 0.0),
];

const RABBIT_TEXTURES: [&str; 8] = [
    tex!("rabbit/brown.png"),
    tex!("rabbit/white.png"),
    tex!("rabbit/black.png"),
    tex!("rabbit/white_splotched.png"),
    tex!("rabbit/gold.png"),
    tex!("rabbit/salt.png"),
    tex!("rabbit/toast.png"),
    tex!("rabbit/caerbannog.png"),
];

fn rabbit_layers(look: &Look, out: &mut Layers) {
    let path = RABBIT_TEXTURES[usize::from(look.variant).min(RABBIT_TEXTURES.len() - 1)];
    out.push(Layer::base(path, [64, 32]));
}

// net: fox/fox.png
const FOX_HEAD: [Cube; 4] = [
    c([1.0, 5.0], [-3.0, -2.0, -5.0], [8.0, 6.0, 6.0]),
    c([8.0, 1.0], [-3.0, -4.0, -1.0], [2.0, 2.0, 1.0]),
    c([15.0, 1.0], [3.0, -4.0, -1.0], [2.0, 2.0, 1.0]),
    c([6.0, 18.0], [-1.0, 2.01, -8.0], [4.0, 2.0, 3.0]),
];
const FOX_BODY: [Cube; 1] = [c([24.0, 15.0], [-3.0, 3.0, -3.0], [6.0, 11.0, 6.0])];
const FOX_LEG_A: [Cube; 1] = [c([13.0, 24.0], [2.0, 0.5, -1.0], [2.0, 6.0, 2.0])];
const FOX_LEG_B: [Cube; 1] = [c([4.0, 24.0], [2.0, 0.5, -1.0], [2.0, 6.0, 2.0])];
const FOX_TAIL: [Cube; 1] = [c([30.0, 0.0], [2.0, 0.0, -1.0], [4.0, 9.0, 5.0])];

static FOX_PARTS: [PPart; 7] = [
    pp("head", &FOX_HEAD, [-1.0, 16.5, -3.0]).look(),
    pp("body", &FOX_BODY, [0.0, 16.0, -6.0]).rot(HALF_PI, 0.0, 0.0),
    pp("right_hind_leg", &FOX_LEG_A, [-5.0, 17.5, 7.0]).limb(0.0, LEG_SWING),
    pp("left_hind_leg", &FOX_LEG_B, [-1.0, 17.5, 7.0]).limb(PI, LEG_SWING),
    pp("right_front_leg", &FOX_LEG_A, [-5.0, 17.5, 0.0]).limb(PI, LEG_SWING),
    pp("left_front_leg", &FOX_LEG_B, [-1.0, 17.5, 0.0]).limb(0.0, LEG_SWING),
    pp("tail", &FOX_TAIL, [-4.0, 15.0, -1.0])
        .rot(-0.0524, 0.0, 0.0)
        .of(1),
];

fn fox_layers(look: &Look, out: &mut Layers) {
    let path = match (look.variant, look.sleeping) {
        (0, false) => tex!("fox/fox.png"),
        (0, true) => tex!("fox/fox_sleep.png"),
        (_, false) => tex!("fox/snow_fox.png"),
        (_, true) => tex!("fox/snow_fox_sleep.png"),
    };
    out.push(Layer::base(path, [48, 32]));
}

// net: bee/bee.png
const BEE_BODY: [Cube; 1] = [c([0.0, 0.0], [-3.5, -4.0, -5.0], [7.0, 7.0, 10.0])];
const BEE_STINGER: [Cube; 1] = [c([26.0, 7.0], [0.0, -1.0, 5.0], [0.0, 1.0, 2.0])];
const BEE_ANT_L: [Cube; 1] = [c([2.0, 0.0], [1.5, -2.0, -3.0], [1.0, 2.0, 1.0])];
const BEE_ANT_R: [Cube; 1] = [c([2.0, 3.0], [-2.5, -2.0, -3.0], [1.0, 2.0, 1.0])];
const BEE_WING_R: [Cube; 1] = [c([0.0, 18.0], [-9.0, 0.0, 0.0], [9.0, 0.0, 6.0])];
const BEE_WING_L: [Cube; 1] = [c([0.0, 18.0], [0.0, 0.0, 0.0], [9.0, 0.0, 6.0]).flip()];
const BEE_LEG: [Cube; 1] = [c([26.0, 1.0], [-5.0, 0.0, 0.0], [7.0, 2.0, 0.0])];

static BEE_PARTS: [PPart; 8] = [
    pp("body", &BEE_BODY, [0.0, 19.0, 0.0]),
    pp("stinger", &BEE_STINGER, [0.0, 0.0, 0.0]).of(0),
    pp("left_antenna", &BEE_ANT_L, [0.0, -2.0, -5.0]).of(0),
    pp("right_antenna", &BEE_ANT_R, [0.0, -2.0, -5.0]).of(0),
    pp("right_wing", &BEE_WING_R, [-1.5, -4.0, -3.0])
        .rot(0.0, -0.2618, 0.0)
        .of(0)
        .sine(2, 2.1, 0.5, 0.0),
    pp("left_wing", &BEE_WING_L, [1.5, -4.0, -3.0])
        .rot(0.0, 0.2618, 0.0)
        .of(0)
        .sine(2, 2.1, -0.5, 0.0),
    pp("front_legs", &BEE_LEG, [1.5, 3.0, -2.0]).of(0),
    pp("back_legs", &BEE_LEG, [1.5, 3.0, 1.0]).of(0),
];

fn bee_layers(look: &Look, out: &mut Layers) {
    let path = match (look.angry, look.flag) {
        (false, false) => tex!("bee/bee.png"),
        (false, true) => tex!("bee/bee_nectar.png"),
        (true, false) => tex!("bee/bee_angry.png"),
        (true, true) => tex!("bee/bee_angry_nectar.png"),
    };
    out.push(Layer::base(path, [64, 64]));
}

// net: parrot/parrot_red_blue.png
const PARROT_BODY: [Cube; 1] = [c([2.0, 8.0], [-1.5, 0.0, -1.5], [3.0, 6.0, 3.0])];
const PARROT_TAIL: [Cube; 1] = [c([22.0, 1.0], [-1.5, -1.0, -1.0], [3.0, 4.0, 1.0])];
const PARROT_WING: [Cube; 1] = [c([19.0, 8.0], [-0.5, 0.0, -1.5], [1.0, 5.0, 3.0])];
const PARROT_HEAD: [Cube; 1] = [c([2.0, 2.0], [-1.0, -1.5, -1.0], [2.0, 3.0, 2.0])];
const PARROT_CREST: [Cube; 1] = [c([10.0, 0.0], [-1.0, -0.5, -2.0], [2.0, 1.0, 4.0])];
const PARROT_BEAK_A: [Cube; 1] = [c([11.0, 7.0], [-0.5, -1.0, -1.5], [1.0, 2.0, 1.0])];
const PARROT_BEAK_B: [Cube; 1] = [c([16.0, 7.0], [-0.5, 0.0, -1.5], [1.0, 2.0, 1.0])];
const PARROT_LEG: [Cube; 1] = [c([14.0, 18.0], [-0.5, 0.0, -0.5], [1.0, 2.0, 1.0])];

static PARROT_PARTS: [PPart; 10] = [
    pp("body", &PARROT_BODY, [0.0, 16.5, -3.0]).rot(0.4937, 0.0, 0.0),
    pp("tail", &PARROT_TAIL, [0.0, 21.07, 1.16]).rot(1.015, 0.0, 0.0),
    pp("left_wing", &PARROT_WING, [1.5, 16.94, -2.76]).rot(-0.6981, 0.0, 0.0),
    pp("right_wing", &PARROT_WING, [-1.5, 16.94, -2.76]).rot(-0.6981, 0.0, 0.0),
    pp("head", &PARROT_HEAD, [0.0, 15.69, -2.76]).look(),
    pp("crest", &PARROT_CREST, [0.0, 15.69, -2.76]).look(),
    pp("beak_a", &PARROT_BEAK_A, [0.0, 16.0, -2.76]).look(),
    pp("beak_b", &PARROT_BEAK_B, [0.0, 16.0, -2.76]).look(),
    pp("left_leg", &PARROT_LEG, [1.0, 22.0, -1.0]).limb(0.0, 0.0),
    pp("right_leg", &PARROT_LEG, [-1.0, 22.0, -1.0]).limb(0.0, 0.0),
];

const PARROT_TEXTURES: [&str; 5] = [
    tex!("parrot/parrot_red_blue.png"),
    tex!("parrot/parrot_blue.png"),
    tex!("parrot/parrot_green.png"),
    tex!("parrot/parrot_yellow_blue.png"),
    tex!("parrot/parrot_grey.png"),
];

fn parrot_layers(look: &Look, out: &mut Layers) {
    let path = PARROT_TEXTURES[usize::from(look.variant).min(PARROT_TEXTURES.len() - 1)];
    out.push(Layer::base(path, [32, 32]));
}

// net: horse/horse_brown.png
const HORSE_BODY: [Cube; 1] = [c([0.0, 32.0], [-5.0, -8.0, -17.0], [10.0, 10.0, 22.0])];
const HORSE_HEAD: [Cube; 1] = [c([0.0, 13.0], [-3.0, -11.0, -2.0], [6.0, 5.0, 7.0])];
const HORSE_MOUTH: [Cube; 1] = [c([0.0, 25.0], [-2.0, -11.0, -7.0], [4.0, 5.0, 5.0])];
const HORSE_NECK: [Cube; 1] = [c([0.0, 35.0], [-2.0, -11.0, -2.0], [4.0, 12.0, 7.0])];
const HORSE_MANE: [Cube; 1] = [c([56.0, 36.0], [-1.0, -11.0, 5.0], [2.0, 16.0, 2.0])];
const HORSE_EAR_L: [Cube; 1] = [c([19.0, 16.0], [0.55, -13.0, 4.0], [2.0, 3.0, 1.0])];
const HORSE_EAR_R: [Cube; 1] = [c([19.0, 16.0], [-2.55, -13.0, 4.0], [2.0, 3.0, 1.0])];
const HORSE_TAIL: [Cube; 1] = [c([42.0, 36.0], [-1.5, 0.0, 0.0], [3.0, 14.0, 4.0])];
const HORSE_LEG: [Cube; 1] = [c([48.0, 21.0], [-2.0, 0.0, -2.0], [4.0, 11.0, 4.0])];
const HORSE_LEG_M: [Cube; 1] = [c([48.0, 21.0], [-2.0, 0.0, -2.0], [4.0, 11.0, 4.0]).flip()];
// net: horse/donkey.png
const DONKEY_EAR_L: [Cube; 1] = [c([0.0, 12.0], [-0.5, -18.0, 4.0], [2.0, 7.0, 1.0])];
const DONKEY_EAR_R: [Cube; 1] = [c([0.0, 12.0], [-1.5, -18.0, 4.0], [2.0, 7.0, 1.0]).flip()];

const FRONT_GAIN: f32 = LEG_SWING;
static HORSE_PARTS: [PPart; 13] = [
    pp("body", &HORSE_BODY, [0.0, 11.0, 5.0]),
    pp("head_parts", &NO_CUBES, [0.0, 4.0, -10.0])
        .rot(FRAC_PI_6, 0.0, 0.0)
        .anim(PAnim::LookAdd)
        .head(),
    pp("head", &HORSE_HEAD, [0.0; 3]).of(1),
    pp("mouth", &HORSE_MOUTH, [0.0; 3]).of(1),
    pp("neck", &HORSE_NECK, [0.0; 3]).of(1),
    pp("mane", &HORSE_MANE, [0.0; 3]).of(1),
    pp("left_ear", &HORSE_EAR_L, [0.0; 3]).of(1),
    pp("right_ear", &HORSE_EAR_R, [0.0; 3]).of(1),
    pp("tail", &HORSE_TAIL, [0.0, 4.0, 10.0]).rot(FRAC_PI_6, 0.0, 0.0),
    pp("right_hind_leg", &HORSE_LEG_M, [-4.0, 13.0, 7.0]).limb(0.0, FRONT_GAIN),
    pp("left_hind_leg", &HORSE_LEG, [4.0, 13.0, 7.0]).limb(PI, FRONT_GAIN),
    pp("right_front_leg", &HORSE_LEG_M, [-4.0, 13.0, -9.0]).limb(PI, FRONT_GAIN),
    pp("left_front_leg", &HORSE_LEG, [4.0, 13.0, -9.0]).limb(0.0, FRONT_GAIN),
];
static DONKEY_PARTS: [PPart; 13] = [
    HORSE_PARTS[0],
    HORSE_PARTS[1],
    HORSE_PARTS[2],
    HORSE_PARTS[3],
    HORSE_PARTS[4],
    HORSE_PARTS[5],
    pp("left_ear", &DONKEY_EAR_L, [0.0; 3])
        .of(1)
        .rot(0.0, 0.0, 0.2618),
    pp("right_ear", &DONKEY_EAR_R, [0.0; 3])
        .of(1)
        .rot(0.0, 0.0, -0.2618),
    HORSE_PARTS[8],
    HORSE_PARTS[9],
    HORSE_PARTS[10],
    HORSE_PARTS[11],
    HORSE_PARTS[12],
];

const HORSE_COATS: [&str; 7] = [
    tex!("horse/horse_white.png"),
    tex!("horse/horse_creamy.png"),
    tex!("horse/horse_chestnut.png"),
    tex!("horse/horse_brown.png"),
    tex!("horse/horse_black.png"),
    tex!("horse/horse_gray.png"),
    tex!("horse/horse_darkbrown.png"),
];
const HORSE_MARKINGS: [&str; 4] = [
    tex!("horse/horse_markings_white.png"),
    tex!("horse/horse_markings_whitefield.png"),
    tex!("horse/horse_markings_whitedots.png"),
    tex!("horse/horse_markings_blackdots.png"),
];

fn horse_layers(look: &Look, out: &mut Layers) {
    out.push(Layer::base(
        HORSE_COATS[usize::from(look.variant).min(HORSE_COATS.len() - 1)],
        [64, 64],
    ));
    if look.marking > 0 {
        out.push(Layer::base(
            HORSE_MARKINGS[usize::from(look.marking - 1).min(HORSE_MARKINGS.len() - 1)],
            [64, 64],
        ));
    }
}

fn donkey_layers(_: &Look, out: &mut Layers) {
    out.push(Layer::base(tex!("horse/donkey.png"), [64, 64]));
}

fn mule_layers(_: &Look, out: &mut Layers) {
    out.push(Layer::base(tex!("horse/mule.png"), [64, 64]));
}

fn skeleton_horse_layers(_: &Look, out: &mut Layers) {
    out.push(Layer::base(tex!("horse/horse_skeleton.png"), [64, 64]));
}

fn zombie_horse_layers(_: &Look, out: &mut Layers) {
    out.push(Layer::base(tex!("horse/horse_zombie.png"), [64, 64]));
}

// net: llama/brown.png
const LLAMA_HEAD: [Cube; 5] = [
    c([0.0, 0.0], [-2.0, -14.0, -10.0], [4.0, 4.0, 9.0]),
    c([0.0, 14.0], [-4.0, -16.0, -6.0], [8.0, 18.0, 6.0]),
    c([17.0, 0.0], [-4.0, -19.0, -4.0], [3.0, 3.0, 2.0]),
    c([17.0, 0.0], [1.0, -19.0, -4.0], [3.0, 3.0, 2.0]),
    c([0.0, 0.0], [0.0, 0.0, 0.0], [0.0, 0.0, 0.0]),
];
const LLAMA_BODY: [Cube; 1] = [c([29.0, 0.0], [-6.0, -10.0, -7.0], [12.0, 18.0, 10.0])];
const LLAMA_CHEST_R: [Cube; 1] = [c([45.0, 28.0], [-3.0, 0.0, 0.0], [8.0, 8.0, 3.0])];
const LLAMA_CHEST_L: [Cube; 1] = [c([45.0, 41.0], [-3.0, 0.0, 0.0], [8.0, 8.0, 3.0])];
const LLAMA_LEG: [Cube; 1] = [c([29.0, 29.0], [-2.0, 0.0, -2.0], [4.0, 14.0, 4.0])];

static LLAMA_PARTS: [PPart; 9] = [
    pp("head", &LLAMA_HEAD, [0.0, 7.0, -6.0]).look(),
    pp("body", &LLAMA_BODY, [0.0, 5.0, 2.0]).rot(HALF_PI, 0.0, 0.0),
    pp("right_chest", &LLAMA_CHEST_R, [-8.5, 3.0, 3.0])
        .rot(0.0, HALF_PI, 0.0)
        .mask(0),
    pp("left_chest", &LLAMA_CHEST_L, [5.5, 3.0, 3.0])
        .rot(0.0, HALF_PI, 0.0)
        .mask(0),
    pp("right_hind_leg", &LLAMA_LEG, [-3.5, 10.0, 6.0]).limb(0.0, LEG_SWING),
    pp("left_hind_leg", &LLAMA_LEG, [3.5, 10.0, 6.0]).limb(PI, LEG_SWING),
    pp("right_front_leg", &LLAMA_LEG, [-3.5, 10.0, -5.0]).limb(PI, LEG_SWING),
    pp("left_front_leg", &LLAMA_LEG, [3.5, 10.0, -5.0]).limb(0.0, LEG_SWING),
    pp("none", &NO_CUBES, [0.0; 3]),
];

const LLAMA_COATS: [&str; 4] = [
    tex!("llama/creamy.png"),
    tex!("llama/white.png"),
    tex!("llama/brown.png"),
    tex!("llama/gray.png"),
];

fn llama_layers(look: &Look, out: &mut Layers) {
    out.push(Layer::base(
        LLAMA_COATS[usize::from(look.variant).min(3)],
        [128, 64],
    ));
}

fn trader_llama_layers(_: &Look, out: &mut Layers) {
    out.push(Layer::base(tex!("llama/creamy.png"), [128, 64]));
}

// net: bear/polarbear.png
const BEAR_HEAD: [Cube; 4] = [
    c([0.0, 0.0], [-3.5, -3.0, -3.0], [7.0, 7.0, 7.0]),
    c([0.0, 44.0], [-2.5, 1.0, -6.0], [5.0, 3.0, 3.0]),
    c([26.0, 0.0], [-4.5, -4.0, -1.0], [2.0, 2.0, 1.0]),
    c([26.0, 0.0], [2.5, -4.0, -1.0], [2.0, 2.0, 1.0]).flip(),
];
const BEAR_BODY: [Cube; 2] = [
    c([0.0, 19.0], [-5.0, -13.0, -7.0], [14.0, 14.0, 11.0]),
    c([39.0, 0.0], [-4.0, -25.0, -7.0], [12.0, 12.0, 10.0]),
];
const BEAR_HIND: [Cube; 1] = [c([50.0, 22.0], [-2.0, 0.0, -2.0], [4.0, 10.0, 8.0])];
const BEAR_FRONT: [Cube; 1] = [c([50.0, 40.0], [-2.0, 0.0, -2.0], [4.0, 10.0, 6.0])];

static BEAR_PARTS: [PPart; 6] = [
    pp("head", &BEAR_HEAD, [0.0, 10.0, -16.0]).look(),
    pp("body", &BEAR_BODY, [-2.0, 9.0, 12.0]).rot(HALF_PI, 0.0, 0.0),
    pp("right_hind_leg", &BEAR_HIND, [-4.5, 14.0, 6.0]).limb(0.0, LEG_SWING),
    pp("left_hind_leg", &BEAR_HIND, [4.5, 14.0, 6.0]).limb(PI, LEG_SWING),
    pp("right_front_leg", &BEAR_FRONT, [-3.5, 14.0, -8.0]).limb(PI, LEG_SWING),
    pp("left_front_leg", &BEAR_FRONT, [3.5, 14.0, -8.0]).limb(0.0, LEG_SWING),
];

fn bear_layers(_: &Look, out: &mut Layers) {
    out.push(Layer::base(tex!("bear/polarbear.png"), [128, 64]));
}

// net: wolf/wolf.png
const WOLF_HEAD: [Cube; 4] = [
    c([0.0, 0.0], [-3.0, -3.0, -3.0], [6.0, 6.0, 4.0]),
    c([16.0, 14.0], [-3.0, -5.0, 0.0], [2.0, 2.0, 1.0]),
    c([16.0, 14.0], [1.0, -5.0, 0.0], [2.0, 2.0, 1.0]),
    c([0.0, 10.0], [-1.5, 0.0, -3.0], [3.0, 3.0, 4.0]),
];
const WOLF_BODY: [Cube; 1] = [c([18.0, 14.0], [-4.0, -2.0, -3.0], [6.0, 9.0, 6.0])];
const WOLF_MANE: [Cube; 1] = [c([21.0, 0.0], [-4.0, -3.0, -3.0], [8.0, 6.0, 7.0])];
const WOLF_LEG: [Cube; 1] = [c([0.0, 18.0], [-1.0, 0.0, -1.0], [2.0, 8.0, 2.0])];
const WOLF_TAIL: [Cube; 1] = [c([9.0, 18.0], [-1.0, 0.0, -1.0], [2.0, 8.0, 2.0])];

static WOLF_PARTS_P: [PPart; 8] = [
    pp("head", &WOLF_HEAD, [-1.0, 13.5, -7.0]).look(),
    pp("body", &WOLF_BODY, [0.0, 14.0, 2.0]).rot(HALF_PI, 0.0, 0.0),
    pp("mane", &WOLF_MANE, [-1.0, 14.0, -3.0]).rot(HALF_PI, 0.0, 0.0),
    pp("leg_back_right", &WOLF_LEG, [-2.5, 16.0, 7.0]).limb(0.0, LEG_SWING),
    pp("leg_back_left", &WOLF_LEG, [0.5, 16.0, 7.0]).limb(PI, LEG_SWING),
    pp("leg_front_right", &WOLF_LEG, [-2.5, 16.0, -4.0]).limb(PI, LEG_SWING),
    pp("leg_front_left", &WOLF_LEG, [0.5, 16.0, -4.0]).limb(0.0, LEG_SWING),
    pp("tail", &WOLF_TAIL, [-1.0, 12.0, 8.0])
        .rot(0.6283, 0.0, 0.0)
        .sine(0, 0.1, 0.1, 0.0),
];

/// Wolf variants in the order of the variant registry's names.
pub const WOLF_NAMES: [&str; 9] = [
    "ashen", "black", "chestnut", "pale", "rusty", "snowy", "spotted", "striped", "woods",
];
const WOLF_WILD: [&str; 9] = [
    tex!("wolf/wolf_ashen.png"),
    tex!("wolf/wolf_black.png"),
    tex!("wolf/wolf_chestnut.png"),
    tex!("wolf/wolf.png"),
    tex!("wolf/wolf_rusty.png"),
    tex!("wolf/wolf_snowy.png"),
    tex!("wolf/wolf_spotted.png"),
    tex!("wolf/wolf_striped.png"),
    tex!("wolf/wolf_woods.png"),
];
const WOLF_TAME: [&str; 9] = [
    tex!("wolf/wolf_ashen_tame.png"),
    tex!("wolf/wolf_black_tame.png"),
    tex!("wolf/wolf_chestnut_tame.png"),
    tex!("wolf/wolf_tame.png"),
    tex!("wolf/wolf_rusty_tame.png"),
    tex!("wolf/wolf_snowy_tame.png"),
    tex!("wolf/wolf_spotted_tame.png"),
    tex!("wolf/wolf_striped_tame.png"),
    tex!("wolf/wolf_woods_tame.png"),
];
const WOLF_ANGRY: [&str; 9] = [
    tex!("wolf/wolf_ashen_angry.png"),
    tex!("wolf/wolf_black_angry.png"),
    tex!("wolf/wolf_chestnut_angry.png"),
    tex!("wolf/wolf_angry.png"),
    tex!("wolf/wolf_rusty_angry.png"),
    tex!("wolf/wolf_snowy_angry.png"),
    tex!("wolf/wolf_spotted_angry.png"),
    tex!("wolf/wolf_striped_angry.png"),
    tex!("wolf/wolf_woods_angry.png"),
];

fn wolf_layers(look: &Look, out: &mut Layers) {
    let i = usize::from(look.variant).min(8);
    let path = if look.angry {
        WOLF_ANGRY[i]
    } else if look.tame {
        WOLF_TAME[i]
    } else {
        WOLF_WILD[i]
    };
    out.push(Layer::base(path, [64, 32]));
    if look.tame && look.collar >= 0 {
        out.push(
            Layer::base(tex!("wolf/wolf_collar.png"), [64, 32])
                .on(BASE, 0.0)
                .tinted(dye(look.collar)),
        );
    }
}

// net: squid/squid.png
const SQUID_BODY: [Cube; 1] = [c([0.0, 0.0], [-6.0, -8.0, -6.0], [12.0, 16.0, 12.0])];
const SQUID_TENTACLE: [Cube; 1] = [c([48.0, 0.0], [-1.0, 0.0, -1.0], [2.0, 18.0, 2.0])];

static SQUID_PARTS: [PPart; 9] = [
    pp("body", &SQUID_BODY, [0.0, 16.0, 0.0]),
    pp("tentacle0", &SQUID_TENTACLE, [5.000, 23.0, 0.000])
        .rot(0.0, FRAC_PI_2, 0.0)
        .sine(0, 0.15, 0.2, 0.0),
    pp("tentacle1", &SQUID_TENTACLE, [3.536, 23.0, 3.536])
        .rot(0.0, FRAC_PI_4, 0.0)
        .sine(0, 0.15, 0.2, 1.0),
    pp("tentacle2", &SQUID_TENTACLE, [0.000, 23.0, 5.000])
        .rot(0.0, 0.0000, 0.0)
        .sine(0, 0.15, 0.2, 2.0),
    pp("tentacle3", &SQUID_TENTACLE, [-3.536, 23.0, 3.536])
        .rot(0.0, -FRAC_PI_4, 0.0)
        .sine(0, 0.15, 0.2, 3.0),
    pp("tentacle4", &SQUID_TENTACLE, [-5.000, 23.0, 0.000])
        .rot(0.0, -FRAC_PI_2, 0.0)
        .sine(0, 0.15, 0.2, 4.0),
    pp("tentacle5", &SQUID_TENTACLE, [-3.536, 23.0, -3.536])
        .rot(0.0, -2.3562, 0.0)
        .sine(0, 0.15, 0.2, 5.0),
    pp("tentacle6", &SQUID_TENTACLE, [-0.000, 23.0, -5.000])
        .rot(0.0, -PI, 0.0)
        .sine(0, 0.15, 0.2, 6.0),
    pp("tentacle7", &SQUID_TENTACLE, [3.536, 23.0, -3.536])
        .rot(0.0, -3.9270, 0.0)
        .sine(0, 0.15, 0.2, 7.0),
];

fn squid_layers(_: &Look, out: &mut Layers) {
    out.push(Layer::base(tex!("squid/squid.png"), [64, 32]));
}

fn glow_squid_layers(_: &Look, out: &mut Layers) {
    out.push(Layer::base(tex!("squid/glow_squid.png"), [64, 32]).glowing());
}

// net: snow_golem.png
const SNOW_HEAD: [Cube; 1] = [c([0.0, 0.0], [-4.0, -8.0, -4.0], [8.0, 8.0, 8.0])];
const SNOW_UPPER: [Cube; 1] = [c([0.0, 36.0], [-6.0, -12.0, -6.0], [12.0, 12.0, 12.0])];
const SNOW_LOWER: [Cube; 1] = [c([0.0, 16.0], [-5.0, -10.0, -5.0], [10.0, 10.0, 10.0])];
const SNOW_ARM: [Cube; 1] = [c([32.0, 0.0], [-1.0, 0.0, -1.0], [12.0, 2.0, 2.0])];

static SNOW_PARTS: [PPart; 5] = [
    pp("head", &SNOW_HEAD, [0.0, 2.0, 0.0]).look(),
    pp("upper_body", &SNOW_UPPER, [0.0, 14.0, 0.0]),
    pp("lower_body", &SNOW_LOWER, [0.0, 24.0, 0.0]),
    pp("left_arm", &SNOW_ARM, [5.0, 6.0, 0.0]).rot(0.0, 0.0, 1.0),
    pp("right_arm", &SNOW_ARM, [-5.0, 6.0, 0.0]).rot(0.0, PI, -1.0),
];

fn snow_golem_layers(_: &Look, out: &mut Layers) {
    out.push(Layer::base(tex!("snow_golem.png"), [64, 64]));
}

pub static PASSIVE_MODELS: [PModel; 18] = [
    model("minecraft:cat", 0.8, &CAT_PARTS, cat_layers, 0.4).with_baby(Baby::Whole),
    model("minecraft:ocelot", 1.0, &CAT_PARTS, ocelot_layers, 0.4).with_baby(Baby::Whole),
    model("minecraft:rabbit", 1.0, &RABBIT_PARTS, rabbit_layers, 0.3).with_baby(Baby::Whole),
    model("minecraft:fox", 1.0, &FOX_PARTS, fox_layers, 0.4).with_baby(Baby::Whole),
    model("minecraft:bee", 1.0, &BEE_PARTS, bee_layers, 0.4).with_baby(Baby::Whole),
    model("minecraft:parrot", 1.0, &PARROT_PARTS, parrot_layers, 0.3),
    model("minecraft:horse", 1.0, &HORSE_PARTS, horse_layers, 0.75).with_baby(Baby::Whole),
    model("minecraft:donkey", 0.87, &DONKEY_PARTS, donkey_layers, 0.75).with_baby(Baby::Whole),
    model("minecraft:mule", 0.92, &DONKEY_PARTS, mule_layers, 0.75).with_baby(Baby::Whole),
    model(
        "minecraft:skeleton_horse",
        1.0,
        &HORSE_PARTS,
        skeleton_horse_layers,
        0.75,
    )
    .with_baby(Baby::Whole),
    model(
        "minecraft:zombie_horse",
        1.0,
        &HORSE_PARTS,
        zombie_horse_layers,
        0.75,
    )
    .with_baby(Baby::Whole),
    model("minecraft:llama", 1.0, &LLAMA_PARTS, llama_layers, 0.75).with_baby(Baby::Whole),
    model(
        "minecraft:trader_llama",
        1.0,
        &LLAMA_PARTS,
        trader_llama_layers,
        0.75,
    )
    .with_baby(Baby::Whole),
    model("minecraft:polar_bear", 1.2, &BEAR_PARTS, bear_layers, 1.0).with_baby(Baby::Quad),
    model("minecraft:wolf", 1.0, &WOLF_PARTS_P, wolf_layers, 0.5).with_baby(Baby::Quad),
    model(
        "minecraft:snow_golem",
        1.0,
        &SNOW_PARTS,
        snow_golem_layers,
        0.5,
    )
    .with_baby(Baby::Whole),
    model("minecraft:squid", 1.0, &SQUID_PARTS, squid_layers, 0.0).with_baby(Baby::Whole),
    model(
        "minecraft:glow_squid",
        1.0,
        &SQUID_PARTS,
        glow_squid_layers,
        0.0,
    )
    .with_baby(Baby::Whole),
];

/// The passive model called `name` (`minecraft:` prefix optional).
pub fn passive_model(name: &str) -> Option<&'static PModel> {
    let short = name.strip_prefix("minecraft:").unwrap_or(name);
    PASSIVE_MODELS
        .iter()
        .chain(super::passive_more::MORE_MODELS.iter())
        .find(|m| m.name.strip_prefix("minecraft:") == Some(short))
}

#[allow(dead_code)]
fn unused() {
    let _ = none;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn models_fit_the_part_budget() {
        for m in PASSIVE_MODELS
            .iter()
            .chain(super::super::passive_more::MORE_MODELS.iter())
        {
            assert!(m.parts.len() <= MAX_PARTS, "{} has too many parts", m.name);
            assert!(m.quad_count() > 0, "{} draws nothing", m.name);
            assert!(passive_model(m.name).is_some());
        }
    }

    #[test]
    fn every_model_has_a_base_layer_for_default_look() {
        for m in PASSIVE_MODELS
            .iter()
            .chain(super::super::passive_more::MORE_MODELS.iter())
        {
            let layers = m.layers_of(&Look::default());
            assert!(!layers.as_slice().is_empty(), "{} has no layers", m.name);
            for l in layers.as_slice() {
                assert!(l.path.ends_with(".png"), "{}: {}", m.name, l.path);
            }
        }
    }

    #[test]
    fn variants_never_index_out_of_range() {
        for m in PASSIVE_MODELS
            .iter()
            .chain(super::super::passive_more::MORE_MODELS.iter())
        {
            for variant in [0u8, 1, 5, 11, 99, 255] {
                let look = Look {
                    variant,
                    marking: variant,
                    collar: 15,
                    tame: true,
                    ..Look::default()
                };
                let _ = m.layers_of(&look);
            }
        }
    }
}
