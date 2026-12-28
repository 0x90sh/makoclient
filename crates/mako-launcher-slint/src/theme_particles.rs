//! The particles of a `.makotheme` launcher section: a fixed pool of drifts built once when the theme is shown.
//! The window moves them from one 30 Hz timer (`ui/particles.slint`); nothing is allocated while it runs.

use anyhow::{Result, bail};
use mako_mods::{LauncherParticles, ParticleKind, ParticlePool};
use slint::winit_030::WinitWindowAccessor;
use slint::{Color, ComponentHandle, ModelRc, VecModel};

use crate::ui::{AppWindow, Drift, ParticleShape, PlayState, Theme, ThemeArt, ThemeParticles};

/// A theme's particles as plain data, built off the main thread.
#[derive(Debug, Clone, PartialEq)]
pub struct Particles {
    shape: ParticleShape,
    color: u32,
    speed: f32,
    drifts: Vec<Drift>,
}

fn shape(kind: ParticleKind) -> ParticleShape {
    match kind {
        ParticleKind::None => ParticleShape::None,
        ParticleKind::Petals => ParticleShape::Petals,
        ParticleKind::Snow => ParticleShape::Snow,
        ParticleKind::Stars => ParticleShape::Stars,
        ParticleKind::Lilies => ParticleShape::Lilies,
        ParticleKind::Bubbles => ParticleShape::Bubbles,
    }
}

/// The pool for a theme, or `None` for "no particles" (the same pool the game's title screen draws).
pub fn build(particles: &LauncherParticles) -> Option<Particles> {
    let pool = ParticlePool::build(particles)?;
    Some(Particles {
        shape: shape(pool.kind),
        color: pool.color,
        speed: pool.speed,
        drifts: pool
            .drifts
            .iter()
            .map(|drift| Drift {
                x: drift.x,
                y: drift.y,
                size: drift.size,
                seconds: drift.seconds,
                offset: drift.offset,
                sway: drift.sway,
            })
            .collect(),
    })
}

thread_local! {
    /// Once a second: particles and the animated scene sleep while the window is minimised, hidden or unused.
    static AWAKE: slint::Timer = slint::Timer::default();
}

pub fn watch_awake(app: &AppWindow) {
    AWAKE.with(|timer| {
        if timer.running() {
            return;
        }
        let weak = app.as_weak();
        timer.start(
            slint::TimerMode::Repeated,
            std::time::Duration::from_secs(1),
            move || {
                let Some(app) = weak.upgrade() else { return };
                let window = app.window();
                // Asleep while the window is hidden, minimised or not the one in use: a launcher beside the
                // Theme Studio or the game then costs nothing.
                let awake = window.is_visible()
                    && !window.is_minimized()
                    && (!crate::pages::awake::idle_pause()
                        || window
                            .with_winit_window(|winit| winit.has_focus())
                            .unwrap_or(true));
                let state = app.global::<PlayState>();
                if state.get_scene_awake() != awake {
                    state.set_scene_awake(awake);
                }
            },
        );
    });
}

/// Puts the pool on the window, or clears it. Main thread only.
pub fn apply(app: &AppWindow, particles: Option<Particles>) {
    watch_awake(app);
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

    #[test]
    fn a_pool_reaches_the_window_with_its_shape_and_colour() {
        let particles = build(&LauncherParticles {
            kind: ParticleKind::Bubbles,
            density: Some(12),
            color: Some(0x123456),
            speed: Some(2.0),
        })
        .unwrap();
        assert_eq!(particles.shape, ParticleShape::Bubbles);
        assert_eq!(particles.drifts.len(), 12);
        assert_eq!((particles.color, particles.speed), (0x123456, 2.0));
    }
}
