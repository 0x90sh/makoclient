//! The particles of a launcher theme on the title screen: the same pool and the same motion as the launcher's
//! Play page (`mako_mods::ParticlePool`). Drawing only adds rectangles to the UI batch; nothing is allocated.

use mako_mods::{ParticleKind, ParticlePool};
use mako_render::{Ui, rgba};

use std::f32::consts::TAU;

/// The launcher is drawn at about this window height; sizes grow with the title screen from there.
const REFERENCE_HEIGHT: f32 = 780.0;

/// Draws the pool over a `w` x `h` window at `clock` seconds. `alpha` is the title screen's own fade.
pub fn draw(ui: &mut Ui, pool: &ParticlePool, (w, h): (f32, f32), clock: f32, alpha: f32) {
    let scale = (h / REFERENCE_HEIGHT).clamp(0.6, 3.0);
    for drift in &pool.drifts {
        let u = drift.progress(clock, pool.speed);
        let fade = alpha * mako_mods::Drift::fade(u);
        let size = drift.size * scale;
        let sway_x = drift.x * w + drift.sway * scale * ((u * 2.0 + drift.y) * TAU).sin();
        let fall_y = -size + (h + 2.0 * size) * u;
        let rise_y = h + size - (h + 2.0 * size) * u;
        match pool.kind {
            ParticleKind::None => {}
            ParticleKind::Snow => ui.rect(
                sway_x,
                fall_y,
                size,
                size,
                rgba(pool.color, 0.85 * fade),
                size / 2.0,
            ),
            ParticleKind::Petals => {
                let turn = ((u * 3.0 + drift.y) * TAU).cos().abs();
                let width = size * (0.25 + 0.75 * turn);
                ui.rect(
                    sway_x - width / 2.0,
                    fall_y,
                    width,
                    size * 1.4,
                    rgba(pool.color, 0.9 * fade),
                    width / 2.0,
                );
            }
            ParticleKind::Stars => {
                let twinkle = 0.5 + 0.5 * ((u + drift.y) * TAU).sin();
                let s = size * (0.7 + 0.3 * twinkle);
                let (cx, cy) = (drift.x * w, drift.y * h);
                let color = rgba(pool.color, alpha * (0.2 + 0.8 * twinkle));
                let arm = (s * 0.22).max(1.0);
                ui.rect(cx - s / 2.0, cy - arm / 2.0, s, arm, color, arm / 2.0);
                ui.rect(cx - arm / 2.0, cy - s / 2.0, arm, s, color, arm / 2.0);
            }
            ParticleKind::Lilies => {
                let (cx, top) = (sway_x, rise_y);
                let color = rgba(pool.color, 0.8 * fade);
                let petal = size * 0.34;
                ui.rect(cx - petal / 2.0, top, petal, size, color, petal / 2.0);
                let side = size * 0.28;
                ui.rect(
                    cx - size * 0.45,
                    top + size * 0.25,
                    side,
                    size * 0.75,
                    color,
                    side / 2.0,
                );
                ui.rect(
                    cx + size * 0.45 - side,
                    top + size * 0.25,
                    side,
                    size * 0.75,
                    color,
                    side / 2.0,
                );
            }
            ParticleKind::Bubbles => {
                ui.rect(
                    sway_x,
                    rise_y,
                    size,
                    size,
                    rgba(pool.color, 0.12 * fade),
                    size / 2.0,
                );
                ui.stroke(
                    sway_x,
                    rise_y,
                    size,
                    size,
                    rgba(pool.color, 0.55 * fade),
                    size / 2.0,
                    1.0,
                );
            }
        }
    }
}
