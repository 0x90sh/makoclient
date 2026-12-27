//! Lightning bolts of 1.21.11: how long they stand, when they strike again and how they flash.
//!
//! Measured on one frame per tick of twelve bolts (`1.21.11-weather-probe`): a strike lights the
//! world for two ticks. The bolt stays until the server removes it and strikes up to three more
//! times, each time in a new shape; the chance grows by a tenth with every dark tick (18 pauses,
//! 2.8 ticks on average).

use mako_render::Bolt;

const LIT_TICKS: u8 = 2;
const MORE_STRIKES: u32 = 3;
/// A bolt the server forgets to remove goes after this many dark ticks.
const FORGOTTEN: u32 = 60;
const MAX_BOLTS: usize = 64;
const TICK: f32 = 0.05;

#[derive(Debug, Clone, PartialEq)]
struct Strike {
    id: i32,
    bolt: Bolt,
    /// Ticks since the last strike, `None` before the first tick.
    age: Option<u32>,
    left: u32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Lightning {
    strikes: Vec<Strike>,
    bolts: Vec<Bolt>,
    lit: u8,
    was_lit: bool,
    pending: f32,
    rng: u64,
    dirty: bool,
}

impl Default for Lightning {
    fn default() -> Self {
        Self {
            strikes: Vec::new(),
            bolts: Vec::new(),
            lit: 0,
            was_lit: false,
            pending: 0.0,
            rng: 0x9E37_79B9_7F4A_7C15,
            dirty: false,
        }
    }
}

impl Lightning {
    pub fn clear(&mut self) {
        *self = Self {
            rng: self.rng,
            dirty: true,
            ..Self::default()
        };
    }

    fn roll(&mut self) -> u64 {
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 7;
        self.rng ^= self.rng << 17;
        self.rng
    }

    pub fn strike(&mut self, id: i32, pos: [f32; 3]) {
        if self.strikes.len() == MAX_BOLTS {
            self.strikes.remove(0);
        }
        let seed = self.roll();
        let left = 1 + (self.roll() >> 33) as u32 % MORE_STRIKES;
        self.strikes.push(Strike {
            id,
            bolt: Bolt {
                pos,
                age: 0.0,
                seed,
            },
            age: None,
            left,
        });
        self.dirty = true;
    }

    pub fn remove(&mut self, id: i32) {
        let before = self.strikes.len();
        self.strikes.retain(|strike| strike.id != id);
        self.dirty |= self.strikes.len() != before;
    }

    pub fn advance(&mut self, seconds: f32) {
        self.pending = (self.pending + seconds.max(0.0)).min(TICK * 20.0);
        while self.pending >= TICK {
            self.pending -= TICK;
            self.tick();
        }
    }

    fn tick(&mut self) {
        self.was_lit = self.lit();
        self.lit = self.lit.saturating_sub(1);
        for index in 0..self.strikes.len() {
            let roll = (self.roll() >> 33) as u32 % 10;
            let seed = self.roll();
            let strike = &mut self.strikes[index];
            let Some(age) = strike.age else {
                strike.age = Some(0);
                self.lit = LIT_TICKS;
                continue;
            };
            let age = age + 1;
            strike.age = Some(age);
            let dark = age.saturating_sub(u32::from(LIT_TICKS) - 1);
            if dark > roll && strike.left > 0 {
                strike.left -= 1;
                strike.age = Some(0);
                strike.bolt.seed = seed;
                self.lit = LIT_TICKS;
                self.dirty = true;
            }
        }
        let before = self.strikes.len();
        self.strikes
            .retain(|strike| strike.age.is_none_or(|age| age < FORGOTTEN));
        self.dirty |= self.strikes.len() != before;
    }

    /// Whether a strike lights the world in this tick.
    pub fn lit(&self) -> bool {
        self.lit > 0
    }

    /// How far the flash has come up in the sky, 0 to 1, between two ticks.
    pub fn flash(&self) -> f32 {
        let [from, to] = [self.was_lit, self.lit()].map(|lit| f32::from(u8::from(lit)));
        from + (to - from) * (self.pending / TICK).clamp(0.0, 1.0)
    }

    /// The bolts to draw, when they changed since the last call.
    pub fn changed(&mut self) -> Option<&[Bolt]> {
        if !std::mem::take(&mut self.dirty) {
            return None;
        }
        self.bolts.clear();
        self.bolts
            .extend(self.strikes.iter().map(|strike| strike.bolt));
        Some(&self.bolts)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_strike_lights_two_ticks_and_fades_in_and_out_between_them() {
        let mut lightning = Lightning::default();
        lightning.strike(1, [0.0; 3]);
        assert_eq!(lightning.changed().map(<[Bolt]>::len), Some(1));
        assert!(!lightning.lit());
        lightning.strikes[0].left = 0;
        lightning.advance(TICK * 1.25);
        assert!(lightning.lit());
        assert!((lightning.flash() - 0.25).abs() < 1e-4);
        lightning.advance(TICK);
        assert!(lightning.lit());
        assert_eq!(lightning.flash(), 1.0);
        lightning.advance(TICK);
        assert!(!lightning.lit());
        assert!((lightning.flash() - 0.75).abs() < 1e-4);
        lightning.advance(TICK);
        assert_eq!(lightning.flash(), 0.0);
        assert!(lightning.changed().is_none(), "the bolt stands on");
        lightning.remove(1);
        assert_eq!(lightning.changed(), Some(&[][..]));
    }

    #[test]
    fn it_strikes_again_after_pauses_like_the_recorded_ones() {
        let (mut pauses, mut dark, mut count) = (0, 0, 0);
        let mut lightning = Lightning::default();
        for id in 0..2000 {
            lightning.strike(id, [0.0; 3]);
            let first = lightning.strikes[0].bolt.seed;
            let mut before = lightning.strikes[0].left;
            assert!((1..=3).contains(&before));
            let mut pause = 0;
            for _ in 0..60 {
                lightning.tick();
                let Some(strike) = lightning.strikes.first() else {
                    break;
                };
                if strike.left != before {
                    assert_ne!(strike.bolt.seed, first);
                    before = strike.left;
                    pauses += pause;
                    count += 1;
                    pause = 0;
                    dark = 0;
                } else if !lightning.lit() {
                    pause += 1;
                    dark += 1;
                }
            }
            lightning.remove(id);
        }
        assert!(dark > 0);
        let mean = f64::from(pauses) / f64::from(count);
        assert!((2.4..3.0).contains(&mean), "{mean}");
    }

    #[test]
    fn a_bolt_nobody_removes_goes_by_itself_and_their_number_is_limited() {
        let mut lightning = Lightning::default();
        for id in 0..500 {
            lightning.strike(id, [0.0; 3]);
        }
        assert_eq!(lightning.strikes.len(), MAX_BOLTS);
        for _ in 0..400 {
            lightning.tick();
        }
        assert!(lightning.strikes.is_empty());
        lightning.advance(f32::NAN);
        assert_eq!(lightning.flash(), 0.0);
    }
}
