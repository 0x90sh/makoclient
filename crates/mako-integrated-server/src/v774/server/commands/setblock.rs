//! `/setblock` (`1.21.11-setblock-contents`, run 52177251734).

use mako_protocol::v774::nbt::Nbt;
use mako_protocol::v774::play::{BlockPos, CommandProperties};

use super::super::State;
use super::block::TypedBlock;
use super::node::{Node, argument, leaves, parser, word};
use super::place::Place;
use super::words::{Parsed, Words, unknown_word};
use super::{Answer, Entry, Ready, Source, refuse};
use crate::v774::block_ticks::Instead;
use crate::v774::commands::tr;

pub(super) const ENTRIES: &[Entry] = &[Entry {
    names: &["setblock"],
    everybody: false,
    tree,
    read,
}];

fn tree(name: &'static str) -> Node {
    use CommandProperties as P;
    let ways = leaves(&["destroy", "keep", "replace", "strict"]);
    let block = argument("block", parser::BLOCK_STATE, P::None, true, ways);
    let place = argument("pos", parser::BLOCK_POS, P::None, false, vec![block]);
    word(name, false, vec![place])
}

fn read(words: &mut Words<'_>, state: &State) -> Parsed<Ready> {
    let place = words.place(true)?;
    let block = words.block(&state.config.blocks)?;
    let instead = match words.take() {
        None | Some((_, "replace")) => Instead::Replace,
        Some((_, "strict")) => Instead::Strict,
        Some((_, "destroy")) => Instead::Destroy,
        Some((_, "keep")) => Instead::Keep,
        Some((at, _)) => return unknown_word(at),
    };
    Ok(Box::new(move |state, source, _| {
        Ok(state.put_block(source, place, &block, instead))
    }))
}

impl State {
    fn put_block(
        &mut self,
        source: &Source,
        place: Place,
        block: &TypedBlock,
        instead: Instead,
    ) -> Answer {
        let at = self.resolve(source, place).map(|v| v.floor() as i32);
        let pos = BlockPos {
            x: at[0],
            y: at[1],
            z: at[2],
        };
        let Some(before) = self.world.block(pos.x, pos.y, pos.z) else {
            return Err(refuse("argument.pos.outofworld", Vec::new()));
        };
        let set =
            self.world
                .command_sets((pos.x, pos.y, pos.z), block.state, &block.named(), instead);
        if set && instead != Instead::Destroy {
            self.forget_held(pos, before, block.state);
        }
        self.send_happened();
        if !set {
            return Err(refuse("commands.setblock.failed", Vec::new()));
        }
        let with = at.map(Nbt::Int).to_vec();
        Ok(vec![tr("commands.setblock.success", with)])
    }
}
