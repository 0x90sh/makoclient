//! What a panda is up to: it sits, eats, sulks, sneezes, lies on its back or rolls over. The server says
//! only that it does; the client counts how far it is by itself. Read off the recorded pandas of
//! `1.21.11-model-mobs/e4_frog_panda` (oracle run 52117287179) and `1.21.11-shots-kinds4/panda_moods`
//! (52212233401).

use mako_protocol::v774::metadata::EntityDataValue;

use crate::entities::Entity;

const SULKS: u8 = 17;
const EATS: u8 = 19;
const FLAGS: u8 = 22;
const SNEEZING: i8 = 2;
const ROLLING: i8 = 4;
const SITTING: i8 = 8;
const ON_ITS_BACK: i8 = 16;
/// How much of a pose it takes on and gives up in a tick.
const RISE: f32 = 0.15;
const FALL: f32 = 0.19;
/// After this many ticks a roll or a sneeze is over, whatever the server says.
const ROLL_TICKS: u8 = 32;
const SNEEZE_TICKS: u8 = 20;

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct PandaMood {
    /// How far it has sat down, lain down on its back and curled up, 0 to 1.
    pub sits: f32,
    pub lies: f32,
    pub curls: f32,
    /// Ticks since its roll and its sneeze began, 0 without one.
    pub roll: f32,
    pub sneeze: u8,
    pub eats: bool,
    pub sulks: bool,
}

/// Something that goes on for some ticks and is not repeated while the server keeps saying so.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct Bout {
    ticks: u8,
    over: bool,
}

impl Bout {
    /// Whether it goes on after this tick.
    fn tick(&mut self, on: bool, most: u8) -> bool {
        if !on || self.over {
            *self = Self { ticks: 0, over: on };
            return false;
        }
        self.ticks += 1;
        self.over = self.ticks > most;
        !self.over
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Panda {
    now: [f32; 3],
    before: [f32; 3],
    roll: Bout,
    sneeze: Bout,
    eats: bool,
    sulks: bool,
}

impl Panda {
    pub fn tick(&mut self, panda: &Entity) {
        let counts =
            |index| matches!(panda.metadata.get(&index), Some(EntityDataValue::Int(n)) if *n > 0);
        (self.eats, self.sulks) = (counts(EATS), counts(SULKS));
        let flags = match panda.metadata.get(&FLAGS) {
            Some(EntityDataValue::Byte(flags)) => *flags,
            _ => 0,
        };
        self.follow(flags);
    }

    fn follow(&mut self, flags: i8) {
        let on = |flag: i8| flags & flag != 0;
        self.sneeze.tick(on(SNEEZING), SNEEZE_TICKS);
        let rolls = self.roll.tick(on(ROLLING), ROLL_TICKS);
        self.before = self.now;
        for (share, on) in self
            .now
            .iter_mut()
            .zip([on(SITTING), on(ON_ITS_BACK), rolls])
        {
            *share = (*share + if on { RISE } else { -FALL }).clamp(0.0, 1.0);
        }
    }

    pub fn at(&self, t: f32) -> PandaMood {
        let [sits, lies, curls] =
            std::array::from_fn(|i| self.before[i] + (self.now[i] - self.before[i]) * t);
        let roll = match self.roll.ticks {
            0 => 0.0,
            ticks => f32::from(ticks) + t,
        };
        PandaMood {
            sits,
            lies,
            curls,
            roll,
            sneeze: if self.sneeze.over {
                0
            } else {
                self.sneeze.ticks
            },
            eats: self.eats,
            sulks: self.sulks,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The recorded amounts of a panda that rolls from its 19th tick on, for 40 ticks as the server says.
    #[test]
    fn a_panda_rolls_once_and_uncurls() {
        let mut panda = Panda::default();
        let mut seen = 0;
        for tick in 19..60u8 {
            panda.follow(ROLLING);
            for (age, roll, curls) in [
                (19.06, 1.06, 0.009),
                (22.42, 4.42, 0.513),
                (25.76, 7.76, 0.976),
                (50.66, 32.66, 1.0),
                (51.32, 33.32, 0.9392),
                (52.66, 0.0, 0.6846),
                (56.02, 0.0, 0.049),
                (58.02, 0.0, 0.0),
            ] {
                if (f32::from(tick)..f32::from(tick) + 1.0).contains(&age) {
                    let ours = panda.at(age.fract());
                    assert!((ours.roll - roll).abs() < 0.001, "{age}: {ours:?}");
                    assert!((ours.curls - curls).abs() < 0.001, "{age}: {ours:?}");
                    seen += 1;
                }
            }
        }
        assert_eq!(seen, 8);
        panda.follow(0);
        panda.follow(ROLLING);
        assert_eq!(panda.at(0.0).roll, 1.0);
    }

    #[test]
    fn a_panda_sits_down_and_sneezes_like_the_recorded_ones() {
        let mut panda = Panda::default();
        for tick in 1..=30u8 {
            panda.follow(SITTING | SNEEZING);
            let ours = panda.at(0.5);
            assert!((ours.sits - (0.15 * (f32::from(tick) - 0.5)).min(1.0)).abs() < 0.08);
            assert_eq!(ours.sneeze, if tick > 20 { 0 } else { tick });
        }
        assert_eq!(panda.at(1.0).sits, 1.0);
        panda.follow(0);
        assert!((panda.at(1.0).sits - 0.81).abs() < 1e-6);
    }
}
