use std::time::{Duration, Instant};

pub const DEFAULT_DIAMETER: f64 = 6.0e7;
pub const DEFAULT_WARNING_TIME: i32 = 15;
pub const DEFAULT_WARNING_BLOCKS: i32 = 5;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BorderMotion {
    Stationary,
    Growing,
    Shrinking,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Transition {
    from: f64,
    to: f64,
    started: Instant,
    length: Duration,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Border {
    pub center_x: f64,
    pub center_z: f64,
    diameter: f64,
    transition: Option<Transition>,
    pub warning_time: i32,
    pub warning_blocks: i32,
}

impl Default for Border {
    fn default() -> Self {
        Self {
            center_x: 0.0,
            center_z: 0.0,
            diameter: DEFAULT_DIAMETER,
            transition: None,
            warning_time: DEFAULT_WARNING_TIME,
            warning_blocks: DEFAULT_WARNING_BLOCKS,
        }
    }
}

impl Border {
    pub fn set_size(&mut self, diameter: f64) {
        self.diameter = sane(diameter);
        self.transition = None;
    }

    pub fn lerp_size(&mut self, from: f64, to: f64, millis: i64, now: Instant) {
        let (from, to) = (sane(from), sane(to));
        if from == to || millis <= 0 {
            self.set_size(to);
            return;
        }
        self.diameter = from;
        self.transition = Some(Transition {
            from,
            to,
            started: now,
            length: Duration::from_millis(millis as u64),
        });
    }

    pub fn set_center(&mut self, x: f64, z: f64) {
        self.center_x = sane(x);
        self.center_z = sane(z);
    }

    pub fn diameter(&self, now: Instant) -> f64 {
        let Some(t) = self.transition else {
            return self.diameter;
        };
        let elapsed = now.saturating_duration_since(t.started);
        if elapsed >= t.length {
            return t.to;
        }
        let progress = elapsed.as_secs_f64() / t.length.as_secs_f64();
        t.from + (t.to - t.from) * progress
    }

    pub fn motion(&self, now: Instant) -> BorderMotion {
        match self.transition {
            Some(t) if now.saturating_duration_since(t.started) < t.length => {
                if t.to > t.from {
                    BorderMotion::Growing
                } else {
                    BorderMotion::Shrinking
                }
            }
            _ => BorderMotion::Stationary,
        }
    }

    pub fn millis_left(&self, now: Instant) -> Option<f64> {
        let t = self.transition?;
        let elapsed = now.saturating_duration_since(t.started);
        (elapsed < t.length).then(|| (t.length - elapsed).as_secs_f64() * 1000.0)
    }

    pub fn target_diameter(&self) -> f64 {
        self.transition.map_or(self.diameter, |t| t.to)
    }

    pub fn bounds(&self, now: Instant) -> [f64; 4] {
        let half = self.diameter(now) / 2.0;
        [
            self.center_x - half,
            self.center_z - half,
            self.center_x + half,
            self.center_z + half,
        ]
    }

    pub fn wall_bounds(&self, now: Instant) -> Option<[f64; 4]> {
        (self.diameter(now) < DEFAULT_DIAMETER).then(|| self.bounds(now))
    }

    pub fn closest_distance(&self, x: f64, z: f64, now: Instant) -> f64 {
        let [min_x, min_z, max_x, max_z] = self.bounds(now);
        (x - min_x).min(max_x - x).min(z - min_z).min(max_z - z)
    }

    pub fn warning_strength(&self, x: f64, z: f64, now: Instant) -> f32 {
        let distance = self.closest_distance(x, z, now);
        let speed_per_milli = match self.transition {
            Some(t) => (t.to - t.from).abs() / (t.length.as_secs_f64() * 1000.0),
            None => 0.0,
        };
        let remaining = (self.target_diameter() - self.diameter(now)).abs();
        let by_time = (speed_per_milli * f64::from(self.warning_time) * 1000.0).min(remaining);
        let reach = f64::from(self.warning_blocks).max(by_time);
        if distance < reach {
            (1.0 - distance / reach).clamp(0.0, 1.0) as f32
        } else {
            0.0
        }
    }
}

fn sane(value: f64) -> f64 {
    if value.is_finite() { value } else { 0.0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_lerp_moves_between_the_diameters() {
        let now = Instant::now();
        let mut border = Border::default();
        border.lerp_size(100.0, 50.0, 10_000, now);
        assert_eq!(border.diameter(now), 100.0);
        assert_eq!(border.diameter(now + Duration::from_secs(5)), 75.0);
        assert_eq!(border.diameter(now + Duration::from_secs(20)), 50.0);
        assert_eq!(border.motion(now), BorderMotion::Shrinking);
        assert_eq!(
            border.motion(now + Duration::from_secs(20)),
            BorderMotion::Stationary
        );
    }

    #[test]
    fn growing_and_instant_changes_are_told_apart() {
        let now = Instant::now();
        let mut border = Border::default();
        border.lerp_size(10.0, 20.0, 1000, now);
        assert_eq!(border.motion(now), BorderMotion::Growing);
        border.lerp_size(10.0, 20.0, 0, now);
        assert_eq!(border.motion(now), BorderMotion::Stationary);
        assert_eq!(border.diameter(now), 20.0);
        border.set_size(8.0);
        assert_eq!(border.diameter(now), 8.0);
    }

    #[test]
    fn the_wall_distance_follows_the_centre() {
        let now = Instant::now();
        let mut border = Border::default();
        border.set_center(100.0, -50.0);
        border.set_size(40.0);
        assert_eq!(border.bounds(now), [80.0, -70.0, 120.0, -30.0]);
        assert_eq!(border.closest_distance(100.0, -50.0, now), 20.0);
        assert_eq!(border.closest_distance(118.0, -50.0, now), 2.0);
        assert_eq!(border.closest_distance(130.0, -50.0, now), -10.0);
    }

    #[test]
    fn the_warning_fades_in_within_the_warning_distance() {
        let now = Instant::now();
        let mut border = Border::default();
        border.set_size(100.0);
        border.warning_blocks = 10;
        assert_eq!(border.warning_strength(0.0, 0.0, now), 0.0);
        assert_eq!(border.warning_strength(45.0, 0.0, now), 0.5);
        assert_eq!(border.warning_strength(50.0, 0.0, now), 1.0);
        assert_eq!(border.warning_strength(80.0, 0.0, now), 1.0);
    }

    #[test]
    fn a_shrinking_border_warns_by_time() {
        let now = Instant::now();
        let mut border = Border {
            warning_blocks: 5,
            warning_time: 10,
            ..Border::default()
        };
        border.lerp_size(1000.0, 800.0, 100_000, now);
        assert!(border.warning_strength(490.0, 0.0, now) > 0.0);
        assert_eq!(border.warning_strength(0.0, 0.0, now), 0.0);
        let mut still = border;
        still.set_size(1000.0);
        assert_eq!(still.warning_strength(490.0, 0.0, now), 0.0);
    }

    #[test]
    fn non_finite_values_are_replaced() {
        let mut border = Border::default();
        border.set_size(f64::NAN);
        border.set_center(f64::INFINITY, 1.0);
        assert_eq!(border.diameter(Instant::now()), 0.0);
        assert_eq!(border.center_x, 0.0);
    }
}
