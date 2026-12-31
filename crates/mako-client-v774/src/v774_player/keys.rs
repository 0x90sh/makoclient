//! The clicks between two ticks. The real client only counts them; its next tick handles them kind
//! by kind (hotbar, swap hands, drop, attack, use, pick), whatever order they came in, with the
//! crosshair target the tick began with (`1.21.11-pvp` `key_order`, `click_twice`).

use mako_physics_v774::combat::{EntityHit, entity_reach_distance};
use mako_physics_v774::interact::HOTBAR_SLOTS;
use mako_protocol::v774::play::serverbound::{PickItemFromBlock, PickItemFromEntity};
use mako_world_v774::InventoryState;
use mako_world_v774::bundle::{self, BundleSound};
use mako_world_v774::inventory::{same_kind, stack_limit_of, stow};
use mako_world_v774::worn::PutOn;

use super::*;

/// Player Action statuses (minecraft-data pc/1.21.11).
const ACTION_DROP_STACK: i32 = 3;
const ACTION_DROP_ITEM: i32 = 4;
const ACTION_SWAP_HANDS: i32 = 6;
const OFF_HAND_MENU_SLOT: usize = 45;
const STORAGE_START: usize = 9;
const HOTBAR: usize = 36;
/// A miss delay that does not run down: a key held while a screen closes does nothing until it is
/// released (`close_held_long`, 390 ticks).
pub(super) const UNTIL_RELEASED: u8 = u8::MAX;

/// A key that acts once per press.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    Hotbar(i16),
    SwapHands,
    /// The whole stack with Control held.
    Drop {
        stack: bool,
    },
    Attack,
    Use,
    /// With the block's data while Control is held.
    Pick {
        data: bool,
    },
    Window(WindowKey),
}

/// A window that a key of the player opens. The key counts like the others and the next tick opens
/// the window, so whatever is pressed before that tick still goes to the game
/// (`1.21.11-held-keys-tick`). The inventory wins over the chat, whichever key came first
/// (`69_two_window_keys`, `70_two_window_keys_other_order`); the other pairs were not recorded.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum WindowKey {
    Inventory,
    Advancements,
    Chat,
    /// The chat with a slash in it.
    Command,
}

#[derive(Debug, Clone, Default)]
pub(super) struct Clicks {
    hotbar: [u8; HOTBAR_SLOTS as usize],
    swap: u8,
    drop: u8,
    drop_stack: bool,
    attack: u8,
    use_item: u8,
    pick: u8,
    pick_data: bool,
    window: Option<WindowKey>,
}

/// What the crosshair is on: the block, and an entity in front of it.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct Aim {
    pub block: Option<BlockHit>,
    pub entity: Option<EntityHit>,
    /// The weapon does not reach the entity, or only the weapon does and the hands do not.
    pub not_hit: bool,
    pub too_far: bool,
    /// How far along the look ray the weapon starts to hit.
    pub from: f64,
}

/// The keys do nothing while a screen is open. A dig waits until it closes and ends then, a meal
/// goes on, and a use click that came just before the screen acts after it, but every other click
/// is lost (`close_after_dig`, `eat_chest`, `use_chest_close_3`, `click_chest_close_3`, and
/// `50_drop_tapped_at_chest` to `71_attack_key_tapped_at_chest`). A key
/// opens its screen inside the tick, so the rest of that tick still finds the held keys up
/// (`dig_inventory`, `eat_open_0`), but attacks and uses, though it does not pick
/// (`12_pick_then_inventory_key`, `13_chat_key_then_pick`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum Screen {
    #[default]
    None,
    OpenedByKey,
    Open,
}

impl LocalPlayer {
    /// Counts a press for the next tick.
    pub fn press(&mut self, key: Key) {
        if let Key::Window(window) = key {
            let first = self.clicks.window.map_or(window, |other| other.min(window));
            self.clicks.window = Some(first);
            return;
        }
        if self.dead || self.loading {
            return;
        }
        let clicks = &mut self.clicks;
        let count = match key {
            Key::Hotbar(slot) => {
                match usize::try_from(slot)
                    .ok()
                    .and_then(|slot| clicks.hotbar.get_mut(slot))
                {
                    Some(count) => count,
                    None => return,
                }
            }
            Key::SwapHands => &mut clicks.swap,
            Key::Drop { stack } => {
                clicks.drop_stack = stack;
                &mut clicks.drop
            }
            Key::Attack => {
                self.attack_held = !(self.attack_toggles && self.attack_held);
                &mut clicks.attack
            }
            Key::Use => {
                self.use_down = !(self.use_toggles && self.use_down);
                &mut clicks.use_item
            }
            Key::Pick { data } => {
                clicks.pick_data = data;
                &mut clicks.pick
            }
            Key::Window(_) => return,
        };
        *count = count.saturating_add(1);
    }

    /// The window that opens now, before the tick that `dt` brings.
    pub fn window_key(&mut self, dt: f32) -> Option<WindowKey> {
        let mut clock = self.clock;
        if self.in_world && clock.advance(dt) == 0 {
            return None;
        }
        self.clicks.window.take()
    }

    /// The inventory and the advancements open before the keys that swap the hands and drop, which
    /// then do nothing in that tick. The chat opens after them.
    pub fn skip_drops(&mut self) {
        self.clicks.swap = 0;
        self.clicks.drop = 0;
    }

    /// Sets which of the two keys are down, whatever was pressed.
    pub fn hold(&mut self, attack: bool, use_item: bool) {
        self.attack_held = attack;
        self.use_down = use_item;
    }

    /// The options Attack/Destroy and Use Item/Place Block on "Toggle": a press holds the key until
    /// the next one, and letting go of it does nothing (`1.21.11-toggle-keys`).
    pub fn set_click_toggles(&mut self, attack: bool, use_item: bool) {
        self.attack_toggles = attack;
        self.use_toggles = use_item;
    }

    /// Keyboard keys bound to attack or use that are still down when a screen closes. One that
    /// toggles is left as the screen made it, like a toggled sneak.
    pub fn hold_again(&mut self, attack: bool, use_item: bool) {
        self.attack_held |= attack && !self.attack_toggles;
        self.use_down |= use_item && !self.use_toggles;
    }

    pub fn release_attack(&mut self) {
        self.attack_held &= self.attack_toggles;
    }

    pub fn release_use(&mut self) {
        self.use_down &= self.use_toggles;
    }

    pub(super) fn aim(&self, world: &impl CollisionWorld) -> Aim {
        let block = self.crosshair_hit(world);
        let Some(view) = world.dig_world() else {
            return Aim {
                block,
                ..Aim::default()
            };
        };
        let targets = || self.targets_in_reach(view.world);
        let hands = || self.crosshair_entity(block.as_ref(), targets());
        let Some(range) = self.held_attack.range else {
            return Aim {
                block,
                entity: hands(),
                ..Aim::default()
            };
        };
        let weapon = self.weapon_target(block.as_ref(), targets());
        // Out of the weapon's reach a block counts before an entity the hands reach.
        let entity = weapon.or_else(|| hands().filter(|_| block.is_none()));
        let too_far = entity.is_some_and(|hit| {
            entity_reach_distance(self.eye_array(), &hit.bounds)
                > self.player.attributes.entity_interaction_range
        });
        let from = weapon.map_or(0.0, |_| f64::from(self.reach(range)[0]));
        Aim {
            block,
            entity,
            not_hit: weapon.is_none(),
            too_far,
            from,
        }
    }

    /// The keys of one tick, before the player moves.
    pub(super) fn handle_keys(
        &mut self,
        world: &impl CollisionWorld,
        moving: &impl CollisionWorld,
        out: &mut Vec<Outgoing>,
    ) {
        match self.screen {
            Screen::None => {}
            Screen::OpenedByKey => {
                self.screen = Screen::Open;
                self.clicks.pick = 0;
            }
            Screen::Open => {
                self.clicks = Clicks {
                    use_item: self.clicks.use_item,
                    ..Clicks::default()
                };
                self.miss_delay = UNTIL_RELEASED;
                self.refresh_hands(world);
                return;
            }
        }
        let mut clicks = std::mem::take(&mut self.clicks);
        for (slot, count) in (0..).zip(&mut clicks.hotbar) {
            if *count > 0 {
                *count -= 1;
                self.select_slot(slot);
            }
        }
        self.clicks.hotbar = clicks.hotbar;
        self.refresh_hands(world);
        let spectator = self.game_mode == GAME_MODE_SPECTATOR;
        if !spectator {
            for _ in 0..clicks.swap {
                out.push(hand_action(ACTION_SWAP_HANDS));
            }
            for _ in 0..clicks.drop {
                self.drop_held(clicks.drop_stack, out);
            }
        }
        self.item_user.tick_delay();
        if self.miss_delay != UNTIL_RELEASED {
            self.miss_delay = self.miss_delay.saturating_sub(1);
        }
        let clicked = clicks.attack > 0 || clicks.use_item > 0 || clicks.pick > 0;
        let aim = if clicked || self.attack_held || self.use_down {
            self.aim(world)
        } else {
            Aim::default()
        };
        if self.item_user.is_using() {
            if !self.use_down {
                self.release_item(moving, out);
            }
        } else {
            for _ in 0..clicks.attack {
                self.attack(world, aim, out);
            }
            for _ in 0..clicks.use_item {
                self.try_use(world, aim, out);
            }
            for _ in 0..clicks.pick {
                self.pick(aim, clicks.pick_data, out);
            }
        }
        if self.use_down && self.item_user.may_repeat() {
            self.try_use(world, aim, out);
        }
        self.keep_attacking(world, aim, out);
        self.broken_now = None;
    }

    /// The use key does nothing while a block is being dug (`dig_use`).
    fn try_use(&mut self, world: &impl CollisionWorld, aim: Aim, out: &mut Vec<Outgoing>) {
        if self.interactor.is_destroying() {
            return;
        }
        self.item_user.wait();
        let at = out.len();
        self.use_item(world, aim, out);
        if out.len() > at {
            self.send_selected_before(at, out);
        }
    }

    fn release_item(&mut self, moving: &impl CollisionWorld, out: &mut Vec<Outgoing>) {
        let action = self.active_use().action;
        let held_ticks = self.item_user.use_ticks();
        self.send_selected_before(out.len(), out);
        out.push(Outgoing::Interact(InteractionPacket::Action(
            self.item_user.release(),
        )));
        if self.active_use().spyglass {
            self.click_sounds
                .push(crate::v774_click_sounds::lowered(self.player.position));
        }
        let wet = UseContext {
            wet: self.is_wet(),
            ..UseContext::default()
        };
        if let Some(level) = action.riptide_launch(held_ticks, wet) {
            self.player.start_riptide(level, moving);
        }
    }

    /// The stack leaves the hand at once; only a hand that held something swings.
    fn drop_held(&mut self, whole: bool, out: &mut Vec<Outgoing>) {
        out.push(hand_action(if whole {
            ACTION_DROP_STACK
        } else {
            ACTION_DROP_ITEM
        }));
        if self.held.is_empty() {
            return;
        }
        let before = self.held.clone();
        self.shrink(false, if whole { self.held.count } else { 1 });
        // The hand shows what is left at once and without a dip (`64_drop_held` to `66_drop_stack`).
        self.hand_motion.changed(false, &before, &self.held);
        out.push(Outgoing::Interact(self.interactor.swing_in(MAIN_HAND)));
    }

    /// Whether a screen takes the keys, and whether a key of the player opened it.
    pub fn set_screen(&mut self, open: bool, by_key: bool) {
        self.screen = match (open, self.screen) {
            (false, _) => Screen::None,
            (true, Screen::None) if by_key => Screen::OpenedByKey,
            (true, Screen::None) => Screen::Open,
            (true, screen) => screen,
        };
        if open {
            self.attack_held = false;
            self.use_down = false;
        }
    }

    /// Puts what a used up stack leaves into the empty hand.
    pub(super) fn leave(&mut self, offhand: bool, left: Slot) {
        let hand = if offhand {
            &mut self.offhand
        } else {
            &mut self.held
        };
        if !hand.is_empty() || left.is_empty() {
            return;
        }
        *hand = left.clone();
        if let Some((_, stack)) = self.spent.last_mut() {
            *stack = left;
        }
    }

    /// A filled bottle can be drunk from by the next click of the same tick (`twice_bottle`).
    pub(super) fn read_use(&mut self, world: &impl CollisionWorld, offhand: bool) {
        let Some(view) = world.dig_world() else {
            return;
        };
        let lookups = &view.world.registries;
        if offhand {
            self.offhand_use = self.dig_data.held_use(&self.offhand, lookups);
        } else {
            self.held_use = self.dig_data.held_use(&self.held, lookups);
        }
    }

    /// Takes one of the stack that was used, which creative mode does not.
    pub(super) fn spend(&mut self, offhand: bool) {
        if !self.player.abilities.instabuild {
            self.hand_motion.allow_shrink();
            self.shrink(offhand, 1);
        }
    }

    /// What lies in a slot after the clicks of this tick so far, see [`InventoryState::own_slot`].
    pub(super) fn own_slot<'a>(&'a self, inventory: &'a InventoryState, at: usize) -> &'a Slot {
        static EMPTY: Slot = Slot::empty();
        let changed = self.spent.iter().find(|(slot, _)| *slot == at);
        let changed = changed.map(|(_, stack)| stack);
        changed.or(inventory.own_slot(at)).unwrap_or(&EMPTY)
    }

    /// The menu slot of the selected hotbar slot.
    pub(super) fn selected_menu_slot(&self) -> usize {
        player_inventory_slot_to_menu_index(i32::from(self.selected_slot())).unwrap_or(HOTBAR)
    }

    fn set_own_slot(&mut self, at: usize, stack: Slot) {
        self.spent.retain(|(slot, _)| *slot != at);
        self.spent.push((at, stack));
    }

    /// Puts the stack of a hand on where its `equippable` component says, without waiting for the
    /// server. `None` if it stays in the hand, else whether the piece worn before was dropped because
    /// the inventory is full.
    pub(super) fn put_on(
        &mut self,
        world: &impl CollisionWorld,
        offhand: bool,
        on: WornOn,
    ) -> Option<bool> {
        let view = world.dig_world()?;
        let (inventory, lookups) = (&view.world.inventory, &view.world.registries);
        let selected = self.selected_menu_slot();
        let hand = if offhand {
            OFF_HAND_MENU_SLOT
        } else {
            selected
        };
        let there = on.own_slot(selected);
        let curse = lookups.id(REGISTRY_ENCHANTMENT, "minecraft:binding_curse");
        let put = PutOn::of(
            self.own_slot(inventory, hand),
            self.own_slot(inventory, there),
            self.player.abilities.instabuild,
            curse.and_then(|id| i32::try_from(id).ok()),
        )?;
        let before = [false, true].map(|offhand| self.hand(offhand).clone());
        self.set_own_slot(hand, put.hand);
        self.set_own_slot(there, put.worn);
        let fits = put.aside.is_empty() || self.stow(inventory, lookups, put.aside);
        self.refresh_hands(world);
        // A stack that leaves a hand is gone from it at once, one that grows or shrinks there does so
        // without a dip (`u12_offhand`, `u26_stowed`, `u27_twice`).
        for (before, offhand) in before.iter().zip([false, true]) {
            let now = self.hand(offhand).clone();
            if same_kind(before, &now) {
                self.hand_motion.changed(offhand, before, &now);
            } else {
                self.hand_motion.emptied(offhand);
            }
        }
        // That was all of it: what the server takes away after that lowers the hand (`u29_body`).
        self.hand_motion.left_to_server();
        // In creative mode it is gone without a throw (`u37_creative_full`).
        Some(!fits && !self.player.abilities.instabuild)
    }

    /// Puts `stack` into the own inventory. Whether all of it fits.
    fn stow(
        &mut self,
        inventory: &InventoryState,
        lookups: &RegistryLookups,
        mut stack: Slot,
    ) -> bool {
        let own = |at: usize| self.own_slot(inventory, at).clone();
        let mut rows: Vec<Slot> = (STORAGE_START..OFF_HAND_MENU_SLOT).map(own).collect();
        let mut offhand = own(OFF_HAND_MENU_SLOT);
        let max = stack_limit_of(self.dig_data.item(&stack, lookups), &stack);
        let held = self.selected_menu_slot() - HOTBAR;
        stow(&mut rows, &mut offhand, held, max, &mut stack);
        let fits = stack.is_empty();
        rows.push(offhand);
        for (row, stack) in rows.into_iter().enumerate() {
            let at = STORAGE_START + row;
            if stack != *self.own_slot(inventory, at) {
                self.set_own_slot(at, stack);
            }
        }
        fits
    }

    pub(super) fn shrink(&mut self, offhand: bool, by: i32) {
        let (stack, held_use) = if offhand {
            (&mut self.offhand, &mut self.offhand_use)
        } else {
            (&mut self.held, &mut self.held_use)
        };
        stack.count -= by;
        if stack.is_empty() {
            // It stays the tool of a dig it started, too (`drop`).
            if !offhand && same_item(stack, &self.dig_tool) {
                self.dig_tool = Slot::empty();
            }
            *stack = Slot::empty();
            *held_use = HeldUse::default();
            if !offhand {
                self.held_attack = HeldAttack::default();
            }
            // The real client goes on using an emptied stack until the server ends it.
            if self.using_offhand == offhand {
                self.using_id = stack.item_id;
                self.item_user.set_block_delay(None);
            }
        }
        self.keep(offhand);
    }

    /// A bundle in use throws its first stack out and the main hand swings for it, whichever hand holds the
    /// bundle (`bundle_offhand`). The client takes the stack out itself, before the server's answer
    /// (`bundle_late`).
    pub(super) fn empty_bundle(&mut self, out: &mut Vec<Outgoing>) {
        let offhand = self.using_offhand;
        if !self.item_user.is_using()
            || self.active_use().tool != Some(HeldTool::Bundle)
            || !v774_item_use::bundle_throw_due(self.item_user.use_ticks())
        {
            return;
        }
        let stack = if offhand {
            &mut self.offhand
        } else {
            &mut self.held
        };
        let before = stack.clone();
        if !bundle::throw_first(stack) {
            return;
        }
        self.hand_motion.changed(offhand, &before, stack);
        self.keep(offhand);
        out.push(Outgoing::Interact(self.interactor.swing_in(MAIN_HAND)));
        self.click_sounds.push(crate::v774_click_sounds::on_bundle(
            BundleSound::Remove,
            self.player.position,
        ));
    }

    /// What the hand holds now goes into the inventory, before the server answers.
    fn keep(&mut self, offhand: bool) {
        let slot = if offhand {
            Some(OFF_HAND_MENU_SLOT)
        } else {
            player_inventory_slot_to_menu_index(i32::from(self.selected_slot()))
        };
        if let Some(slot) = slot {
            let stack = self.hand(offhand).clone();
            self.set_own_slot(slot, stack);
        }
    }

    fn pick(&mut self, aim: Aim, include_data: bool, out: &mut Vec<Outgoing>) {
        if let Some(entity) = aim.entity {
            out.push(Outgoing::PickEntity(PickItemFromEntity {
                entity_id: entity.id,
                include_data,
            }));
        } else if let Some(hit) = aim.block {
            let [x, y, z] = hit.pos;
            out.push(Outgoing::PickBlock(PickItemFromBlock {
                position: BlockPos { x, y, z },
                include_data,
            }));
        }
    }

    /// The stacks in both hands as the client has them now, drops of its own included.
    pub(super) fn refresh_hands(&mut self, world: &impl CollisionWorld) {
        let Some(view) = world.dig_world() else {
            return;
        };
        let inventory = &view.world.inventory;
        let current = self.own_slot(inventory, self.selected_menu_slot());
        let offhand = self.own_slot(inventory, OFF_HAND_MENU_SLOT);
        let offhand = (*offhand != self.offhand).then(|| offhand.clone());
        let held = (*current != self.held).then(|| current.clone());
        if let Some(held) = held {
            self.held = held;
            let registries = &view.world.registries;
            self.held_use = self.dig_data.held_use(&self.held, registries);
            self.held_attack = self.dig_data.held_attack(&self.held, registries);
            self.remainders[0] = self.dig_data.remainder(&self.held, registries);
        }
        if let Some(offhand) = offhand {
            self.offhand = offhand;
            self.remainders[1] = self
                .dig_data
                .remainder(&self.offhand, &view.world.registries);
            self.offhand_use = self
                .dig_data
                .held_use(&self.offhand, &view.world.registries);
        }
    }

    /// A use ends without a packet when another item is in the hand that uses it.
    pub(super) fn stop_changed_use(&mut self) {
        let hand = if self.using_offhand {
            &self.offhand
        } else {
            &self.held
        };
        if self.item_user.is_using() && hand.item_id != self.using_id {
            self.item_user.stop();
        }
    }

    /// A brush stops without a packet once the crosshair is not on a block (`wall_away`,
    /// `wall_gone`).
    pub(super) fn stop_brushing(&mut self, world: &impl CollisionWorld) {
        if self.item_user.is_using() && self.active_use().tool == Some(HeldTool::Brush) {
            let aim = self.aim(world);
            if aim.block.is_none() || aim.entity.is_some() {
                self.item_user.stop();
            }
        }
    }

    /// Puts what drops and uses left into the inventory, before the server answers.
    pub fn commit_spent(&mut self, world: &mut World) {
        for (slot, left) in self.spent.drain(..) {
            if let Some(cell) = world.inventory.own_slot_mut(slot) {
                *cell = left;
            }
        }
    }
}

/// The same item with the same components, whatever the count.
pub(super) fn same_item(a: &Slot, b: &Slot) -> bool {
    a.item_id == b.item_id && a.added == b.added && a.removed == b.removed
}

fn hand_action(status: i32) -> Outgoing {
    Outgoing::Interact(InteractionPacket::Action(PlayerAction {
        status,
        location: BlockPos { x: 0, y: 0, z: 0 },
        face: 0,
        sequence: 0,
    }))
}
