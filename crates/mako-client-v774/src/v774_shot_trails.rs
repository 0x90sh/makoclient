//! The particles shot objects leave each tick: smoke, dragon's breath, end rod sparks, portal
//! specks, spit, bubbles in water, the ominous spawner's stars and the sparks of biting fangs.
//! Places, counts and speeds are the ones the real client's particles start with (`1.21.11-shots-thrown-trails`, `b_trails` and
//! `c_wet_trails`, oracle runs 52106696628 and 52107260719).

use mako_physics_v774::ShotKind;

use crate::v774_effects::Effects;
use crate::v774_entity_events::{self, Body};

const BUBBLE: i32 = 3;
const DRAGON_BREATH: i32 = 8;
const END_ROD: i32 = 20;
const PORTAL: i32 = 58;
const SMOKE: i32 = 60;
const SPIT: i32 = 63;
const OMINOUS_SPAWNING: i32 = 110;
const BUBBLES: usize = 4;
const SPITS: usize = 7;
/// Spread of the ominous stars' speed: 0.57, 0.6 and 0.62 on the three axes of 141 of them.
const OMINOUS_SPREAD: f64 = 0.6;

/// Where a rocket that boosts a glider is from the glider's feet: this far away, turned this much from
/// where the glider looks, to the side of the hand with the rockets and level whatever the pitch
/// (`d_boost_trail`, `e_boost_turn`, `f_boost_off`: 0.4924 and 0.0868 blocks at yaw 0).
const BOOST_REACH: f64 = 0.5;
const BOOST_ANGLE: f64 = 80.0;

/// The place of a rocket that boosts a glider with its feet at `feet`, held on the left or right.
pub fn boosting_rocket(feet: [f64; 3], yaw: f32, left: bool) -> [f64; 3] {
    let aside = if left { -BOOST_ANGLE } else { BOOST_ANGLE };
    let (sin, cos) = (f64::from(yaw) + aside).to_radians().sin_cos();
    [
        feet[0] - sin * BOOST_REACH,
        feet[1],
        feet[2] + cos * BOOST_REACH,
    ]
}

/// What left the trail in a tick.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Trail {
    Shot {
        kind: ShotKind,
        /// Where it was before and after the tick's move.
        from: [f64; 3],
        to: [f64; 3],
        motion: [f64; 3],
        /// Whether water slowed or pushed it in this tick.
        wet: bool,
        /// Its first tick.
        first: bool,
    },
    ItemSpawner {
        at: [f64; 3],
    },
    /// Evoker fangs that shut on their prey.
    Bite {
        at: [f64; 3],
    },
}

fn bubbles(effects: &mut Effects, at: [f64; 3], motion: [f64; 3]) {
    for _ in 0..BUBBLES {
        effects.spawn_id(BUBBLE, at, motion);
    }
}

pub fn draw(effects: &mut Effects, trail: Trail) {
    let (kind, from, to, motion, wet, first) = match trail {
        Trail::Shot {
            kind,
            from,
            to,
            motion,
            wet,
            first,
        } => (kind, from, to, motion, wet, first),
        Trail::Bite { at } => {
            let fangs = Body {
                feet: at,
                width: 0.5,
                height: 0.8,
                velocity: [0.0; 3],
                allay: false,
                colour: None,
            };
            v774_entity_events::draw(effects, 4, &fangs);
            return;
        }
        Trail::ItemSpawner { at } => {
            for _ in 0..1 + (effects.unit() * 3.0) as usize {
                let speed = [0; 3].map(|_| effects.gaussian() * OMINOUS_SPREAD);
                effects.spawn_id(OMINOUS_SPAWNING, at, speed);
            }
            return;
        }
    };
    let behind = |at: [f64; 3]| [0, 1, 2].map(|i| at[i] - motion[i] * 0.25);
    let above = |at: [f64; 3], height: f64| [at[0], at[1] + height, at[2]];
    match kind {
        ShotKind::Fireball
        | ShotKind::SmallFireball
        | ShotKind::DragonFireball
        | ShotKind::WitherSkull
        | ShotKind::WindCharge => {
            if wet {
                bubbles(effects, behind(from), motion);
            }
            let smoke = match kind {
                ShotKind::WindCharge => return,
                ShotKind::DragonFireball => DRAGON_BREATH,
                _ => SMOKE,
            };
            effects.spawn_id(smoke, above(to, 0.5), [0.0; 3]);
        }
        ShotKind::ShulkerBullet => effects.spawn_id(END_ROD, above(from, 0.15), [0.0; 3]),
        ShotKind::LlamaSpit => {
            if first {
                for i in 0..SPITS {
                    let share = 0.4 + 0.1 * i as f64;
                    effects.spawn_id(SPIT, from, motion.map(|v| v * share));
                }
            }
        }
        ShotKind::EyeOfEnder => {
            let [x, y, z] = behind(to);
            if wet {
                bubbles(effects, [x, y, z], motion);
            } else {
                let at = [
                    x + effects.signed() * 0.3,
                    y - 0.5,
                    z + effects.signed() * 0.3,
                ];
                effects.spawn_id(PORTAL, at, motion);
            }
        }
        ShotKind::Rocket => effects.rocket_trail(to, motion),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Ticks 20 and 32 of `e_boost_turn` and 20 of `f_boost_off`, less the glider's place.
    #[test]
    fn a_boosting_rocket_is_at_the_gliders_hand() {
        for (yaw, left, off) in [
            (50.0, false, [-0.383, 0.0, -0.3214]),
            (-60.0, false, [-0.171, 0.0, 0.4698]),
            (0.0, true, [0.4924, 0.0, 0.0868]),
        ] {
            let at = boosting_rocket([0.0; 3], yaw, left);
            assert!((0..3).all(|i| (at[i] - off[i]).abs() < 1e-4), "{at:?}");
        }
    }
}
