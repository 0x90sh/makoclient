use std::fmt::Write;

pub const FUSE_TICKS: i32 = 80;
const TICKS_PER_SECOND: i32 = 20;

pub fn fuse_left(age: f32) -> i32 {
    if !age.is_finite() {
        return 0;
    }
    (FUSE_TICKS - age.floor() as i32).max(0)
}

pub fn label(fuse_ticks: i32, out: &mut String) -> u32 {
    let ticks = fuse_ticks.max(0);
    out.clear();
    let _ = write!(
        out,
        "{}.{:02}",
        ticks / TICKS_PER_SECOND,
        ticks % TICKS_PER_SECOND * (100 / TICKS_PER_SECOND)
    );
    if ticks > 2 * TICKS_PER_SECOND {
        0x55ff55
    } else if ticks > TICKS_PER_SECOND {
        0xffff55
    } else {
        0xff5555
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_down_in_seconds_and_turns_red_near_the_end() {
        let mut text = String::new();
        assert_eq!(label(80, &mut text), 0x55ff55);
        assert_eq!(text, "4.00");
        assert_eq!(label(30, &mut text), 0xffff55);
        assert_eq!(text, "1.50");
        assert_eq!(label(10, &mut text), 0xff5555);
        assert_eq!(text, "0.50");
        assert_eq!(label(79, &mut text), 0x55ff55);
        assert_eq!(text, "3.95");
        label(-3, &mut text);
        assert_eq!(text, "0.00");
    }

    #[test]
    fn the_fuse_drops_one_tick_per_game_tick_and_holds_between_ticks() {
        assert_eq!(fuse_left(0.0), 80);
        assert_eq!(fuse_left(0.99), 80);
        assert_eq!(fuse_left(1.0), 79);
        assert_eq!(fuse_left(40.5), 40);
        assert_eq!(fuse_left(80.0), 0);
        assert_eq!(fuse_left(200.0), 0);
        assert_eq!(fuse_left(f32::NAN), 0);
        let mut text = String::new();
        let seconds: Vec<_> = (0..=80)
            .step_by(20)
            .map(|age| {
                label(fuse_left(age as f32 + 0.5), &mut text);
                text.clone()
            })
            .collect();
        assert_eq!(seconds, ["4.00", "3.00", "2.00", "1.00", "0.00"]);
    }
}
