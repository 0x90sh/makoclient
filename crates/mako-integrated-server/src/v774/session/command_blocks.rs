//! Command blocks keep what the player sets in them (`1.21.11-screens-command-block`, run
//! 52960607910). This server has no redstone, so none of them runs its command, and the answer to a
//! new command says so with the game's own words.

use mako_protocol::v774::nbt::Nbt;
use mako_protocol::v774::play::BlockPos;
use mako_protocol::v774::play::clientbound::{BlockEntityData, SystemChat};
use mako_protocol::v774::screens::serverbound::{CommandBlockMode, ProgramCommandBlock};

use super::{Output, PlayerMode, Session, SessionError};
use crate::v774::block_data::{COMMAND_BLOCK, is_command_block};
use crate::v774::block_ticks::How;
use crate::v774::commands::tr;
use crate::v774::world::ServerWorld;

/// What a block that was only placed has: a chain runs without redstone, the others wait for it
/// (Minecraft Wiki, Command Block).
fn placed(block: &str) -> Nbt {
    written("", block == "chain_command_block", true)
}

fn written(command: &str, always_active: bool, track_output: bool) -> Nbt {
    let flag = |on| Nbt::Byte(i8::from(on));
    Nbt::Compound(vec![
        ("conditionMet".into(), flag(false)),
        ("auto".into(), flag(always_active)),
        ("powered".into(), flag(false)),
        ("Command".into(), Nbt::String(command.into())),
        ("SuccessCount".into(), Nbt::Int(0)),
        ("TrackOutput".into(), flag(track_output)),
        ("UpdateLastExecution".into(), flag(true)),
    ])
}

impl Session {
    fn may_program(&self) -> bool {
        self.config.commands && self.mode == PlayerMode::Creative && !self.vitals.dead
    }

    /// A use click on a command block: its data is what the player's screen waits for. False when
    /// the player has no rights and the click goes on.
    pub(super) fn use_command_block(
        &self,
        pos: BlockPos,
        state: u32,
        world: &ServerWorld,
        out: &mut Output,
    ) -> Result<bool, SessionError> {
        let name = self.config.blocks.short_name(state).unwrap_or_default();
        if !is_command_block(name) || !self.may_program() {
            return Ok(false);
        }
        let data = world.block_data((pos.x, pos.y, pos.z)).cloned();
        out.send(&BlockEntityData {
            location: pos,
            kind: COMMAND_BLOCK,
            data: Some(data.unwrap_or_else(|| placed(name))),
        })?;
        Ok(true)
    }

    /// Done in the screen of a command block.
    pub(super) fn program_command_block(
        &mut self,
        packet: &ProgramCommandBlock,
        world: &mut ServerWorld,
        out: &mut Output,
    ) -> Result<(), SessionError> {
        let pos = packet.pos;
        if !self.may_program() || !self.within_reach(pos) {
            return Ok(());
        }
        let blocks = self.config.blocks.clone();
        let Some(before) = world.block(pos.x, pos.y, pos.z) else {
            return Ok(());
        };
        if !blocks.short_name(before).is_some_and(is_command_block) {
            return Ok(());
        }
        let wanted = match packet.mode {
            CommandBlockMode::Chain => "minecraft:chain_command_block",
            CommandBlockMode::Repeat => "minecraft:repeating_command_block",
            CommandBlockMode::Impulse => "minecraft:command_block",
        };
        let facing = blocks.property(before, "facing").unwrap_or("north");
        let conditional = if packet.conditional { "true" } else { "false" };
        let state = blocks.default_state(wanted).and_then(|state| {
            blocks.with_properties(state, &[("facing", facing), ("conditional", conditional)])
        });
        let Some(state) = state else {
            return Ok(());
        };
        if state != before {
            self.change_block(pos, state, How::ALL, world, out)?;
        }
        let data = written(&packet.command, packet.always_active, packet.track_output);
        let kept = world.set_block_data((pos.x, pos.y, pos.z), data);
        if kept.is_none() || packet.command.is_empty() {
            return Ok(());
        }
        let command = Nbt::String(packet.command.clone());
        out.send(&SystemChat {
            content: tr("advMode.setCommand.disabled", vec![command]),
            action_bar: false,
        })
    }
}
