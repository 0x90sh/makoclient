use std::f64::consts::PI;
use std::sync::LazyLock;

static SIN_TABLE: LazyLock<Box<[f32; 65536]>> = LazyLock::new(|| {
    let mut table = Box::new([0.0f32; 65536]);
    for (i, slot) in table.iter_mut().enumerate() {
        *slot = (i as f64 * PI * 2.0 / 65536.0).sin() as f32;
    }
    table
});

// This is an oracle-fitted effective quantization scale, not a pinned exact
// internal constant. The yaw-45 use-item cursor in `slabs_merge` needs the
// cosine one table slot lower than the sine, and `audit_diagneg45_walk` matches
// all 100 walking ticks with this scale while 10430.378 diverges on the first
// walking tick. The same scale keeps the non-diagonal placement cursors intact.
const SIN_TABLE_SCALE: f32 = 10_430.379;

pub fn sin(value: f32) -> f32 {
    SIN_TABLE[((value * SIN_TABLE_SCALE) as i32 & 65535) as usize]
}

pub fn cos(value: f32) -> f32 {
    SIN_TABLE[((value * SIN_TABLE_SCALE + 16384.0f32) as i32 & 65535) as usize]
}

/// Table steps per radian in double precision.
const TABLE_PER_RADIAN: f64 = 65536.0 / (2.0 * PI);

/// The sine table lookup with the angle scaled in double precision, which rounds the index of
/// angles on a table step differently from [`sin`] (the Riptide launch direction).
pub fn sin_wide(value: f32) -> f32 {
    SIN_TABLE[((f64::from(value) * TABLE_PER_RADIAN) as i32 & 65535) as usize]
}

pub fn cos_wide(value: f32) -> f32 {
    SIN_TABLE[((f64::from(value) * TABLE_PER_RADIAN + 16384.0) as i32 & 65535) as usize]
}

const DEG_TO_RAD: f32 = std::f32::consts::PI / 180.0;

pub fn view_vector(yaw: f32, pitch: f32) -> [f64; 3] {
    let yaw_rad = -yaw * DEG_TO_RAD;
    let pitch_rad = pitch * DEG_TO_RAD;
    let cos_yaw = cos(yaw_rad);
    let sin_yaw = sin(yaw_rad);
    let cos_pitch = cos(pitch_rad);
    let sin_pitch = sin(pitch_rad);
    [
        f64::from(sin_yaw * cos_pitch),
        f64::from(-sin_pitch),
        f64::from(cos_yaw * cos_pitch),
    ]
}

pub fn floor_double(value: f64) -> i32 {
    let i = value as i32;
    if value < f64::from(i) {
        i.wrapping_sub(1)
    } else {
        i
    }
}

pub fn ceil_double(value: f64) -> i32 {
    let i = value as i32;
    if value > f64::from(i) {
        i.wrapping_add(1)
    } else {
        i
    }
}

pub fn sqrt_float(value: f32) -> f32 {
    f64::from(value).sqrt() as f32
}

pub fn wrap_degrees_f32(value: f32) -> f32 {
    let mut wrapped = value % 360.0f32;
    if wrapped >= 180.0f32 {
        wrapped -= 360.0f32;
    }
    if wrapped < -180.0f32 {
        wrapped += 360.0f32;
    }
    wrapped
}

pub fn lerp_f32(delta: f32, start: f32, end: f32) -> f32 {
    start + delta * (end - start)
}

pub fn lerp_f64(delta: f64, start: f64, end: f64) -> f64 {
    start + delta * (end - start)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sine_table_matches_vanilla_quadrants_and_wrap() {
        assert_eq!(sin(0.0), 0.0);
        assert_eq!(cos(0.0), 1.0);
        assert_eq!(SIN_TABLE[16384], 1.0);
        assert_eq!(SIN_TABLE[49152], -1.0);
        assert_eq!(sin(-1.0), SIN_TABLE[(-10430i32 & 65535) as usize]);
        assert!(sin(-1.0) < 0.0);
    }

    #[test]
    fn yaw_45_cosine_matches_the_oracle_fitted_quantization() {
        let yaw_rad = -45.0 * DEG_TO_RAD;
        assert_eq!(cos(yaw_rad), SIN_TABLE[8191]);
    }

    #[test]
    fn rounding_wrapping_and_lerp_match_java_order() {
        assert_eq!(floor_double(-0.5), -1);
        assert_eq!(floor_double(-1.0), -1);
        assert_eq!(floor_double(1.999), 1);
        assert_eq!(ceil_double(-0.5), 0);
        assert_eq!(ceil_double(1.001), 2);
        assert_eq!(ceil_double(1.0), 1);
        assert_eq!(sqrt_float(4.0), 2.0);
        assert_eq!(wrap_degrees_f32(180.0), -180.0);
        assert_eq!(wrap_degrees_f32(545.0), -175.0);
        assert_eq!(wrap_degrees_f32(-190.0), 170.0);
        assert_eq!(lerp_f32(0.25, 10.0, 14.0), 11.0);
        assert_eq!(lerp_f64(0.5, 2.0, 6.0), 4.0);
    }
}
