//! More 1.21.11 particle types a server can send in the Level Particles packet: dust and dust
//! transition, note, happy and angry villager, splash, end rod, totem, the effect family, soul
//! and soul fire flame, small flame and item crack. Every number comes from the real client's
//! particle engine recorded by the oracle (`1.21.11-particles/09_packet_more_a`, `10_...b`,
//! `11_packet_shapes`, `01_packet_types`; see the checklist row and the difftest
//! `particles_1211`). The random parts are fitted to the recorded ranges and medians.

use mako_particles::spawn::{BLOCK_DUST, HEART, WATER_SPLASH, make as make_old};
use mako_particles::{Anim, Behaviour, Particle, Rng, Sprite};
use mako_protocol::v774::metadata::ParticleData;

pub const ID_ANGRY_VILLAGER: i32 = 0;
pub const ID_DUST: i32 = 14;
pub const ID_DUST_COLOR_TRANSITION: i32 = 15;
pub const ID_EFFECT: i32 = 16;
pub const ID_END_ROD: i32 = 20;
pub const ID_SOUL_FIRE_FLAME: i32 = 40;
pub const ID_SOUL: i32 = 41;
pub const ID_HAPPY_VILLAGER: i32 = 43;
pub const ID_INSTANT_EFFECT: i32 = 46;
pub const ID_ITEM: i32 = 47;
pub const ID_NOTE: i32 = 56;
pub const ID_TOTEM_OF_UNDYING: i32 = 66;
pub const ID_SPLASH: i32 = 68;
pub const ID_WITCH: i32 = 69;
pub const ID_SMALL_FLAME: i32 = 91;

const NOTE_CELL: usize = 176;
const GLINT_CELL: usize = 177;
const ANGRY_CELL: usize = 178;
const SOUL_FIRE_CELL: usize = 179;
const GLITTER_CELL: usize = 184;
const EFFECT_CELL: usize = 192;
const SPELL_CELL: usize = 200;
const SOUL_CELL: usize = 208;
const GENERIC_CELL: usize = 0;
const FLAME_CELL: usize = 48;
const GLITTER_FRAMES: i32 = 8;
const SOUL_FRAMES: i32 = 11;
const GENERIC_FRAMES: i32 = 8;

/// The extra cells these particles use in the particle sheet, with the 1.21.11 texture names.
pub fn sheet_cells() -> Vec<(usize, String)> {
    let mut cells = vec![
        (NOTE_CELL, "note".to_string()),
        (GLINT_CELL, "glint".to_string()),
        (ANGRY_CELL, "angry".to_string()),
        (SOUL_FIRE_CELL, "soul_fire_flame".to_string()),
    ];
    for frame in 0..GLITTER_FRAMES as usize {
        cells.push((GLITTER_CELL + frame, format!("glitter_{frame}")));
        cells.push((EFFECT_CELL + frame, format!("effect_{frame}")));
        cells.push((SPELL_CELL + frame, format!("spell_{frame}")));
    }
    for frame in 0..SOUL_FRAMES as usize {
        cells.push((SOUL_CELL + frame, format!("soul_{frame}")));
    }
    cells
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum More {
    Dust,
    DustTransition,
    Effect,
    InstantEffect,
    Witch,
    EndRod,
    SoulFireFlame,
    SmallFlame,
    Soul,
    Happy,
    Angry,
    Item,
    Note,
    Totem,
    Splash,
}

/// The type behind a 1.21.11 particle id, `None` for the ones this module does not draw.
pub fn kind(id: i32) -> Option<More> {
    Some(match id {
        ID_DUST => More::Dust,
        ID_DUST_COLOR_TRANSITION => More::DustTransition,
        ID_EFFECT => More::Effect,
        ID_INSTANT_EFFECT => More::InstantEffect,
        ID_WITCH => More::Witch,
        ID_END_ROD => More::EndRod,
        ID_SOUL_FIRE_FLAME => More::SoulFireFlame,
        ID_SMALL_FLAME => More::SmallFlame,
        ID_SOUL => More::Soul,
        ID_HAPPY_VILLAGER => More::Happy,
        ID_ANGRY_VILLAGER => More::Angry,
        ID_ITEM => More::Item,
        ID_NOTE => More::Note,
        ID_TOTEM_OF_UNDYING => More::Totem,
        ID_SPLASH => More::Splash,
        _ => return None,
    })
}

/// What an item crack particle needs from the item: a solid tile of the block atlas and the
/// average colour of each quarter of the item's icon (the real particle shows one quarter of the
/// icon; here it is drawn as the flat colour of that quarter).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ItemTexture {
    pub solid: [f32; 4],
    pub quarters: [[f32; 3]; 4],
}

/// A random kick: each axis uniform in `-0.4 * scale ..= 0.4 * scale`.
fn kick(rng: &mut Rng, scale: f64) -> [f64; 3] {
    [
        rng.signed() * 0.4 * scale,
        rng.signed() * 0.4 * scale,
        rng.signed() * 0.4 * scale,
    ]
}

fn plus(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

/// `(1..2) * 0.1` half sizes of the common particle: `scale` is the half size over 0.1.
fn base_scale(rng: &mut Rng) -> f32 {
    ((rng.unit() * 0.5 + 0.5) * 2.0) as f32
}

/// 8 over 0.2 to 1.0, the lifetime law of the smoke family.
fn life(rng: &mut Rng, over: f64) -> i32 {
    (over / (rng.unit() * 0.8 + 0.2)) as i32
}

fn rgb(color: i32) -> [f32; 3] {
    [
        ((color >> 16) & 255) as f32 / 255.0,
        ((color >> 8) & 255) as f32 / 255.0,
        (color & 255) as f32 / 255.0,
    ]
}

fn std(
    pos: [f64; 3],
    vel: [f64; 3],
    friction: f32,
    gravity: f32,
    anim: Anim,
    cell: usize,
) -> Particle {
    let mut p = Particle::new(
        pos,
        vel,
        Behaviour::Std121 {
            friction,
            anim,
            fade: false,
        },
    );
    p.gravity = gravity;
    p.collides = false;
    p.set_index(cell as i32);
    p
}

fn generic() -> Anim {
    Anim::Reverse {
        first: GENERIC_CELL as i32,
        frames: GENERIC_FRAMES,
    }
}

/// The dust shade: the colour is dimmed by a random 0.5 to 0.97 (recorded red 0.50..0.95).
fn dust_shade(rng: &mut Rng) -> f32 {
    (0.5 + rng.unit() * 0.47) as f32
}

/// Makes one particle of `kind` born at `pos` with the packet's velocity `vel`.
pub fn make(
    kind: More,
    pos: [f64; 3],
    vel: [f64; 3],
    data: &ParticleData,
    item: Option<&ItemTexture>,
    rng: &mut Rng,
) -> Option<Particle> {
    let mut p = match kind {
        More::Dust | More::DustTransition => {
            let (scale, from, to) = match data {
                ParticleData::Dust { color, scale } => (*scale, rgb(*color), rgb(*color)),
                ParticleData::DustColorTransition {
                    from_color,
                    to_color,
                    scale,
                } => (*scale, rgb(*from_color), rgb(*to_color)),
                _ => (1.0, [1.0, 0.0, 0.0], [1.0, 0.0, 0.0]),
            };
            let scale = if scale.is_finite() {
                scale.clamp(0.01, 4.0)
            } else {
                1.0
            };
            let mut p = std(pos, kick(rng, 0.04), 0.96, 0.0, generic(), GENERIC_CELL + 7);
            p.scale = base_scale(rng) * 0.75 * scale;
            p.max_age = (life(rng, 8.0) as f64 * f64::from(scale)) as i32;
            let shade = dust_shade(rng);
            p.colour = from.map(|c| c * shade);
            if kind == More::DustTransition {
                // Each end of the fade has its own random shade (recorded: the red end 0.72, the
                // blue end 0.77 on one particle).
                let end_shade = dust_shade(rng);
                p.behaviour = Behaviour::Fade {
                    friction: 0.96,
                    from: p.colour,
                    to: to.map(|c| c * end_shade),
                };
            }
            p
        }
        More::Effect | More::InstantEffect | More::Witch => {
            let (first, colour) = match (kind, data) {
                (More::Effect, ParticleData::Spell { color, .. }) => (EFFECT_CELL, rgb(*color)),
                (More::InstantEffect, ParticleData::Spell { color, .. }) => {
                    (SPELL_CELL, rgb(*color))
                }
                (More::Effect, _) => (EFFECT_CELL, [1.0; 3]),
                _ => (SPELL_CELL, [1.0; 3]),
            };
            let mut p = std(
                pos,
                plus(kick(rng, 0.058), vel),
                0.96,
                -0.1,
                Anim::Reverse {
                    first: first as i32,
                    frames: GLITTER_FRAMES,
                },
                first + 7,
            );
            p.scale = base_scale(rng) * 0.75;
            p.max_age = life(rng, 8.0);
            p.colour = colour;
            if kind == More::Witch {
                let c = (0.35 + rng.unit() * 0.5) as f32;
                p.colour = [c, 0.0, c];
            }
            p
        }
        More::EndRod | More::Totem => {
            let totem = kind == More::Totem;
            let mut p = std(
                pos,
                vel,
                if totem { 0.6 } else { 0.91 },
                if totem { 1.25 } else { 0.0125 },
                Anim::Reverse {
                    first: GLITTER_CELL as i32,
                    frames: GLITTER_FRAMES,
                },
                GLITTER_CELL + 7,
            );
            p.scale = base_scale(rng) * 0.75;
            p.max_age = 60 + rng.below(12) as i32;
            p.behaviour = Behaviour::Std121 {
                friction: if totem { 0.6 } else { 0.91 },
                anim: Anim::Reverse {
                    first: GLITTER_CELL as i32,
                    frames: GLITTER_FRAMES,
                },
                fade: true,
            };
            if totem {
                // Two palettes were recorded: greens and yellows.
                let t = rng.unit() as f32;
                p.colour = if rng.below(4) != 0 {
                    [0.1 + 0.18 * t, 0.4 + 0.3 * t, rng.unit() as f32 * 0.2]
                } else {
                    [0.62 + 0.17 * t, 0.65 + 0.24 * t, rng.unit() as f32 * 0.2]
                };
            }
            p
        }
        More::SoulFireFlame | More::SmallFlame => {
            let soul = kind == More::SoulFireFlame;
            let cell = if soul { SOUL_FIRE_CELL } else { FLAME_CELL };
            let mut p = std(
                pos,
                plus(kick(rng, 0.0037), vel),
                0.96,
                0.0,
                Anim::None,
                cell,
            );
            p.scale = base_scale(rng) * if soul { 1.0 } else { 0.5 };
            p.max_age = life(rng, 8.0) + 4;
            p.full_bright = true;
            p
        }
        More::Soul => {
            let mut p = std(
                pos,
                plus(kick(rng, 0.0041), vel),
                0.96,
                0.0,
                Anim::Forward {
                    first: SOUL_CELL as i32,
                    frames: SOUL_FRAMES,
                },
                SOUL_CELL,
            );
            p.scale = base_scale(rng) * 1.5;
            p.max_age = life(rng, 8.0) + 4;
            p
        }
        More::Happy => {
            let mut p = Particle::new(pos, kick(rng, 0.0081), Behaviour::Countdown { drag: 0.99 });
            p.collides = false;
            p.set_index(GLINT_CELL as i32);
            p.scale = base_scale(rng) * (0.5 + 0.55 * rng.unit() as f32);
            p.max_age = (life(rng, 8.0) as f64 * 2.5) as i32;
            p
        }
        More::Angry => {
            // The heart's motion with the angry cloud sprite, born half a block higher.
            let mut p = make_old(HEART, [pos[0], pos[1] + 0.5, pos[2]], [0.0; 3], None, rng)?;
            let k = kick(rng, 0.0035);
            p.vel = plus(p.vel, k);
            p.set_index(ANGRY_CELL as i32);
            p.collides = false;
            p
        }
        More::Note => {
            let mut p = std(pos, [0.0; 3], 0.66, 0.0, Anim::None, NOTE_CELL);
            let k = kick(rng, 0.0035);
            p.vel = [k[0], k[1] + 0.2, k[2]];
            let hue = vel[0] as f32 * std::f32::consts::TAU;
            let third = std::f32::consts::TAU / 3.0;
            p.colour = [
                (hue.sin() * 0.65 + 0.35).max(0.0),
                ((hue + third).sin() * 0.65 + 0.35).max(0.0),
                ((hue + 2.0 * third).sin() * 0.65 + 0.35).max(0.0),
            ];
            p.scale = base_scale(rng) * 1.5;
            p.max_age = 6;
            p
        }
        More::Splash => {
            // The splash of 1.8.9 keeps the same motion; the gravity is 0.04.
            make_old(WATER_SPLASH, pos, vel, None, rng)?
        }
        More::Item => {
            let texture = item?;
            let mut p = make_old(
                BLOCK_DUST,
                pos,
                [0.0; 3],
                Some(Sprite::Block {
                    rect: texture.solid,
                    tint: [1.0; 3],
                }),
                rng,
            )?;
            // Item pieces fall like the old item crack: gravity 1, friction 0.98, life 4 to 39,
            // half size 0.05..0.10, born with the packet's velocity and a small kick.
            p.vel = plus(kick(rng, 0.04), vel);
            p.scale = base_scale(rng) * 0.5;
            p.max_age = (4.0 / (rng.unit() * 0.9 + 0.1)) as i32;
            p.colour = texture.quarters[rng.below(4) as usize];
            p.gravity = 1.0;
            p
        }
    };
    p.max_age = p.max_age.max(1);
    Some(p)
}
