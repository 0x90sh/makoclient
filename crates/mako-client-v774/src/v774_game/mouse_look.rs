//! The mouse motion waiting to turn the view.
//!
//! A mouse reports up to 8000 times a second. The real client adds the reports up and turns the
//! player once a frame (`1.21.11-mouse-look`); a turn per report rounds yaw and pitch differently
//! and costs a lookup, a clamp and a boat check each time.

use mako_mods::FreeLook;

use crate::v774_controls::Controls;
use crate::v774_player::LocalPlayer;

/// What a frame needs from the game around the player.
pub trait Frame {
    /// The mouse is held and no screen wants it.
    fn held(&self) -> bool;
    fn first_person(&self) -> bool;
    fn view(&mut self) -> (&mut MouseLook, &Controls, &mut LocalPlayer, &mut FreeLook);
}

/// One frame of the player, in the order of the real client (`1.21.11-mouse-look*`): first the
/// ticks, which still have the look from before, then the turn by the motion since the last frame,
/// if the mouse is still held. The picture comes after this.
pub fn frame<G: Frame>(game: &mut G, ticks: impl FnOnce(&mut G)) {
    let before = game.view().2.ticks();
    ticks(game);
    let (held, first_person) = (game.held(), game.first_person());
    let (look, controls, player, free) = game.view();
    let ticked = player.ticks() != before;
    look.settle(held, ticked);
    // Through a spyglass the mouse turns an eighth as fast (Minecraft Wiki).
    let slow = if first_person && player.scoping() {
        0.125
    } else {
        1.0
    };
    look.turn(controls, slow, player, free);
}

#[derive(Debug, Default)]
pub struct MouseLook {
    moved: (f64, f64),
    /// The motion before the key of a screen.
    before_screen: (f64, f64),
    just_held: bool,
}

impl MouseLook {
    /// The mouse is held again. The real client only learns from the first report after that where
    /// the pointer is and does not turn by it (`close_inventory` in `1.21.11-mouse-look`).
    pub fn hold(&mut self) {
        self.clear();
        self.before_screen = (0.0, 0.0);
        self.just_held = true;
    }

    pub fn add(&mut self, dx: f64, dy: f64) {
        if std::mem::take(&mut self.just_held) {
            return;
        }
        self.moved.0 += dx;
        self.moved.1 += dy;
    }

    /// The key of a screen is pressed. Ours opens it at once and lets the mouse go. The real client
    /// opens it in the next tick, so the motion before the key still turns the view, unless that
    /// tick is in the same frame (`slow_inventory_0` and `_70` in `1.21.11-mouse-look-slow`).
    pub fn screen_key(&mut self) {
        self.before_screen = std::mem::take(&mut self.moved);
    }

    /// Leaves what may turn the view at the end of this frame.
    fn settle(&mut self, held: bool, ticked: bool) {
        let (dx, dy) = std::mem::take(&mut self.before_screen);
        if !held {
            self.clear();
        }
        if held || !ticked {
            self.moved.0 += dx;
            self.moved.1 += dy;
        }
    }

    /// The motion since the last call, none when it adds up to nothing.
    pub fn take(&mut self) -> Option<(f64, f64)> {
        let moved = std::mem::take(&mut self.moved);
        (moved != (0.0, 0.0)).then_some(moved)
    }

    /// Turns the player by the motion since the last call. `slow` is 1, or less through a spyglass.
    fn turn(
        &mut self,
        controls: &Controls,
        slow: f64,
        player: &mut LocalPlayer,
        free: &mut FreeLook,
    ) {
        let Some((dx, dy)) = self.take() else {
            return;
        };
        let (yaw, pitch) = controls.look(dx * slow, dy * slow);
        if yaw.is_finite() && pitch.is_finite() && !free.add_degrees(yaw, pitch) {
            player.turn(yaw, pitch);
        }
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
    fn motion_without_a_number_or_an_end_leaves_the_view_alone() {
        let controls = Controls::new(&GameOptions::default());
        let mut player = LocalPlayer::new();
        let mut look = MouseLook::default();
        look.add(10.0, 0.0);
        look.turn(&controls, 1.0, &mut player, &mut FreeLook::default());
        let before = (player.yaw(), player.pitch());
        assert!(before.0 > 1.0);
        for (dx, dy) in [(f64::NAN, 1.0), (1.0, f64::INFINITY), (1.0e300, 0.0)] {
            look.add(dx, dy);
            look.turn(&controls, 1.0, &mut player, &mut FreeLook::default());
            assert_eq!((player.yaw(), player.pitch()), before, "{dx} {dy}");
        }
        look.add(0.0, 1.0e6);
        look.turn(&controls, 1.0, &mut player, &mut FreeLook::default());
        assert_eq!((player.yaw(), player.pitch()), (before.0, 90.0));
    }

    #[test]
    fn the_first_report_after_the_mouse_is_held_does_not_turn() {
        let mut look = MouseLook::default();
        look.add(5.0, 5.0);
        look.hold();
        look.add(60.0, 6.0);
        assert_eq!(look.take(), None);
        look.add(60.0, 6.0);
        assert_eq!(look.take(), Some((60.0, 6.0)));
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
