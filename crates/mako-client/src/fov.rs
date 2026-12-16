use mako_physics::Player;

use crate::visual::Visual;

const EASE: f32 = 0.5;
const MIN_FACTOR: f32 = 0.1;
const MAX_FACTOR: f32 = 1.5;
const FLYING_FACTOR: f32 = 1.1;
const BOW_FULL_TICKS: f32 = 20.0;
const BOW_NARROWING: f32 = 0.15;
const WATER_FOV_RATIO: f32 = 60.0 / 70.0;
const DEATH_FOV_DIVISOR: f32 = 500.0;

pub const CUSTOM_MIN_DEGREES: f32 = 30.0;
pub const CUSTOM_MAX_DEGREES: f32 = 150.0;
const CUSTOM_DEFAULT_DEGREES: f32 = 90.0;
/// The widest vertical view the projection is asked for. Past 180 degrees
/// the perspective matrix turns inside out.
const MAX_VIEW_RADIANS: f32 = 170.0 * std::f32::consts::PI / 180.0;
const MIN_VIEW_RADIANS: f32 = 0.01;

/// The FOV changer's value in degrees, kept in its own range.
pub fn custom_degrees(degrees: f32) -> f32 {
    if degrees.is_finite() {
        degrees.clamp(CUSTOM_MIN_DEGREES, CUSTOM_MAX_DEGREES)
    } else {
        CUSTOM_DEFAULT_DEGREES
    }
}

/// The FOV before sprint, effect and zoom changes: the mod's when it is on,
/// else the Options value. Never touches `options.txt`.
pub fn base_radians(options: f32, custom_degrees_value: Option<f32>) -> f32 {
    custom_degrees_value.map_or(options, |d| custom_degrees(d).to_radians())
}

/// Keeps the final vertical FOV a valid projection angle.
pub fn clamp_view(radians: f32) -> f32 {
    if radians.is_finite() {
        radians.clamp(MIN_VIEW_RADIANS, MAX_VIEW_RADIANS)
    } else {
        CUSTOM_DEFAULT_DEGREES.to_radians()
    }
}

pub fn target(flying: bool, speed: f64, walk_speed: f32, bow_ticks: Option<i32>) -> f32 {
    let mut factor = 1.0f32;
    if flying {
        factor *= FLYING_FACTOR;
    }
    factor = (f64::from(factor) * ((speed / f64::from(walk_speed) + 1.0) / 2.0)) as f32;
    if walk_speed == 0.0 || !factor.is_finite() {
        factor = 1.0;
    }
    if let Some(ticks) = bow_ticks {
        let mut pull = ticks as f32 / BOW_FULL_TICKS;
        if pull > 1.0 {
            pull = 1.0;
        } else {
            pull *= pull;
        }
        factor *= 1.0 - pull * BOW_NARROWING;
    }
    factor
}

pub fn view_scale(in_water: bool, death_ticks: Option<f32>) -> f32 {
    let mut scale = 1.0;
    if let Some(ticks) = death_ticks {
        scale /= (1.0 - DEATH_FOV_DIVISOR / (ticks + DEATH_FOV_DIVISOR)) * 2.0 + 1.0;
    }
    if in_water {
        scale *= WATER_FOV_RATIO;
    }
    scale
}

pub fn player_target(player: &Player, bow_ticks: Option<i32>, visual: &Visual) -> f32 {
    target(
        player.abilities.flying,
        player
            .movement_speed
            .value_where(|uuid| !visual.suppresses_fov(uuid)),
        player.abilities.walk_speed,
        bow_ticks,
    )
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FovEase {
    previous: f32,
    current: f32,
}

impl Default for FovEase {
    fn default() -> Self {
        Self {
            previous: 1.0,
            current: 1.0,
        }
    }
}

impl FovEase {
    pub fn tick(&mut self, target: f32) {
        self.previous = self.current;
        self.current += (target - self.current) * EASE;
        self.current = self.current.clamp(MIN_FACTOR, MAX_FACTOR);
    }

    pub fn factor(&self, partial: f32) -> f32 {
        self.previous + (self.current - self.previous) * partial
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BASE_SPEED: f64 = 0.10000000149011612;
    const WALK: f32 = 0.1;

    #[test]
    fn custom_fov_replaces_the_options_value_and_is_clamped() {
        let options = 70.0_f32.to_radians();
        assert_eq!(base_radians(options, None), options);
        assert!((base_radians(options, Some(130.0)) - 130.0_f32.to_radians()).abs() < 1e-6);
        assert!((base_radians(options, Some(400.0)) - 150.0_f32.to_radians()).abs() < 1e-6);
        assert!((base_radians(options, Some(1.0)) - 30.0_f32.to_radians()).abs() < 1e-6);
        assert_eq!(custom_degrees(f32::INFINITY), 90.0);
    }

    #[test]
    fn the_final_view_fov_stays_a_valid_projection() {
        let wide = clamp_view(150.0_f32.to_radians() * MAX_FACTOR);
        assert!(wide <= 170.0_f32.to_radians() + 1e-6);
        assert!(clamp_view(f32::NAN).is_finite());
        assert!(clamp_view(-1.0) > 0.0);
        assert_eq!(clamp_view(1.0), 1.0);
        let proj = glam::Mat4::perspective_rh(wide, 16.0 / 9.0, 0.05, 1000.0);
        assert!(proj.to_cols_array().iter().all(|v| v.is_finite()));
    }

    #[test]
    fn walking_keeps_the_fov_and_sprinting_widens_it_by_fifteen_percent() {
        assert_eq!(target(false, BASE_SPEED, WALK, None), 1.0);
        let sprint = target(false, BASE_SPEED * 1.3, WALK, None);
        assert!((sprint - 1.15).abs() < 1e-6, "{sprint}");
        let flying = target(true, BASE_SPEED, WALK, None);
        assert!((flying - 1.1).abs() < 1e-6, "{flying}");
    }

    #[test]
    fn water_narrows_the_view_and_death_widens_the_divisor() {
        assert_eq!(view_scale(false, None), 1.0);
        assert!((view_scale(true, None) - 60.0 / 70.0).abs() < 1e-6);
        assert!((view_scale(false, Some(0.0)) - 1.0).abs() < 1e-6);
        let late = view_scale(false, Some(20.0));
        assert!(
            (late - 1.0 / (1.0 + 2.0 * 20.0 / 520.0)).abs() < 1e-6,
            "{late}"
        );
        assert!(view_scale(true, Some(20.0)) < late);
    }

    #[test]
    fn a_zero_walk_speed_falls_back_to_no_change() {
        assert_eq!(target(false, BASE_SPEED, 0.0, None), 1.0);
        assert_eq!(target(true, f64::NAN, WALK, None), 1.0);
    }

    #[test]
    fn drawing_a_bow_narrows_the_fov_up_to_fifteen_percent() {
        assert_eq!(target(false, BASE_SPEED, WALK, Some(0)), 1.0);
        let half = target(false, BASE_SPEED, WALK, Some(10));
        assert!((half - (1.0 - 0.25 * 0.15)).abs() < 1e-6, "{half}");
        let full = target(false, BASE_SPEED, WALK, Some(40));
        assert!((full - 0.85).abs() < 1e-6, "{full}");
    }

    #[test]
    fn the_factor_eases_half_way_each_tick_and_interpolates_between_ticks() {
        let mut ease = FovEase::default();
        ease.tick(1.15);
        assert!((ease.factor(1.0) - 1.075).abs() < 1e-6);
        assert!((ease.factor(0.5) - 1.0375).abs() < 1e-6);
        for _ in 0..40 {
            ease.tick(1.15);
        }
        assert!((ease.factor(0.0) - 1.15).abs() < 1e-5);
        for _ in 0..40 {
            ease.tick(5.0);
        }
        assert_eq!(ease.factor(1.0), MAX_FACTOR);
        for _ in 0..40 {
            ease.tick(0.0);
        }
        assert_eq!(ease.factor(1.0), MIN_FACTOR);
    }

    #[test]
    fn hiding_sprint_and_speed_effects_only_changes_the_fov() {
        use mako_physics::{Modifier, OP_MULTIPLY, Player, SPEED_POTION_UUID, SPRINT_UUID};

        let mut player = Player::new(0.5, 64.0, 0.5, 0.0, 0.0);
        player.movement_speed.apply(Modifier {
            uuid: SPRINT_UUID,
            amount: 0.3,
            operation: OP_MULTIPLY,
        });
        player.movement_speed.apply(Modifier {
            uuid: SPEED_POTION_UUID,
            amount: 0.4,
            operation: OP_MULTIPLY,
        });
        let speed = player.movement_speed.value();
        let vanilla = player_target(&player, None, &Visual::default());
        assert!(vanilla > 1.0);
        let sprint_off = Visual {
            no_sprint_fov: true,
            ..Visual::default()
        };
        let effects_off = Visual {
            no_effects_fov: true,
            ..Visual::default()
        };
        let both_off = Visual {
            no_sprint_fov: true,
            no_effects_fov: true,
            ..Visual::default()
        };
        assert!(player_target(&player, None, &sprint_off) < vanilla);
        assert!(player_target(&player, None, &effects_off) < vanilla);
        assert!((player_target(&player, None, &both_off) - 1.0).abs() < 1e-6);
        assert_eq!(player.movement_speed.value(), speed);
    }
}
