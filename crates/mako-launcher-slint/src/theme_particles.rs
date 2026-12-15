//! The particles of a `.makotheme` launcher section: a fixed pool of drifts built once when the theme is shown.
//! The window moves them from one 30 Hz timer (`ui/particles.slint`); nothing is allocated while it runs.

use anyhow::{Result, bail};
use mako_mods::{LauncherParticles, ParticleKind};
use slint::{Color, ComponentHandle, ModelRc, VecModel};

use crate::ui::{AppWindow, Drift, ParticleShape, Theme, ThemeArt, ThemeParticles};

const DEFAULT_DENSITY: u16 = 30;
const DEFAULT_SPEED: f32 = 1.0;

/// A theme's particles as plain data, built off the main thread.
#[derive(Debug, Clone, PartialEq)]
pub struct Particles {
    shape: ParticleShape,
    color: u32,
    speed: f32,
    drifts: Vec<Drift>,
}

struct Style {
    shape: ParticleShape,
    color: u32,
    size: (f32, f32),
    seconds: (f32, f32),
    sway: (f32, f32),
}

fn style(kind: ParticleKind) -> Option<Style> {
    Some(match kind {
        ParticleKind::None => return None,
        ParticleKind::Petals => Style {
            shape: ParticleShape::Petals,
            color: 0xffc2d9,
            size: (9.0, 15.0),
            seconds: (9.0, 16.0),
            sway: (20.0, 50.0),
        },
        ParticleKind::Snow => Style {
            shape: ParticleShape::Snow,
            color: 0xffffff,
            size: (3.0, 7.0),
            seconds: (8.0, 14.0),
            sway: (8.0, 24.0),
        },
        ParticleKind::Stars => Style {
            shape: ParticleShape::Stars,
            color: 0xfff4c2,
            size: (4.0, 10.0),
            seconds: (3.0, 8.0),
            sway: (0.0, 0.0),
        },
        ParticleKind::Lilies => Style {
            shape: ParticleShape::Lilies,
            color: 0xffe0ee,
            size: (16.0, 28.0),
            seconds: (22.0, 40.0),
            sway: (14.0, 30.0),
        },
        ParticleKind::Bubbles => Style {
            shape: ParticleShape::Bubbles,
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

/// The pool for a theme, or `None` for "no particles".
pub fn build(particles: &LauncherParticles) -> Option<Particles> {
    let style = style(particles.kind)?;
    let count = particles.density.unwrap_or(DEFAULT_DENSITY);
    if count == 0 {
        return None;
    }
    let mut random = Random(0x9e37_79b9 ^ (particles.kind as u32 + 1).wrapping_mul(0x85eb_ca6b));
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
    Some(Particles {
        shape: style.shape,
        color: particles.color.unwrap_or(style.color),
        speed: particles.speed.unwrap_or(DEFAULT_SPEED),
        drifts,
    })
}

/// Puts the pool on the window, or clears it. Main thread only.
pub fn apply(app: &AppWindow, particles: Option<Particles>) {
    let global = app.global::<ThemeParticles>();
    match particles {
        Some(particles) => {
            let rgb = particles.color;
            global.set_color(Color::from_rgb_u8(
                (rgb >> 16) as u8,
                (rgb >> 8) as u8,
                rgb as u8,
            ));
            global.set_speed(particles.speed);
            global.set_drifts(ModelRc::new(VecModel::from(particles.drifts)));
            global.set_shape(particles.shape);
        }
        None => {
            global.set_shape(ParticleShape::None);
            global.set_drifts(ModelRc::default());
        }
    }
}

/// A themed Play page for `--screenshot --page play --state themed-<kind>`: a plain gradient background and
/// the particles of that kind. `themed-video` is a video theme, which the launcher shows as plain colours.
pub fn fixture(app: &AppWindow, name: &str) -> Result<()> {
    let kind = match name {
        "themed-petals" => ParticleKind::Petals,
        "themed-snow" => ParticleKind::Snow,
        "themed-stars" => ParticleKind::Stars,
        "themed-lilies" => ParticleKind::Lilies,
        "themed-bubbles" => ParticleKind::Bubbles,
        "themed-video" => ParticleKind::None,
        other => bail!(
            "unknown themed state {other}, use one of themed-petals, themed-snow, themed-stars, themed-lilies, themed-bubbles, themed-video"
        ),
    };
    let theme = app.global::<Theme>();
    theme.set_gradient_from(Color::from_rgb_u8(0x2a, 0x12, 0x2c));
    theme.set_gradient_to(Color::from_rgb_u8(0x0b, 0x10, 0x2a));
    theme.set_gradient_angle(160.0);
    theme.set_has_gradient(true);
    let art = app.global::<ThemeArt>();
    art.set_plain_background(true);
    art.set_has_video(name == "themed-video");
    apply(
        app,
        build(&LauncherParticles {
            kind,
            density: Some(60),
            color: None,
            speed: None,
        }),
    );
    Ok(())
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
        assert!(build(&spec(ParticleKind::None, Some(50))).is_none());
    }

    #[test]
    fn the_pool_has_the_asked_size_and_stays_inside_the_style() {
        let particles = build(&spec(ParticleKind::Petals, Some(80))).unwrap();
        assert_eq!(particles.drifts.len(), 80);
        assert_eq!(particles.shape, ParticleShape::Petals);
        for drift in &particles.drifts {
            assert!((9.0..=15.0).contains(&drift.size));
            assert!((0.0..1.0).contains(&drift.x));
            assert!((0.0..=drift.seconds).contains(&drift.offset));
        }
        assert_eq!(
            build(&spec(ParticleKind::Snow, None)).unwrap().drifts.len(),
            usize::from(DEFAULT_DENSITY)
        );
    }

    #[test]
    fn the_theme_colour_and_speed_win_and_the_pool_is_repeatable() {
        let mut wanted = spec(ParticleKind::Stars, Some(5));
        wanted.color = Some(0x123456);
        wanted.speed = Some(2.0);
        let particles = build(&wanted).unwrap();
        assert_eq!((particles.color, particles.speed), (0x123456, 2.0));
        assert_eq!(build(&wanted), Some(particles));
    }
}
