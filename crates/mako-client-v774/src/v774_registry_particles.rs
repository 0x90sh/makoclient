//! The rest of the 1.21.11 particle registry that moves by the common tick: table rows with the
//! numbers recorded from the real client (`1.21.11-particles/18..21`, difftest `particles_1211`).
//! The sprites live in the second half of the particle sheet (cells 256 and up).

use mako_particles::{Anim, Behaviour, Particle, Rng};
use mako_protocol::v774::metadata::ParticleData;

use crate::v774_more_particles::{base_scale, life_over, plus, uni};

/// The first cell of every group of sprites of this module and its texture names.
const GROUPS: &[(usize, &str, usize)] = &[
    (256, "cherry_", 12),
    (268, "pale_oak_", 12),
    (280, "leaf_", 12),
    (292, "big_smoke_", 12),
    (304, "gust_", 12),
    (316, "small_gust_", 7),
    (323, "sonic_boom_", 16),
    (339, "sculk_charge_", 7),
    (346, "sculk_charge_pop_", 4),
    (350, "sculk_soul_", 11),
    (361, "trial_spawner_detection_", 5),
    (366, "trial_spawner_detection_ominous_", 5),
];
const SINGLES: &[(usize, &str)] = &[
    (371, "drip_hang"),
    (372, "drip_fall"),
    (373, "drip_land"),
    (374, "infested"),
    (375, "raid_omen"),
    (376, "trial_omen"),
    (377, "shriek"),
    (378, "flash"),
    (379, "firefly"),
    (380, "lava"),
];
pub const CHERRY: usize = 256;
pub const BIG_SMOKE: usize = 292;
pub const GUST: usize = 304;
pub const SMALL_GUST: usize = 316;
pub const SCULK_CHARGE: usize = 339;
pub const SCULK_POP: usize = 346;
pub const SCULK_SOUL: usize = 350;
pub const TRIAL: usize = 361;
pub const TRIAL_OMINOUS: usize = 366;
pub const DRIP_FALL: usize = 372;
pub const INFESTED: usize = 374;
pub const RAID_OMEN: usize = 375;
pub const TRIAL_OMEN: usize = 376;
pub const SHRIEK: usize = 377;
const GENERIC: usize = 0;

pub fn sheet_cells() -> Vec<(usize, String)> {
    let mut cells = Vec::new();
    for &(first, prefix, frames) in GROUPS {
        for frame in 0..frames {
            cells.push((first + frame, format!("{prefix}{frame}")));
        }
    }
    for &(cell, name) in SINGLES {
        cells.push((cell, name.to_string()));
    }
    cells
}

#[derive(Debug, Clone, Copy)]
enum Life {
    /// `over / (0.2 + 0.8 u)`, the smoke law, plus `add`.
    Over(f64, i32),
    Range(i32, i32),
}

#[derive(Debug, Clone, Copy)]
enum Size {
    /// `(1 + u) * mult` times the base size.
    Base(f32),
    Fixed(f32),
    /// `lo + (hi - lo) * u^pow`.
    Skew(f32, f32, f32),
}

#[derive(Debug, Clone, Copy)]
enum Colour {
    White,
    Fixed([f32; 3]),
    /// The colour of the packet's colour data.
    Data,
}

#[derive(Debug, Clone, Copy)]
struct Spec {
    id: i32,
    first: usize,
    anim: Anim,
    friction: f32,
    gravity: f32,
    collides: bool,
    life: Life,
    size: Size,
    /// Start velocity: uniform per axis in the range, added to the packet's.
    vel: [[f64; 2]; 3],
    /// The start velocity ranges are `[mean, half width]` of a triangle (two uniforms) instead.
    normal: bool,
    colour: Colour,
    alpha: f32,
    fade: bool,
}

const ZERO: [[f64; 2]; 3] = [[0.0; 2]; 3];
const EFFECT_VEL: [[f64; 2]; 3] = [[-0.0145, 0.0145], [-0.0025, 0.0455], [-0.0145, 0.0145]];

const fn spell(id: i32, first: usize) -> Spec {
    Spec {
        id,
        first,
        anim: Anim::None,
        friction: 0.96,
        gravity: -0.1,
        collides: false,
        life: Life::Over(8.0, 0),
        size: Size::Base(0.75),
        vel: EFFECT_VEL,
        normal: false,
        colour: Colour::White,
        alpha: 1.0,
        fade: false,
    }
}

const fn still(id: i32, first: usize, frames: i32, life: Life, size: Size) -> Spec {
    Spec {
        id,
        first,
        anim: Anim::Forward { first: first as i32, frames },
        friction: 0.98,
        gravity: 0.0,
        collides: false,
        life,
        size,
        vel: ZERO,
        normal: false,
        colour: Colour::White,
        alpha: 1.0,
        fade: false,
    }
}

const SPECS: &[Spec] = &[
    // infested, raid omen, trial omen: the effect motion with one sprite each.
    spell(33, INFESTED),
    spell(111, RAID_OMEN),
    spell(112, TRIAL_OMEN),
    // entity effect: the effect sprites with the packet's colour.
    Spec {
        anim: Anim::Reverse { first: 192, frames: 8 },
        colour: Colour::Data,
        ..spell(21, 199)
    },
    // sculk soul
    Spec {
        id: 37,
        first: SCULK_SOUL,
        anim: Anim::Forward { first: SCULK_SOUL as i32, frames: 11 },
        friction: 0.96,
        gravity: 0.0,
        collides: true,
        life: Life::Over(8.0, 4),
        size: Size::Base(1.5),
        vel: [[-0.00134, 0.00134], [-0.0002, 0.00255], [-0.00144, 0.0014]],
        normal: false,
        colour: Colour::White,
        alpha: 1.0,
        fade: false,
    },
    // sculk charge and its pop
    Spec {
        friction: 0.96,
        life: Life::Range(8, 19),
        size: Size::Base(1.5),
        ..still(38, SCULK_CHARGE, 7, Life::Range(8, 19), Size::Base(1.5))
    },
    Spec {
        friction: 0.96,
        ..still(39, SCULK_POP, 4, Life::Range(6, 9), Size::Base(1.0))
    },
    // gusts: a still picture of 12 and 7 frames
    still(24, GUST, 12, Life::Range(12, 15), Size::Fixed(10.0)),
    still(25, SMALL_GUST, 7, Life::Range(12, 15), Size::Fixed(1.5)),
    // trial spawner detection (plain and ominous)
    Spec {
        friction: 0.96,
        gravity: -0.1,
        collides: true,
        vel: [[0.0, 0.0], [-0.0428, 0.2066], [0.0, 0.0]],
        ..still(106, TRIAL, 5, Life::Range(12, 23), Size::Base(1.125))
    },
    Spec {
        friction: 0.96,
        gravity: -0.1,
        collides: true,
        vel: [[0.0, 0.0], [-0.0428, 0.2066], [0.0, 0.0]],
        ..still(107, TRIAL_OMINOUS, 5, Life::Range(12, 23), Size::Base(1.125))
    },
    // underwater and the nether spores
    Spec {
        friction: 1.0,
        colour: Colour::Fixed([0.4, 0.4, 0.7]),
        life: Life::Over(16.0, 0),
        size: Size::Skew(0.239, 1.513, 1.0),
        anim: Anim::None,
        ..still(67, GENERIC, 1, Life::Over(16.0, 0), Size::Base(1.0))
    },
    Spec {
        friction: 1.0,
        colour: Colour::Fixed([0.9, 0.4, 0.5]),
        life: Life::Over(16.0, 0),
        size: Size::Skew(0.639, 2.276, 1.0),
        vel: [[-0.139, 0.126], [-0.0576, 0.2459], [-0.15, 0.117]],
        anim: Anim::None,
        ..still(83, GENERIC, 1, Life::Over(16.0, 0), Size::Base(1.0))
    },
    Spec {
        friction: 1.0,
        colour: Colour::Fixed([0.1, 0.1, 0.3]),
        life: Life::Over(16.0, 0),
        size: Size::Skew(0.656, 2.3, 1.0),
        vel: [[-0.1544, 0.161], [-0.0363, 0.2647], [-0.1463, 0.1262]],
        anim: Anim::None,
        ..still(84, GENERIC, 1, Life::Over(16.0, 0), Size::Base(1.0))
    },
    // spore blossom air: a long life, a slow sink
    Spec {
        friction: 1.0,
        gravity: 0.01,
        colour: Colour::Fixed([0.32, 0.5, 0.22]),
        vel: [[0.0, 0.09], [-0.02, 0.05], [0.003, 0.09]],
        normal: true,
        anim: Anim::None,
        ..still(85, DRIP_FALL, 1, Life::Range(504, 989), Size::Skew(0.677, 2.208, 1.0))
    },
    // the egg crack and the town aura family of dolphin, mycelium and egg crack come below
];

/// The table row of a particle id.
pub fn find(id: i32) -> Option<usize> {
    SPECS.iter().position(|s| s.id == id)
}

/// The particle ids this module handles.
pub fn ids() -> impl Iterator<Item = i32> {
    SPECS.iter().map(|s| s.id)
}

fn argb(data: &ParticleData) -> [f32; 3] {
    match data {
        ParticleData::Color(c) => [
            ((c >> 16) & 255) as f32 / 255.0,
            ((c >> 8) & 255) as f32 / 255.0,
            (c & 255) as f32 / 255.0,
        ],
        ParticleData::Spell { color, .. } => [
            ((color >> 16) & 255) as f32 / 255.0,
            ((color >> 8) & 255) as f32 / 255.0,
            (color & 255) as f32 / 255.0,
        ],
        _ => [1.0; 3],
    }
}

/// Makes one particle of table row `row`.
pub fn make(
    row: usize,
    pos: [f64; 3],
    vel: [f64; 3],
    data: &ParticleData,
    rng: &mut Rng,
) -> Option<Particle> {
    let s = SPECS.get(row)?;
    let mut own = [0.0; 3];
    for (axis, r) in own.iter_mut().zip(s.vel) {
        *axis = if s.normal {
            r[0] + r[1] * (rng.unit() + rng.unit() - 1.0)
        } else {
            uni(rng, r[0], r[1])
        };
    }
    let v = plus(vel, own);
    let mut p = Particle::new(
        pos,
        v,
        Behaviour::Std121 {
            friction: s.friction,
            anim: s.anim,
            fade: s.fade,
        },
    );
    p.gravity = s.gravity;
    p.collides = s.collides;
    let first = match s.anim {
        Anim::Reverse { first, frames } => first + frames - 1,
        Anim::Forward { first, .. } => first,
        Anim::None => s.first as i32,
    };
    p.set_index(first);
    p.scale = match s.size {
        Size::Base(m) => base_scale(rng) * m,
        Size::Fixed(v) => v,
        Size::Skew(lo, hi, pow) => lo + (hi - lo) * (rng.unit() as f32).powf(pow),
    };
    p.max_age = match s.life {
        Life::Over(over, add) => life_over(rng, over) + add,
        Life::Range(lo, hi) => lo + rng.below((hi - lo + 1) as u32) as i32,
    };
    p.colour = match s.colour {
        Colour::White => [1.0; 3],
        Colour::Fixed(c) => c,
        Colour::Data => argb(data),
    };
    p.alpha = s.alpha;
    p.max_age = p.max_age.max(1);
    Some(p)
}
