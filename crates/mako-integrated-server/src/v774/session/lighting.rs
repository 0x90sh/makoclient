//! Flint and steel and fire charges on a block, as the real server answers (`1.21.11-lighting`, run
//! 53168905284).

use std::cell::RefCell;

use mako_physics_v774::{BlockClick, Direction, click, click_changes, faces_front, lit_fire};
use mako_protocol::v774::entities::serverbound::UseItemOn;
use mako_protocol::v774::play::BlockPos;

use super::{Output, PlayerMode, Session, SessionError};
use crate::v774::world::ServerWorld;

const PITCH_SPREAD: f64 = 0.2;

impl Session {
    /// A use click with flint and steel or a fire charge. Returns whether it is over with that.
    pub(super) fn light(
        &mut self,
        action: &UseItemOn,
        state: u32,
        world: &mut ServerWorld,
        out: &mut Output,
    ) -> Result<bool, SessionError> {
        let item = self.hand_item_name(action.hand);
        let item = match item.as_deref() {
            Some(name @ ("minecraft:flint_and_steel" | "minecraft:fire_charge")) => name,
            _ => return Ok(false),
        };
        let blocks = &self.config.blocks;
        // The block answers itself. TNT would be lit, which is not there yet: it stays.
        let answers = blocks.short_name(state) == Some("tnt")
            || (click(blocks, state, Some("stick")).is_some()
                && Direction::from_id(action.direction)
                    .is_some_and(|face| faces_front(blocks, state, face)));
        if self.mode == PlayerMode::Adventure || (answers && !self.sneaking) {
            return Ok(true);
        }
        let Some((lit, at)) = self.lit(action, item, world) else {
            return Ok(true);
        };
        self.change_block(at, lit, world, out)?;
        if item == "minecraft:fire_charge" {
            let pitch = 1.0 + self.rng.triangle(PITCH_SPREAD) as f32;
            out.broadcast
                .extend(self.block_sound("item.firecharge.use", at, 1.0, pitch));
            self.spend_held(action.hand, out)?;
        } else {
            let pitch = 1.0 + self.rng.spread(PITCH_SPREAD) as f32;
            out.others
                .extend(self.block_sound("item.flintandsteel.use", at, 1.0, pitch));
            self.wear_tool(action.hand, out)?;
        }
        Ok(true)
    }

    /// The candle, cake or campfire that burns after the click, or the fire beside the block.
    fn lit(
        &self,
        action: &UseItemOn,
        item: &str,
        world: &mut ServerWorld,
    ) -> Option<(u32, BlockPos)> {
        let blocks = &self.config.blocks;
        let pos = action.location;
        let world = RefCell::new(world);
        let block = |[x, y, z]: [i32; 3]| world.borrow_mut().block(x, y, z);
        let how = BlockClick {
            item: Some(item),
            yaw: self.yaw,
            height: f64::from(action.cursor[1]),
            hungry: false,
            item_only: true,
        };
        let changes = click_changes(blocks, block, [pos.x, pos.y, pos.z], how);
        if let Some(&(lit, _)) = changes.cells.first() {
            return Some((lit, pos));
        }
        let (dx, dy, dz) = Direction::from_id(action.direction)?.offset();
        let [x, y, z] = [pos.x + dx, pos.y + dy, pos.z + dz];
        let fire = lit_fire(blocks, block, [x, y, z])?;
        Some((fire, BlockPos { x, y, z }))
    }
}
