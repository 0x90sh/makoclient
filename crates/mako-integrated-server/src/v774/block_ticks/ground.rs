use mako_physics_v774::{Direction, is_wet};
use mako_protocol::packet::Packet;
use mako_protocol::v774::hud::clientbound::LevelEvent;
use mako_protocol::v774::play::BlockPos;
use mako_protocol::v774::slot::Slot;
use mako_world_v774::{AIR, BlockRegistry, BlockState};

use super::chain::SHAPES;
use super::supports::{self, Held};
use super::{Block, Cell, How, UNKNOWN, beside};
use crate::v774::drops::drop_of;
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

    /// Whether the same block stands there as in `state`, whatever it looks like now.
    pub(in crate::v774) fn is_still(&self, at: Cell, state: BlockState) -> bool {
        let block = |state| self.world.ticks.block_of(state);
        self.block(at)
            .is_some_and(|there| block(there) == block(state))
    }

    pub(super) fn held(&self, state: BlockState) -> Held {
        let held = self.world.ticks.held.get(state as usize);
        held.copied().unwrap_or(Held::Free)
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
        if let Some(old) = old.filter(|_| how.tells_the_old_block()) {
            old.gone(self, at, before, state, how);
        }
        if let Some(new) = new.filter(|_| how.tells_the_new_block()) {
            new.placed(self, at, state, before, how);
        }
        // When the block has changed its own cell again, that change has told everybody.
        if self.block(at) == Some(state) {
            if how.updates() {
                self.update_around(at, self.world.ticks.block_of(before));
            }
            if how.shapes() {
                if let Some(old) = old {
                    old.also_shapes(self, at, before, how);
                }
                self.shapes_around(at, state, how);
                if let Some(new) = new {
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
        self.level_event(at, BLOCK_BREAKS, state as i32);
        self.break_quietly(at, drops)
    }

    /// The same without a sound and without splinters, as rails go that lose what holds them.
    pub(in crate::v774) fn break_quietly(&mut self, at: Cell, drops: bool) -> bool {
        let Some(state) = self.block(at).filter(|state| *state != AIR) else {
            return false;
        };
        let drop = drop_of(self.registry(), state).filter(|_| drops);
        if let Some((item, count)) = drop {
            self.drop_item(at, &item, count);
        }
        let registry = self.registry();
        let water = is_wet(registry, state).then(|| registry.default_state("minecraft:water"));
        self.set(at, water.flatten().unwrap_or(AIR), How::ALL)
    }

    /// What `state` becomes at `at` when each of its six neighbours has been asked; it is not placed.
    pub(in crate::v774) fn settled(&mut self, at: Cell, state: BlockState) -> BlockState {
        SHAPES
            .into_iter()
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
        if wanted == AIR && self.is(state, "soul_fire") {
            self.break_quietly(at, how.drops());
        } else if wanted == AIR {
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
        match self.world.ticks.kind_of(state) {
            Some(kind) => kind.update(self, at, state, from),
            None => supports::after_update(self, at, state),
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
