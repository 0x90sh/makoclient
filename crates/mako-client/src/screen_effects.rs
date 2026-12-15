const PORTAL_ID: u16 = 90;
const PLAYER_WIDTH: f64 = 0.6;
const PLAYER_HEIGHT: f64 = 1.8;
const BOX_SHRINK: f64 = 0.001;
const PORTAL_GAIN: f32 = 0.0125;
const NAUSEA_GAIN: f32 = 0.006_666_667;
const FADE_OUT: f32 = 0.05;
const NAUSEA_MIN_TICKS: i32 = 60;
const VIGNETTE_FOLLOW: f32 = 0.01;
const VIGNETTE_HEIGHT: f64 = 0.66;
const PROBE_WIDTH: f64 = 0.8;
const PROBE_HEIGHT: f64 = 0.1;

pub const VIGNETTE_START: f32 = 1.0;
pub const NAUSEA_EFFECT: u8 = 9;

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct PortalTimer {
    time: f32,
    prev: f32,
}

impl PortalTimer {
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    pub fn tick(&mut self, in_portal: bool, nausea_ticks: Option<i32>) {
        self.prev = self.time;
        if in_portal {
            self.time = (self.time + PORTAL_GAIN).min(1.0);
        } else if nausea_ticks.is_some_and(|ticks| ticks > NAUSEA_MIN_TICKS) {
            self.time = (self.time + NAUSEA_GAIN).min(1.0);
        } else if self.time > 0.0 {
            self.time = (self.time - FADE_OUT).max(0.0);
        }
    }

    pub fn sample(&self, partial: f32) -> f32 {
        self.prev + (self.time - self.prev) * partial
    }
}

const SLEEP_FULL_TICKS: f32 = 100.0;
const SLEEP_END_TICKS: f32 = 110.0;

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct SleepTimer {
    time: f32,
    prev: f32,
}

impl SleepTimer {
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    pub fn tick(&mut self, sleeping: bool) {
        self.prev = self.time;
        if sleeping {
            let start = if self.time > SLEEP_FULL_TICKS {
                0.0
            } else {
                self.time
            };
            self.time = (start + 1.0).min(SLEEP_FULL_TICKS);
        } else if self.time > 0.0 && self.time < SLEEP_END_TICKS {
            self.time = self.time.max(SLEEP_FULL_TICKS) + 1.0;
        }
    }

    pub fn sample(&self, partial: f32) -> f32 {
        self.prev + (self.time - self.prev) * partial
    }
}

pub fn touches_portal([x, y, z]: [f64; 3], block_id: impl Fn(i32, i32, i32) -> u16) -> bool {
    let half = PLAYER_WIDTH / 2.0;
    let cells =
        |lo: f64, hi: f64| (lo + BOX_SHRINK).floor() as i32..=(hi - BOX_SHRINK).floor() as i32;
    for bx in cells(x - half, x + half) {
        for by in cells(y, y + PLAYER_HEIGHT) {
            for bz in cells(z - half, z + half) {
                if block_id(bx, by, bz) == PORTAL_ID {
                    return true;
                }
            }
        }
    }
    false
}

pub fn inside_block(
    [x, y, z]: [f64; 3],
    block_id: impl Fn(i32, i32, i32) -> u16,
    opaque: impl Fn(u16) -> bool,
) -> Option<[i32; 3]> {
    let mut found = None;
    for i in 0..8u32 {
        let offset = |bit: u32| f64::from(((i >> bit) % 2) as f32 - 0.5);
        let at = [
            (x + offset(0) * PLAYER_WIDTH * PROBE_WIDTH).floor() as i32,
            (y + offset(1) * PROBE_HEIGHT).floor() as i32,
            (z + offset(2) * PLAYER_WIDTH * PROBE_WIDTH).floor() as i32,
        ];
        if opaque(block_id(at[0], at[1], at[2])) {
            found = Some(at);
        }
    }
    found
}

pub fn vignette_target(brightness: f32) -> f32 {
    (1.0 - brightness).clamp(0.0, 1.0)
}

pub fn vignette_step(current: f32, brightness: f32) -> f32 {
    current + (vignette_target(brightness) - current) * VIGNETTE_FOLLOW
}

pub fn vignette_probe_y(feet_y: f64) -> f64 {
    feet_y + PLAYER_HEIGHT * VIGNETTE_HEIGHT
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_sleep_fade_fills_over_a_hundred_ticks_and_clears_in_ten_after_waking() {
        let mut timer = super::SleepTimer::default();
        for _ in 0..50 {
            timer.tick(true);
        }
        assert_eq!(timer.sample(1.0), 50.0);
        for _ in 0..80 {
            timer.tick(true);
        }
        assert_eq!(timer.sample(1.0), 100.0);
        for _ in 0..5 {
            timer.tick(false);
        }
        assert_eq!(timer.sample(1.0), 105.0);
        for _ in 0..20 {
            timer.tick(false);
        }
        assert_eq!(timer.sample(1.0), 110.0);
        timer.tick(true);
        assert_eq!(timer.sample(1.0), 1.0);
    }

    use super::*;

    #[test]
    fn standing_in_a_portal_charges_the_timer_to_one_and_leaving_drains_it() {
        let mut timer = PortalTimer::default();
        for _ in 0..40 {
            timer.tick(true, None);
        }
        assert!((timer.sample(1.0) - 0.5).abs() < 1e-4);
        for _ in 0..100 {
            timer.tick(true, None);
        }
        assert_eq!(timer.sample(1.0), 1.0);
        for _ in 0..10 {
            timer.tick(false, None);
        }
        assert!((timer.sample(1.0) - 0.5).abs() < 1e-4);
        for _ in 0..20 {
            timer.tick(false, None);
        }
        assert_eq!(timer.sample(1.0), 0.0);
    }

    #[test]
    fn the_timer_is_interpolated_between_ticks() {
        let mut timer = PortalTimer::default();
        timer.tick(true, None);
        assert!((timer.sample(0.5) - PORTAL_GAIN / 2.0).abs() < 1e-7);
        assert!((timer.sample(1.0) - PORTAL_GAIN).abs() < 1e-7);
        assert_eq!(timer.sample(0.0), 0.0);
    }

    #[test]
    fn nausea_charges_slowly_and_only_while_more_than_three_seconds_remain() {
        let mut timer = PortalTimer::default();
        timer.tick(false, Some(61));
        assert!((timer.sample(1.0) - NAUSEA_GAIN).abs() < 1e-7);
        let mut ending = PortalTimer::default();
        ending.tick(false, Some(60));
        assert_eq!(ending.sample(1.0), 0.0);
        for _ in 0..200 {
            timer.tick(false, Some(500));
        }
        assert_eq!(timer.sample(1.0), 1.0);
    }

    #[test]
    fn the_portal_wins_over_nausea() {
        let mut timer = PortalTimer::default();
        timer.tick(true, Some(500));
        assert!((timer.sample(1.0) - PORTAL_GAIN).abs() < 1e-7);
    }

    #[test]
    fn a_portal_cell_inside_the_body_box_counts_and_one_beside_it_does_not() {
        let portal_at =
            |cell: [i32; 3]| move |x, y, z| if [x, y, z] == cell { PORTAL_ID } else { 0 };
        assert!(touches_portal([0.5, 64.0, 0.5], portal_at([0, 65, 0])));
        assert!(touches_portal([0.5, 64.0, 0.5], portal_at([0, 64, 0])));
        assert!(!touches_portal([0.5, 64.0, 0.5], portal_at([0, 66, 0])));
        assert!(!touches_portal([0.5, 64.0, 0.5], portal_at([1, 64, 0])));
        assert!(touches_portal([0.95, 64.0, 0.5], portal_at([1, 64, 0])));
        assert!(!touches_portal([0.5, 64.0, 0.5], portal_at([0, 63, 0])));
    }

    #[test]
    fn the_block_overlay_needs_an_opaque_block_around_the_eye() {
        let stone = |x, y, z| if [x, y, z] == [0, 65, 0] { 1 } else { 0 };
        let opaque = |id| id == 1;
        assert_eq!(
            inside_block([0.5, 65.5, 0.5], stone, opaque),
            Some([0, 65, 0])
        );
        assert_eq!(inside_block([0.5, 66.5, 0.5], stone, opaque), None);
        assert_eq!(inside_block([2.5, 65.5, 0.5], stone, opaque), None);
        let glass = |_, _, _| 20;
        assert_eq!(inside_block([0.5, 65.5, 0.5], glass, opaque), None);
    }

    #[test]
    fn a_block_that_only_touches_the_probe_box_edge_is_found() {
        let stone = |x, y, z| if [x, y, z] == [1, 65, 0] { 1 } else { 0 };
        let opaque = |id| id == 1;
        assert_eq!(
            inside_block([0.85, 65.5, 0.5], stone, opaque),
            Some([1, 65, 0])
        );
        assert_eq!(inside_block([0.7, 65.5, 0.5], stone, opaque), None);
    }

    #[test]
    fn the_vignette_follows_darkness_a_hundredth_per_step() {
        assert_eq!(vignette_target(1.0), 0.0);
        assert_eq!(vignette_target(0.0), 1.0);
        assert_eq!(vignette_target(2.0), 0.0);
        let mut value = VIGNETTE_START;
        value = vignette_step(value, 1.0);
        assert!((value - 0.99).abs() < 1e-6);
        for _ in 0..2000 {
            value = vignette_step(value, 1.0);
        }
        assert!(value < 1e-6);
        for _ in 0..2000 {
            value = vignette_step(value, 0.0);
        }
        assert!(value > 0.999);
    }

    #[test]
    fn the_vignette_samples_the_light_near_the_head() {
        assert!((vignette_probe_y(64.0) - 65.188).abs() < 1e-9);
    }
}
