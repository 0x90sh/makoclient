//! The particles of a launcher theme on the title screen: the same pool and the same motion as the launcher's
//! Play page (`mako_mods::ParticlePool`), drawn as soft generated shapes (`mako_render::Particle`). Each
//! particle is one turned quad in the UI batch; nothing is allocated.

use mako_mods::{Drift, ParticleKind, ParticlePool};
use mako_render::{Particle, Ui, rgba};

use std::f32::consts::TAU;

/// The launcher is drawn at about this window height; sizes grow with the title screen from there.
const REFERENCE_HEIGHT: f32 = 780.0;

/// Draws the pool over a `w` x `h` window at `clock` seconds. `alpha` is the title screen's own fade.
pub fn draw(ui: &mut Ui, pool: &ParticlePool, (w, h): (f32, f32), clock: f32, alpha: f32) {
    let scale = (h / REFERENCE_HEIGHT).clamp(0.6, 3.0);
    for drift in &pool.drifts {
        let u = drift.progress(clock, pool.speed);
        // Two numbers per particle that stay put: its own spin, shade and phase.
        let (a, b) = (
            fraction(drift.x * 7.31 + drift.y * 3.17),
            fraction(drift.seconds * 0.613),
        );
        let size = drift.size * scale;
        let sway = drift.sway * scale * ((u * 2.0 + drift.y) * TAU).sin();
        let x = drift.x * w + sway;
        // Falling ones start fully above the window and leave below it; rising ones the other way round.
        let travel = h + 4.0 * size;
        let fall_y = -2.0 * size + travel * u;
        let rise_y = h + 2.0 * size - travel * u;
        let fade = alpha * edge_fade(u);
        match pool.kind {
            ParticleKind::None => {}
            ParticleKind::Petals => {
                // A slow spin plus a tumble: the petal turns its face away and back as it falls.
                let spin =
                    a * TAU + (u * (1.0 + 2.0 * b) + a) * TAU * if b < 0.5 { 1.0 } else { -1.0 };
                let tumble = ((u * (2.0 + 2.0 * a) + b) * TAU).cos();
                let face = 0.35 + 0.65 * tumble.abs();
                let tilt = 0.35 * ((u * 2.0 + drift.y) * TAU).cos();
                let color = rgba(pool.color, (0.6 + 0.35 * b) * fade);
                ui.particle(
                    Particle::Petal,
                    (x, fall_y),
                    (size * 0.8 * face, size),
                    spin + tilt,
                    color,
                );
            }
            ParticleKind::Snow => {
                let color = rgba(pool.color, (0.55 + 0.4 * a) * fade);
                ui.particle(Particle::Dot, (x, fall_y), (size, size), 0.0, color);
            }
            ParticleKind::Stars => {
                // Stars stay where they are and twinkle (as in the launcher).
                let twinkle = 0.5 + 0.5 * ((u + drift.y) * TAU).sin();
                let s = size * 1.6 * (0.6 + 0.4 * twinkle);
                let color = rgba(pool.color, alpha * (0.15 + 0.85 * twinkle));
                let turn = 0.2 * ((u + a) * TAU).sin();
                ui.particle(
                    Particle::Sparkle,
                    (drift.x * w, drift.y * h),
                    (s, s),
                    turn,
                    color,
                );
            }
            ParticleKind::Lilies => {
                let turn = 0.25 * ((u * 1.5 + a) * TAU).sin();
                let color = rgba(pool.color, (0.6 + 0.3 * b) * fade);
                ui.particle(Particle::Lily, (x, rise_y), (size, size), turn, color);
            }
            ParticleKind::Bubbles => {
                // A slight wobble as they rise.
                let wobble = 1.0 + 0.06 * ((u * 9.0 + a) * TAU).sin();
                let color = rgba(pool.color, (0.6 + 0.3 * b) * fade);
                ui.particle(
                    Particle::Bubble,
                    (x, rise_y),
                    (size * wobble, size / wobble),
                    0.0,
                    color,
                );
            }
        }
    }
}

/// The particle enters at full strength from outside the window, so only a short fade at the loop's seam
/// (where it is off screen anyway) and a gentle fade over its last stretch.
fn edge_fade(u: f32) -> f32 {
    let fade = Drift::fade(u);
    if u < 0.1 { (u / 0.02).min(1.0) } else { fade }
}

fn fraction(v: f32) -> f32 {
    v - v.floor()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn particles_enter_at_full_strength_and_fade_out_at_the_end() {
        assert_eq!(edge_fade(0.0), 0.0);
        assert_eq!(edge_fade(0.05), 1.0);
        assert_eq!(edge_fade(0.5), 1.0);
        assert!(edge_fade(0.95) < 0.5);
    }

    #[test]
    fn every_kind_draws_one_quad_per_particle() {
        for kind in [
            ParticleKind::Petals,
            ParticleKind::Snow,
            ParticleKind::Stars,
            ParticleKind::Lilies,
            ParticleKind::Bubbles,
        ] {
            let pool = ParticlePool::build(&mako_mods::LauncherParticles {
                kind,
                density: Some(12),
                color: None,
                speed: None,
            })
            .unwrap();
            let mut ui = Ui::new();
            ui.begin(800, 450, 1.0);
            draw(&mut ui, &pool, (800.0, 450.0), 3.0, 1.0);
            assert!(ui.quad_count() <= 12, "{kind:?}");
            assert!(ui.quad_count() >= 6, "{kind:?}");
        }
    }
}
