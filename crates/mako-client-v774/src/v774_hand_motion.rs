//! Hand motion of the 1.21.11 first person view: the equip dip and raise of
//! both hands and the sway of the hand behind the view angles. Ticked with
//! the player, sampled per frame.
//!
//! Numbers are checked against per-tick values recorded from the real client
//! (`crates/mako-difftest/scenarios/1.21.11-hand`).

use mako_protocol::v774::slot::{DataComponent, Slot};

use crate::hand::{SwapStyle, ease};

/// How far a lagging view angle moves towards the view angle each tick.
const SWAY_FOLLOW: f32 = 0.5;
/// The most a hand height changes in one tick.
const HEIGHT_STEP: f32 = 0.4;
/// Below this height the visible item becomes the held one.
const SWAP_BELOW: f32 = 0.1;
/// The attack speed of a bare hand or an item without an attack speed.
const BARE_ATTACK_SPEED: f32 = 4.0;

/// Whether two stacks are the same item for the hand: same type, same count
/// and the same components apart from the durability damage.
pub fn same_for_hand(a: &Slot, b: &Slot) -> bool {
    if a.is_empty() || b.is_empty() {
        return a.is_empty() && b.is_empty();
    }
    let kept = |c: &&DataComponent| !matches!(c, DataComponent::Damage(_));
    a.item_id == b.item_id
        && a.count == b.count
        && a.removed == b.removed
        && a.added.iter().filter(kept).eq(b.added.iter().filter(kept))
}

#[derive(Debug, Clone, Default, PartialEq)]
struct Side {
    visible: Slot,
    last: f32,
    now: f32,
}

impl Side {
    /// One tick towards `target` (the height the held item allows). `shrink`
    /// lets a smaller stack of the same item replace the visible one without
    /// a dip: the real client shortens the very stack it is holding.
    fn follow(&mut self, held: &Slot, target: f32, shrink: bool, step: f32) {
        self.last = self.now;
        let exact = same_for_hand(&self.visible, held) || (shrink && self.shrunk_to(held));
        let target = if exact { target } else { 0.0 };
        self.now += (target - self.now).clamp(-step, step);
        self.settle(held, exact);
    }

    /// `held` is the visible stack with fewer items, or nothing left of it.
    fn shrunk_to(&self, held: &Slot) -> bool {
        if self.visible.is_empty() {
            return false;
        }
        if held.is_empty() {
            return true;
        }
        let kept = |c: &&DataComponent| !matches!(c, DataComponent::Damage(_));
        held.item_id == self.visible.item_id
            && held.count < self.visible.count
            && held.removed == self.visible.removed
            && held
                .added
                .iter()
                .filter(kept)
                .eq(self.visible.added.iter().filter(kept))
    }

    fn lower(&mut self, held: &Slot, step: f32) {
        self.last = self.now;
        self.now = (self.now - step).clamp(0.0, 1.0);
        self.settle(held, false);
    }

    fn settle(&mut self, held: &Slot, adopt: bool) {
        if (adopt || self.now < SWAP_BELOW) && self.visible != *held {
            self.visible.clone_from(held);
        }
    }

    fn lowered(&self, partial: f32) -> f32 {
        1.0 - (self.last + (self.now - self.last) * partial)
    }
}

/// What a tick tells the hands.
pub struct HandTick<'a> {
    /// The view angles in degrees.
    pub yaw: f32,
    pub pitch: f32,
    pub main: &'a Slot,
    pub off: &'a Slot,
    /// The attack speed attribute of the player.
    pub attack_speed: f32,
    /// Paddling a boat: both hands are busy.
    pub hands_busy: bool,
    /// How many attacks and misses the player has made so far.
    pub attacks: u32,
    /// The selected hotbar slot.
    pub selected: i16,
    /// The main hand holds a spear, which a stab does not lower (`first_netherite`). When it is taken
    /// into the hand it comes up as slowly as any weapon (`1.21.11-spear-hand`).
    pub stabs: bool,
}

/// The hand for one frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HandFrame<'a> {
    /// How far the hand is lowered, 0 (raised) to 1.
    pub lowered: f32,
    /// View angle minus lagging angle in degrees: pitch, yaw.
    pub sway: [f32; 2],
    /// The item that is drawn.
    pub visible: &'a Slot,
}

/// Ticks a use or placement may shorten the held stack without a dip.
const SHRINK_TICKS: u32 = 20;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct HandMotion {
    angles: Option<([f32; 2], [f32; 2])>,
    main: Side,
    off: Side,
    /// Ticks since the main hand item type changed or the player attacked.
    since: u32,
    type_item: i32,
    attacks: u32,
    selected: i16,
    shrink: u32,
    /// The boat keys of the tick before: the real client sets its busy flag
    /// after the hand has moved (`boat_paddle` trace).
    busy_before: bool,
    /// The Smooth Item Swap mod.
    swap: Option<SwapStyle>,
}

impl HandMotion {
    pub fn tick(&mut self, tick: HandTick<'_>) {
        let now = [tick.pitch, tick.yaw];
        let (previous, lag) = self.angles.get_or_insert((now, now));
        *previous = *lag;
        for i in 0..2 {
            lag[i] += (now[i] - lag[i]) * SWAY_FOLLOW;
        }
        // An attack restarts the charge before this tick's step (`sword_charge`).
        if tick.attacks != self.attacks {
            self.attacks = tick.attacks;
            if !tick.stabs {
                self.since = 0;
            }
        }
        self.since = self.since.saturating_add(1);
        self.shrink = self.shrink.saturating_sub(1);
        if tick.selected != self.selected {
            self.selected = tick.selected;
            self.shrink = 0;
        }
        // A new item type restarts the charge after this tick's step
        // (`equip_swap`, `throw_last` traces).
        let item = if tick.main.is_empty() {
            0
        } else {
            tick.main.item_id
        };
        let changed = item != std::mem::replace(&mut self.type_item, item);
        let busy = std::mem::replace(&mut self.busy_before, tick.hands_busy);
        let step = HEIGHT_STEP * self.swap.map_or(1.0, |swap| swap.speed);
        if busy {
            self.main.lower(tick.main, step);
            self.off.lower(tick.off, step);
            if changed {
                self.since = 0;
            }
            return;
        }
        let speed = if tick.attack_speed > 0.0 {
            tick.attack_speed
        } else {
            BARE_ATTACK_SPEED
        };
        let ratio = (self.since as f32 / (20.0 / speed)).clamp(0.0, 1.0);
        let shrink = self.shrink > 0;
        self.main
            .follow(tick.main, ratio * ratio * ratio, shrink, step);
        self.off.follow(tick.off, 1.0, shrink, step);
        if changed {
            self.since = 0;
        }
    }

    /// After a Respawn, and as long as the loading screen is up, the player's charge does not grow
    /// and nothing counts as held, while the hands themselves go on from where they were
    /// (`01_toggled_sneak` and `06_shield_key` in `1.21.11-held-keys-dimension`).
    pub fn new_player(&mut self) {
        self.since = 0;
        self.type_item = 0;
    }

    pub fn set_swap(&mut self, swap: Option<SwapStyle>) {
        self.swap = swap;
    }

    fn drawn(&self, lowered: f32) -> f32 {
        self.swap.map_or(lowered, |swap| ease(lowered) * swap.depth)
    }

    /// A used item raises again from the bottom.
    pub fn used(&mut self, offhand: bool) {
        let side = if offhand {
            &mut self.off
        } else {
            &mut self.main
        };
        side.last = 0.0;
        side.now = 0.0;
    }

    /// The last one of a stack was put into the world: the hand is empty at once and does not rise again
    /// (`hand_fill_snow`).
    pub fn emptied(&mut self, offhand: bool) {
        let side = if offhand {
            &mut self.off
        } else {
            &mut self.main
        };
        side.visible = Slot::empty();
    }

    /// The held stack changed without a new one from the server: the hand shows it without a dip
    /// (`bundle_hold`).
    pub fn changed(&mut self, offhand: bool, before: &Slot, now: &Slot) {
        let side = if offhand {
            &mut self.off
        } else {
            &mut self.main
        };
        if side.visible == *before {
            side.visible.clone_from(now);
        }
    }

    /// A use click may be about to shorten the held stack.
    pub fn allow_shrink(&mut self) {
        self.shrink = SHRINK_TICKS;
    }

    /// After this click only the server shortens the stack, so the hand goes down with its answer: an empty
    /// map, an eye that goes into a frame, a stack that is put on a mob (`1.21.11-use-map-eye`,
    /// `1.21.11-wear-use`), and a bundle in use, which loses what it holds and never itself
    /// (`bundle_taken` and `bundle_switch`).
    pub fn left_to_server(&mut self) {
        self.shrink = 0;
    }

    /// The main hand for a frame; `partial` is the share of the tick that
    /// has passed and `yaw` and `pitch` the view angles now.
    pub fn main_frame(&self, partial: f32, yaw: f32, pitch: f32) -> HandFrame<'_> {
        let sway = self.angles.map_or([0.0; 2], |(previous, lag)| {
            let lagging = |i: usize| previous[i] + (lag[i] - previous[i]) * partial;
            [pitch - lagging(0), yaw - lagging(1)]
        });
        HandFrame {
            lowered: self.drawn(self.main.lowered(partial)),
            sway,
            visible: &self.main.visible,
        }
    }

    /// The off hand for a frame: how far it is lowered and the item that is drawn.
    pub fn off_frame(&self, partial: f32) -> HandFrame<'_> {
        HandFrame {
            lowered: self.drawn(self.off.lowered(partial)),
            sway: [0.0; 2],
            visible: &self.off.visible,
        }
    }

    /// The off hand height as raised share, for traces.
    pub fn off_height(&self, partial: f32) -> f32 {
        1.0 - self.off.lowered(partial)
    }

    /// The raw heights `[main last, main now, off last, off now]`.
    pub fn heights(&self) -> [f32; 4] {
        [self.main.last, self.main.now, self.off.last, self.off.now]
    }

    /// The lagging angles `[pitch before, pitch, yaw before, yaw]`.
    pub fn lag(&self) -> [f32; 4] {
        self.angles
            .map_or([0.0; 4], |(p, l)| [p[0], l[0], p[1], l[1]])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stack(item_id: i32, count: i32) -> Slot {
        Slot {
            count,
            item_id,
            added: Vec::new(),
            removed: Vec::new(),
        }
    }

    fn tick(m: &mut HandMotion, main: &Slot, off: &Slot, speed: f32, busy: bool) {
        m.tick(HandTick {
            yaw: 0.0,
            pitch: 0.0,
            main,
            off,
            attack_speed: speed,
            hands_busy: busy,
            attacks: 0,
            selected: 0,
            stabs: false,
        });
    }

    fn settled(speed: f32, main: &Slot) -> HandMotion {
        let mut m = HandMotion::default();
        for _ in 0..40 {
            tick(&mut m, main, &Slot::empty(), speed, false);
        }
        m
    }

    #[test]
    fn a_fresh_hand_rises_to_the_top() {
        let mut m = HandMotion::default();
        let none = Slot::empty();
        tick(&mut m, &none, &none, 4.0, false);
        // The off hand rises 0.4 a tick, the main hand towards its cooldown cubed.
        assert!((m.heights()[3] - 0.4).abs() < 1e-6);
        assert!((m.heights()[1] - 0.008).abs() < 1e-6);
        for _ in 0..10 {
            tick(&mut m, &none, &none, 4.0, false);
        }
        assert_eq!(m.heights()[1], 1.0);
        assert_eq!(m.off_height(1.0), 1.0);
    }

    #[test]
    fn changing_the_item_dips_then_raises() {
        let sword = stack(5, 1);
        let mut m = settled(1.6, &sword);
        assert_eq!(m.heights()[1], 1.0);
        let stone = stack(7, 1);
        let mut seen = Vec::new();
        for _ in 0..4 {
            tick(&mut m, &stone, &Slot::empty(), 4.0, false);
            seen.push(m.heights()[1]);
            // The old item stays drawn until the hand is nearly down.
        }
        assert!((seen[0] - 0.6).abs() < 1e-6);
        assert!((seen[1] - 0.2).abs() < 1e-6);
        assert_eq!(seen[2], 0.0);
        assert_eq!(m.main_frame(1.0, 0.0, 0.0).visible.item_id, 7);
    }

    #[test]
    fn the_old_item_is_drawn_while_it_goes_down() {
        let mut m = settled(4.0, &stack(5, 1));
        tick(&mut m, &stack(7, 1), &Slot::empty(), 4.0, false);
        assert_eq!(m.main_frame(1.0, 0.0, 0.0).visible.item_id, 5);
        tick(&mut m, &stack(7, 1), &Slot::empty(), 4.0, false);
        assert_eq!(m.main_frame(1.0, 0.0, 0.0).visible.item_id, 5);
        tick(&mut m, &stack(7, 1), &Slot::empty(), 4.0, false);
        assert_eq!(m.main_frame(1.0, 0.0, 0.0).visible.item_id, 7);
    }

    #[test]
    fn a_slow_weapon_rises_with_the_cube_of_its_cooldown() {
        let mut m = settled(4.0, &Slot::empty());
        let sword = stack(5, 1);
        let mut heights = Vec::new();
        for _ in 0..16 {
            tick(&mut m, &sword, &Slot::empty(), 1.6, false);
            heights.push(m.heights()[1]);
        }
        // Down first, then up by at most 0.4 a tick towards ratio cubed.
        assert_eq!(heights[2], 0.0);
        let delay = 20.0 / 1.6;
        let last = heights[15];
        assert!(16.0 / delay > 1.0 && (last - 1.0).abs() < 1e-6);
        for (i, h) in heights.iter().enumerate().skip(3) {
            let r = (i as f32 / delay).clamp(0.0, 1.0);
            assert!(*h <= r * r * r + 1e-6, "tick {i}: {h}");
        }
    }

    #[test]
    fn durability_loss_does_not_dip_but_a_new_name_does() {
        let mut worn = stack(5, 1);
        worn.added.push(DataComponent::Damage(10));
        let mut m = settled(4.0, &worn);
        let mut more = stack(5, 1);
        more.added.push(DataComponent::Damage(11));
        tick(&mut m, &more, &Slot::empty(), 4.0, false);
        assert_eq!(m.heights()[1], 1.0);
        let mut named = more.clone();
        named.added.push(DataComponent::Rarity(2));
        tick(&mut m, &named, &Slot::empty(), 4.0, false);
        assert!((m.heights()[1] - 0.6).abs() < 1e-6);
    }

    #[test]
    fn a_new_count_dips_but_a_placed_block_does_not() {
        let mut m = settled(4.0, &stack(7, 10));
        tick(&mut m, &stack(7, 9), &Slot::empty(), 4.0, false);
        assert!((m.heights()[1] - 0.6).abs() < 1e-6);
        let mut m = settled(4.0, &stack(7, 10));
        m.allow_shrink();
        // The server's update has not arrived yet, then it does.
        tick(&mut m, &stack(7, 10), &Slot::empty(), 4.0, false);
        tick(&mut m, &stack(7, 9), &Slot::empty(), 4.0, false);
        assert_eq!(m.heights()[1], 1.0);
        assert_eq!(m.main_frame(1.0, 0.0, 0.0).visible.count, 9);
    }

    #[test]
    fn a_used_item_rises_from_the_bottom() {
        let mut m = settled(4.0, &stack(7, 1));
        m.used(false);
        let mut seen = Vec::new();
        for _ in 0..3 {
            tick(&mut m, &stack(7, 1), &Slot::empty(), 4.0, false);
            seen.push(m.heights()[1]);
        }
        assert!((seen[0] - 0.4).abs() < 1e-6);
        assert!((seen[1] - 0.8).abs() < 1e-6);
        assert_eq!(seen[2], 1.0);
    }

    #[test]
    fn paddling_lowers_both_hands() {
        let mut m = settled(4.0, &stack(7, 1));
        // The busy flag counts from the tick after the keys.
        for _ in 0..4 {
            tick(&mut m, &stack(7, 1), &stack(8, 1), 4.0, true);
        }
        assert_eq!(m.heights()[1], 0.0);
        assert_eq!(m.heights()[3], 0.0);
    }

    #[test]
    fn the_hand_lags_behind_a_fast_turn() {
        let mut m = HandMotion::default();
        let none = Slot::empty();
        for _ in 0..3 {
            tick(&mut m, &none, &none, 4.0, false);
        }
        // A turn of 90 degrees in one tick: the lag is half of it.
        m.tick(HandTick {
            yaw: 90.0,
            pitch: 0.0,
            main: &none,
            off: &none,
            attack_speed: 4.0,
            hands_busy: false,
            attacks: 0,
            selected: 0,
            stabs: false,
        });
        let frame = m.main_frame(1.0, 90.0, 0.0);
        assert!((frame.sway[1] - 45.0).abs() < 1e-4);
        assert_eq!(frame.sway[0], 0.0);
        // At the start of the tick the view had not moved yet.
        let before = m.main_frame(0.0, 90.0, 0.0);
        assert!((before.sway[1] - 90.0).abs() < 1e-4);
    }
}
