//! The pool of drifting particles of a `.makotheme` launcher section. The launcher (Slint) and the game's title
//! screen both build the same pool from the same spec, so a theme looks alike in both. The pool is built once
//! when a theme is shown; moving it afterwards allocates nothing.

use crate::launcher_theme::{LauncherParticles, ParticleKind};

pub const DEFAULT_DENSITY: u16 = 30;
pub const DEFAULT_SPEED: f32 = 1.0;

/// One particle: where it starts (`x` and `y` as 0 to 1 of the area), its size in pixels, how many seconds one
/// fall or rise takes, when in that loop it starts, and how far it sways sideways in pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Drift {
    pub x: f32,
    pub y: f32,
    pub size: f32,
    pub seconds: f32,
    pub offset: f32,
    pub sway: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ParticlePool {
    pub kind: ParticleKind,
    pub color: u32,
    pub speed: f32,
    pub drifts: Vec<Drift>,
}

struct Style {
    color: u32,
    size: (f32, f32),
    seconds: (f32, f32),
    sway: (f32, f32),
}

fn style(kind: ParticleKind) -> Option<Style> {
    Some(match kind {
        ParticleKind::None => return None,
        ParticleKind::Petals => Style {
            color: 0xffc2d9,
            size: (9.0, 15.0),
            seconds: (9.0, 16.0),
            sway: (20.0, 50.0),
        },
        ParticleKind::Snow => Style {
            color: 0xffffff,
            size: (3.0, 7.0),
            seconds: (8.0, 14.0),
            sway: (8.0, 24.0),
        },
        ParticleKind::Stars => Style {
            color: 0xfff4c2,
            size: (4.0, 10.0),
            seconds: (3.0, 8.0),
            sway: (0.0, 0.0),
        },
        ParticleKind::Lilies => Style {
            color: 0xffe0ee,
            size: (16.0, 28.0),
            seconds: (22.0, 40.0),
            sway: (14.0, 30.0),
        },
        ParticleKind::Bubbles => Style {
            color: 0xcfeeff,
            size: (4.0, 10.0),
            seconds: (10.0, 16.0),
            sway: (4.0, 10.0),
        },
    })
}

/// A small xorshift: the same theme always gets the same pool.
struct Random(u32);

impl Random {
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        (self.0 >> 8) as f32 / (1u32 << 24) as f32
    }

    fn between(&mut self, (low, high): (f32, f32)) -> f32 {
        low + (high - low) * self.next()
    }
}

impl ParticlePool {
    /// The pool for a theme's particles, or `None` for "no particles".
    pub fn build(particles: &LauncherParticles) -> Option<Self> {
        let style = style(particles.kind)?;
        let count = particles.density.unwrap_or(DEFAULT_DENSITY);
        if count == 0 {
            return None;
        }
        let mut random =
            Random(0x9e37_79b9 ^ (particles.kind as u32 + 1).wrapping_mul(0x85eb_ca6b));
        let drifts = (0..count)
            .map(|_| {
                let seconds = random.between(style.seconds);
                Drift {
                    x: random.next(),
                    y: random.next(),
                    size: random.between(style.size),
                    seconds,
                    offset: random.next() * seconds,
                    sway: random.between(style.sway),
                }
            })
            .collect();
        Some(Self {
            kind: particles.kind,
            color: particles.color.unwrap_or(style.color),
            speed: particles.speed.unwrap_or(DEFAULT_SPEED),
            drifts,
        })
    }
}

impl Drift {
    /// How far through its loop the particle is, 0 to 1, at `seconds` of the clock and the pool's speed.
    pub fn progress(&self, clock: f32, speed: f32) -> f32 {
        ((clock * speed + self.offset) % self.seconds) / self.seconds
    }

    /// Fades in over the first tenth of the loop and out over the last 15 %.
    pub fn fade(progress: f32) -> f32 {
        if progress < 0.1 {
            10.0 * progress
        } else if progress < 0.85 {
            1.0
        } else {
            (1.0 - progress) / 0.15
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec(kind: ParticleKind, density: Option<u16>) -> LauncherParticles {
        LauncherParticles {
            kind,
            density,
            color: None,
            speed: None,
        }
    }

    #[test]
    fn no_particles_means_no_pool() {
        assert!(ParticlePool::build(&spec(ParticleKind::None, Some(50))).is_none());
        assert!(ParticlePool::build(&spec(ParticleKind::Snow, Some(0))).is_none());
    }

    #[test]
    fn the_pool_has_the_asked_size_and_stays_inside_the_style() {
        let pool = ParticlePool::build(&spec(ParticleKind::Petals, Some(80))).unwrap();
        assert_eq!(pool.drifts.len(), 80);
        for drift in &pool.drifts {
            assert!((9.0..=15.0).contains(&drift.size));
            assert!((0.0..1.0).contains(&drift.x));
            assert!((0.0..=drift.seconds).contains(&drift.offset));
        }
        let snow = ParticlePool::build(&spec(ParticleKind::Snow, None)).unwrap();
        assert_eq!(snow.drifts.len(), usize::from(DEFAULT_DENSITY));
    }

    #[test]
    fn the_theme_colour_and_speed_win_and_the_pool_is_repeatable() {
        let mut wanted = spec(ParticleKind::Stars, Some(5));
        wanted.color = Some(0x123456);
        wanted.speed = Some(2.0);
        let pool = ParticlePool::build(&wanted).unwrap();
        assert_eq!((pool.color, pool.speed), (0x123456, 2.0));
        assert_eq!(ParticlePool::build(&wanted), Some(pool));
    }

    #[test]
    fn progress_loops_and_the_fade_stays_in_range() {
        let drift = Drift {
            x: 0.0,
            y: 0.0,
            size: 5.0,
            seconds: 10.0,
            offset: 2.0,
            sway: 0.0,
        };
        assert!((drift.progress(0.0, 1.0) - 0.2).abs() < 1e-6);
        assert!((drift.progress(8.0, 1.0)).abs() < 1e-6);
        for step in 0..=100 {
            assert!((0.0..=1.0).contains(&Drift::fade(step as f32 / 100.0)));
        }
    }
}
