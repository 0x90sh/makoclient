use mako_physics_v774::{Direction, is_wet};
use mako_protocol::packet::Packet;
use mako_protocol::v774::hud::clientbound::LevelEvent;
use mako_protocol::v774::play::BlockPos;
use mako_protocol::v774::slot::Slot;
use mako_world_v774::{AIR, BlockRegistry, BlockState};

use super::chain::SHAPES;
use super::{Block, Cell, How, UNKNOWN, beside, supports};
use crate::v774::drops::harvest_drop;
use crate::v774::items::ItemDrop;
use crate::v774::mob_sounds::SOUND_CATEGORY_BLOCKS;
use crate::v774::mobs::named_sound_payload;
use crate::v774::world::ServerWorld;

const BLOCK_BREAKS: i32 = 2001;

/// The world as a block sees it.
pub(in crate::v774) struct Ground<'a> {
    pub(super) world: &'a mut ServerWorld,
}

impl<'a> Ground<'a> {
    pub(super) fn new(world: &'a mut ServerWorld) -> Self {
        Self { world }
    }
}

impl Ground<'_> {
    /// `None` outside the height and in land that is not loaded: then nobody knows, and nothing may be changed
    /// or asked for.
    pub(in crate::v774) fn block(&self, at: Cell) -> Option<BlockState> {
        self.world.loaded_block(at)
    }

    pub(in crate::v774) fn registry(&self) -> &BlockRegistry {
        &self.world.ticks.registry
    }

    /// The state with another value, for example `("powered", "true")`, or as it is when there is none.
    pub(in crate::v774) fn with(&self, state: BlockState, key: &str, value: &str) -> BlockState {
        let changed = self.registry().with_property(state, key, value);
        changed.unwrap_or(state)
    }

    /// Puts a block there, with all that follows. False: nothing was changed (not loaded, outside, or the same
    /// state).
    pub(in crate::v774) fn set(&mut self, at: Cell, state: BlockState, how: How) -> bool {
        let there = self.block(at);
        let Some(before) = there.filter(|before| *before != state) else {
            return false;
        };
        #[cfg(test)]
        self.log_set(at, before, state, how);
        let (x, y, z) = at;
        self.world.set_block(x, y, z, state);
        let ticks = &mut self.world.ticks;
        let replaced = ticks.block_of(before) != ticks.block_of(state);
        ticks.happened.changed(at, replaced);
        let (old, new) = (ticks.kind_of(before), ticks.kind_of(state));
        let late = super::fault(19) || super::fault(20);
        if let Some(old) = old.filter(|_| how.tells_the_old_block() && !late) {
            old.gone(self, at, before, state, how);
        }
        if let Some(new) = new.filter(|_| how.tells_the_new_block()) {
            new.placed(self, at, state, before, how);
        }
        if let Some(old) = old.filter(|_| how.tells_the_old_block() && super::fault(19)) {
            old.gone(self, at, before, state, how);
        }
        // When the block has changed its own cell again, that change has told everybody.
        if self.block(at) == Some(state) || super::fault(21) {
            if how.updates() && super::fault(18) && how.shapes() {
                self.shapes_around(at, state, how);
            }
            if how.updates() {
                let from = if super::fault(16) { state } else { before };
                self.update_around(at, self.world.ticks.block_of(from));
            }
            if let Some(old) = old.filter(|_| how.tells_the_old_block() && super::fault(20)) {
                old.gone(self, at, before, state, how);
            }
            if how.shapes() {
                if let Some(old) = old.filter(|_| !super::fault(33) && !super::fault(34)) {
                    old.also_shapes(self, at, before, how);
                }
                if !(super::fault(18) && how.updates()) {
                    self.shapes_around(at, state, how);
                }
                if let Some(old) = old.filter(|_| super::fault(33)) {
                    old.also_shapes(self, at, before, how);
                }
                if let Some(new) = new.filter(|_| !super::fault(34)) {
                    new.also_shapes(self, at, state, how);
                }
            }
        }
        #[cfg(test)]
        self.world.log.close();
        true
    }

    /// Breaks the block as if nobody had done it: water that was in it stays.
    pub(in crate::v774) fn break_block(&mut self, at: Cell, drops: bool) -> bool {
        let Some(state) = self.block(at).filter(|state| *state != AIR) else {
            return false;
        };
        if !super::fault(25) && !super::fault(26) {
            self.level_event(at, BLOCK_BREAKS, state as i32);
        }
        let drops = drops && !super::fault(27);
        let name = self.registry().short_name(state).filter(|_| drops);
        if let Some((item, count)) = name.and_then(harvest_drop) {
            self.drop_item(at, &item, count);
        }
        if super::fault(25) {
            self.level_event(at, BLOCK_BREAKS, state as i32);
        }
        let registry = self.registry();
        let water = (is_wet(registry, state) && !super::fault(28))
            .then(|| registry.default_state("minecraft:water"));
        let how = if super::fault(29) {
            How::SHAPES
        } else {
            How::ALL
        };
        self.set(at, water.flatten().unwrap_or(AIR), how)
    }

    /// What `state` becomes at `at` when each of its six neighbours has been asked; it is not placed.
    pub(in crate::v774) fn settled(&mut self, at: Cell, state: BlockState) -> BlockState {
        SHAPES
            .into_iter()
            .filter(|side| !super::fault(35) || *side != Direction::Up)
            .fold(state, |state, side| match self.block(beside(at, side)) {
                Some(there) => self.shaped(at, state, side, there),
                None => state,
            })
    }

    /// What a block wants to be after a shape update.
    fn shaped(
        &mut self,
        at: Cell,
        state: BlockState,
        side: Direction,
        beside: BlockState,
    ) -> BlockState {
        #[cfg(test)]
        self.log_shape(at, side);
        let wanted = match self.world.ticks.kind_of(state) {
            Some(kind) => kind.shape(self, at, state, side, beside),
            None => supports::after_shape(self, at, state, side),
        };
        #[cfg(test)]
        self.log_shaped(state, wanted);
        wanted
    }

    pub(super) fn hear_shape(&mut self, at: Cell, side: Direction, beside: BlockState, how: How) {
        let Some(state) = self.block(at) else {
            return;
        };
        let wanted = self.shaped(at, state, side, beside);
        if wanted == state {
            return;
        }
        if wanted == AIR {
            self.break_block(at, how.drops());
        } else {
            self.set(at, wanted, how.passed_on());
        }
    }

    pub(super) fn hear_update(&mut self, at: Cell, from: Block) {
        let Some(state) = self.block(at) else {
            return;
        };
        #[cfg(test)]
        self.log_update(at, from);
        if let Some(kind) = self.world.ticks.kind_of(state) {
            kind.update(self, at, state, from);
        }
        #[cfg(test)]
        self.world.log.close();
    }

    pub(in crate::v774) fn level_event(&mut self, (x, y, z): Cell, event: i32, data: i32) {
        #[cfg(test)]
        self.log_note("level_event", (x, y, z), format!("{event} {data}"));
        let location = BlockPos { x, y, z };
        let packet = LevelEvent {
            event,
            location,
            data,
            global: false,
        };
        self.world.ticks.happened.packets.extend(packet.encode());
    }

    /// An item comes out of the block. `item` is the whole name.
    pub(in crate::v774) fn drop_item(&mut self, at: Cell, item: &str, count: i32) {
        let ticks = &mut self.world.ticks;
        let Some(index) = ticks.items.index(item) else {
            return;
        };
        let stack = Slot {
            count,
            item_id: i32::from(index),
            ..Slot::empty()
        };
        let drop = ItemDrop::out_of(at, stack, &mut ticks.rng);
        ticks.happened.drops.push(drop);
        #[cfg(test)]
        self.log_note(
            "spawn",
            at,
            format!("item {} {count}", item.trim_start_matches("minecraft:")),
        );
    }
}

#[allow(
    dead_code,
    reason = "for the families of the packages that build on this"
)]
impl Ground<'_> {
    pub(in crate::v774) fn block_of(&self, state: BlockState) -> Block {
        self.world.ticks.block_of(state)
    }

    /// By its short name; one that the game doesn't have is like no other.
    pub(in crate::v774) fn block_named(&self, name: &str) -> Block {
        let state = self.registry().default_state(&format!("minecraft:{name}"));
        state.map_or(UNKNOWN, |state| self.block_of(state))
    }

    pub(in crate::v774) fn is(&self, state: BlockState, name: &str) -> bool {
        self.registry().short_name(state) == Some(name)
    }

    /// From 0 up to 1, which it never is.
    pub(in crate::v774) fn random(&mut self) -> f64 {
        self.world.ticks.rng.unit()
    }

    pub(in crate::v774) fn sound(&mut self, at: Cell, event: &str, volume: f32, pitch: f32) {
        let middle = [at.0, at.1, at.2].map(|v| f64::from(v) + 0.5);
        let ticks = &mut self.world.ticks;
        let seed = ticks.rng.seed();
        let sound = named_sound_payload(event, SOUND_CATEGORY_BLOCKS, middle, volume, pitch, seed);
        ticks.happened.packets.extend(sound);
    }
}
