//! Something picked up, on its way to whoever took it: an item, an experience orb, an arrow.
//!
//! Measured on the real 1.21.11 client frame by frame (`pickup_*` in
//! `scenarios/1.21.11-dropped-items`, difftest `pickup_1211`): 0.12 of a tick in it has come
//! 0.0016 of the way, 1.10 ticks in 0.1344, 2.94 ticks in 0.9604. That is the square of the time.

/// How many ticks it flies.
const TICKS: u32 = 3;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pickup {
    from: [f64; 3],
    /// Where it flies to, at the last tick and at this one.
    to: [[f64; 3]; 2],
    /// The ticks since the first one, `None` before it.
    flown: Option<u32>,
}

impl Pickup {
    /// `to` is half way up to the eyes of the one who took it.
    pub fn new(from: [f64; 3], to: [f64; 3]) -> Self {
        Self {
            from,
            to: [to; 2],
            flown: None,
        }
    }

    pub fn from(&self) -> [f64; 3] {
        self.from
    }

    /// One client tick; `to` is where the target is after it. Says whether it still flies.
    pub fn tick(&mut self, to: [f64; 3]) -> bool {
        let flown = match self.flown {
            None => 0,
            Some(flown) => {
                self.to = [self.to[1], to];
                flown + 1
            }
        };
        self.flown = Some(flown);
        flown < TICKS
    }

    /// Where it is `partial` (0 to 1) of the way to the next tick.
    pub fn position(&self, partial: f32) -> [f64; 3] {
        let Some(flown) = self.flown else {
            return self.from;
        };
        let partial = f64::from(partial);
        let part = (f64::from(flown) + partial) / f64::from(TICKS);
        [0, 1, 2].map(|i| {
            let to = self.to[0][i] + (self.to[1][i] - self.to[0][i]) * partial;
            self.from[i] + (to - self.from[i]) * (part * part)
        })
    }
}
