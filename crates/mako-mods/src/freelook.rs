#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct FreeLook {
    view: Option<(f32, f32)>,
}

impl FreeLook {
    pub fn begin(&mut self, yaw: f32, pitch: f32) {
        if self.view.is_none() {
            self.view = Some((yaw, pitch));
        }
    }

    pub fn end(&mut self) {
        self.view = None;
    }

    pub fn is_active(&self) -> bool {
        self.view.is_some()
    }

    pub fn angles(&self) -> Option<(f32, f32)> {
        self.view
    }

    pub fn add_degrees(&mut self, yaw_delta: f32, pitch_delta: f32) -> bool {
        let Some((yaw, pitch)) = &mut self.view else {
            return false;
        };
        *yaw += yaw_delta;
        *pitch = (*pitch + pitch_delta).clamp(-90.0, 90.0);
        true
    }

    pub fn turn(&mut self, delta_x: f64, delta_y: f64, sensitivity: f32) -> bool {
        let Some((yaw, pitch)) = &mut self.view else {
            return false;
        };
        let f = sensitivity * 0.6f32 + 0.2f32;
        let scale = f * f * f * 8.0f32;
        *yaw = (f64::from(*yaw) + f64::from(delta_x as f32 * scale) * 0.15) as f32;
        *pitch = ((f64::from(*pitch) - f64::from(delta_y as f32 * scale) * 0.15) as f32)
            .clamp(-90.0, 90.0);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_turns_while_active() {
        let mut look = FreeLook::default();
        assert!(!look.turn(10.0, 10.0, 0.5));
        assert_eq!(look.angles(), None);
        look.begin(30.0, 10.0);
        look.begin(99.0, 99.0);
        assert!(look.turn(100.0, -2000.0, 0.5));
        let (yaw, pitch) = look.angles().unwrap_or_default();
        assert!(yaw > 30.0);
        assert_eq!(pitch, 90.0);
        look.end();
        assert!(!look.is_active());
    }

    #[test]
    fn turns_like_the_player() {
        let mut look = FreeLook::default();
        look.begin(12.5, -4.0);
        let mut player = (12.5f32, -4.0f32);
        for (dx, dy) in [(3.0, 1.0), (-17.0, 4.0), (0.5, -9.0)] {
            look.turn(dx, dy, 0.5);
            let f = 0.5f32 * 0.6 + 0.2;
            let s = f * f * f * 8.0;
            player.0 = (f64::from(player.0) + f64::from(dx as f32 * s) * 0.15) as f32;
            player.1 =
                ((f64::from(player.1) - f64::from(dy as f32 * s) * 0.15) as f32).clamp(-90.0, 90.0);
        }
        assert_eq!(look.angles(), Some(player));
    }
}
