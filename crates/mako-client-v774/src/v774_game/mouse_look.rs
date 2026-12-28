//! The mouse motion waiting to turn the view.
//!
//! A mouse reports up to 8000 times a second. The real client adds the reports up and turns the
//! player once a frame; a turn per report rounds yaw and pitch differently and costs a lookup,
//! a clamp and a boat check each time.

#[derive(Debug, Default)]
pub struct MouseLook {
    moved: (f64, f64),
}

impl MouseLook {
    pub fn add(&mut self, dx: f64, dy: f64) {
        self.moved.0 += dx;
        self.moved.1 += dy;
    }

    /// The motion since the last call, none when it adds up to nothing.
    pub fn take(&mut self) -> Option<(f64, f64)> {
        let moved = std::mem::take(&mut self.moved);
        (moved != (0.0, 0.0)).then_some(moved)
    }

    /// Forgets the motion, so that it does not turn the view later.
    pub fn clear(&mut self) {
        self.moved = (0.0, 0.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_options::GameOptions;
    use crate::v774_controls::Controls;
    use crate::v774_player::LocalPlayer;

    fn turned(moves: &[(f64, f64)]) -> (u32, u32) {
        let controls = Controls::new(&GameOptions::default());
        let mut player = LocalPlayer::new();
        for &(dx, dy) in moves {
            let (yaw, pitch) = controls.look(dx, dy);
            player.turn(yaw, pitch);
        }
        (player.yaw().to_bits(), player.pitch().to_bits())
    }

    #[test]
    fn many_small_moves_turn_the_player_once_by_their_sum() {
        let mut look = MouseLook::default();
        // An 8000 Hz mouse over one frame at 60 FPS, then half counts as Wayland reports them.
        for i in 0..133 {
            look.add(f64::from(i % 4), -1.0);
        }
        for _ in 0..133 {
            look.add(0.5, 0.25);
        }
        let sum = look.take().unwrap();
        assert_eq!(sum, (198.0 + 66.5, -133.0 + 33.25));
        assert_eq!(look.take(), None);
        // The reports of a fast flick turn the player as one move of their sum does, which is not
        // the number a turn per report ends at.
        let reports = vec![(1.0, 0.0); 1000];
        for &(dx, dy) in &reports {
            look.add(dx, dy);
        }
        let once = turned(&[(1000.0, 0.0)]);
        assert_eq!(turned(&[look.take().unwrap()]), once);
        assert_ne!(turned(&reports), once);
    }

    #[test]
    fn a_dropped_move_never_comes_back() {
        let mut look = MouseLook::default();
        look.add(500.0, 20.0);
        look.clear();
        assert_eq!(look.take(), None);
        look.add(3.0, 0.0);
        look.add(-3.0, 0.0);
        assert_eq!(look.take(), None);
        look.add(0.0, 2.0);
        assert_eq!(look.take(), Some((0.0, 2.0)));
    }
}
