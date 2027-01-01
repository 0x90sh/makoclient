use mako_physics_v774::{Direction, is_wet};
use mako_protocol::packet::Packet;
use mako_protocol::v774::hud::clientbound::LevelEvent;
use mako_protocol::v774::play::BlockPos;
use mako_protocol::v774::slot::Slot;
use mako_world_v774::{AIR, BlockRegistry, BlockState};

use super::chain::SHAPES;
#[cfg(test)]
use super::log::fluid_name;
use super::{Block, Cell, Fluid, How, Priority, UNKNOWN, beside, fluids, supports};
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
        if drops && let Some((item, count)) = self.what_drops(state) {
            self.drop_item(at, &item, count);
        }
        let registry = self.registry();
        let water = is_wet(registry, state).then(|| registry.default_state("minecraft:water"));
        self.set(at, water.flatten().unwrap_or(AIR), How::ALL)
    }

    /// What a block leaves that breaks by itself: without a tool, and by nobody's hand. This is the only place in
    /// the base that asks. Of two halves one gives the item for both: the lower one, and the head of a bed
    /// (`1.21.11-supports`, `two_halves`).
    fn what_drops(&self, state: BlockState) -> Option<(String, i32)> {
        let registry = self.registry();
        if registry.property(state, "half") == Some("upper")
            || registry.property(state, "part") == Some("foot")
        {
            return None;
        }
        harvest_drop(registry.short_name(state)?)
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

    /// A waiting tick is for a block: when another one stands there, nothing happens.
    pub(super) fn run(&mut self, at: Cell, block: Block) {
        #[cfg(test)]
        self.log_run(at, block);
        let there = self.block(at);
        if let Some(state) = there.filter(|state| self.block_of(*state) == block)
            && let Some(kind) = self.world.ticks.kind_of(state)
        {
            kind.tick(self, at, state);
        }
        #[cfg(test)]
        self.world.log.close();
    }

    pub(super) fn run_fluid(&mut self, at: Cell, fluid: Fluid) {
        #[cfg(test)]
        self.world.log.run("run_fluid", at, fluid_name(fluid));
        fluids::run(self, at, fluid);
        #[cfg(test)]
        self.world.log.close();
    }

    /// Asks for a tick of the block of `state` at `at`, where it need not stand yet. It comes `delay` ticks after
    /// the present one, or after the last one between two ticks.
    pub(in crate::v774) fn ask(
        &mut self,
        at: Cell,
        state: BlockState,
        delay: u32,
        priority: Priority,
    ) {
        if self.block(at).is_none() {
            return;
        }
        #[cfg(test)]
        self.log_ask(at, state, delay, priority);
        let block = self.block_of(state);
        let ticks = &mut self.world.ticks;
        let due = ticks.now + i64::from(delay);
        ticks.blocks_wait.ask(at, block, due, priority);
    }

    /// The block leaves its cell and comes down as a falling block. When too many are in the air it stays and
    /// tries again.
    pub(in crate::v774) fn fall(&mut self, at: Cell, state: BlockState) {
        let Some(room) = self.world.ticks.room_to_fall.checked_sub(1) else {
            self.ask(at, state, 1, Priority::Normal);
            return;
        };
        self.world.ticks.room_to_fall = room;
        self.set(at, AIR, How::ALL);
        self.world.ticks.happened.falling.push((at, state));
        #[cfg(test)]
        self.log_note("spawn", at, "falling_block".into());
    }

    pub(in crate::v774) fn is_below_the_world(&self, (_, y, _): Cell) -> bool {
        y < self.world.dimension().min_y
    }

    pub(in crate::v774) fn block_of(&self, state: BlockState) -> Block {
        self.world.ticks.block_of(state)
    }

    pub(in crate::v774) fn is(&self, state: BlockState, name: &str) -> bool {
        self.registry().short_name(state) == Some(name)
    }

    pub(in crate::v774) fn sound(&mut self, at: Cell, event: &str, volume: f32, pitch: f32) {
        let middle = [at.0, at.1, at.2].map(|v| f64::from(v) + 0.5);
        let ticks = &mut self.world.ticks;
        let seed = ticks.rng.seed();
        let sound = named_sound_payload(event, SOUND_CATEGORY_BLOCKS, middle, volume, pitch, seed);
        ticks.happened.packets.extend(sound);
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
    /// Fluids wait apart from blocks.
    pub(in crate::v774) fn ask_fluid(&mut self, at: Cell, fluid: Fluid, delay: u32) {
        if self.block(at).is_none() {
            return;
        }
        #[cfg(test)]
        self.log_ask_fluid(at, fluid, delay);
        let ticks = &mut self.world.ticks;
        let due = ticks.now + i64::from(delay);
        ticks.fluids_wait.ask(at, fluid, due, Priority::Normal);
    }

    /// A tick was asked for and has not been taken yet.
    pub(in crate::v774) fn waits(&self, at: Cell, block: Block) -> bool {
        self.world.ticks.blocks_wait.waits(at, block)
    }

    /// A tick was taken for this game tick and has not run yet.
    pub(in crate::v774) fn runs_now(&self, at: Cell, block: Block) -> bool {
        self.world.ticks.blocks_wait.runs_now(at, block)
    }

    /// The clock of the waiting ticks. It begins at 0 whenever a world is opened.
    pub(in crate::v774) fn now(&self) -> i64 {
        self.world.ticks.now
    }

    /// By its short name; one that the game doesn't have is like no other.
    pub(in crate::v774) fn block_named(&self, name: &str) -> Block {
        let state = self.registry().default_state(&format!("minecraft:{name}"));
        state.map_or(UNKNOWN, |state| self.block_of(state))
    }

    /// From 0 up to 1, which it never is.
    pub(in crate::v774) fn random(&mut self) -> f64 {
        self.world.ticks.rng.unit()
    }
}
