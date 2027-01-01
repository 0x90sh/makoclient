//! `/fill`: many blocks with one command (`1.21.11-own-worlds`, `09_fill`, run 52883437756).

use mako_protocol::v774::nbt::Nbt;
use mako_protocol::v774::play::{BlockPos, CommandProperties};
use mako_world_v774::AIR;

use super::super::State;
use super::block::TypedBlock;
use super::node::{Node, argument, leaves, parser, word};
use super::place::Place;
use super::words::{Parsed, Words, unknown_word};
use super::{Answer, Entry, Ready, Source, refuse};
use crate::v774::block_ticks::{How, Instead};
use crate::v774::commands::tr;
use crate::v774::session::Phase;

/// What the game rule for it is in a new world.
const MOST_BLOCKS: i64 = 32_768;

pub(super) const ENTRIES: &[Entry] = &[Entry {
    names: &["fill"],
    everybody: false,
    tree,
    read,
}];

/// Which blocks of its box `/fill` sets.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Shape {
    #[default]
    Full,
    /// The outer ones; inside is air afterwards.
    Hollow,
    /// The outer ones; the others stay.
    Outline,
}

#[derive(Debug, Clone, PartialEq)]
struct Fill {
    corners: [Place; 2],
    block: TypedBlock,
    instead: Instead,
    shape: Shape,
    /// Only blocks like this one are replaced.
    only: Option<TypedBlock>,
}

fn tree(name: &'static str) -> Node {
    use CommandProperties as P;
    let ways = leaves(&["destroy", "hollow", "outline", "strict"]);
    let only = argument("filter", parser::BLOCK_PREDICATE, P::None, true, ways);
    let mut modes = leaves(&["destroy", "hollow", "keep", "outline", "strict"]);
    modes.push(word("replace", true, vec![only]));
    let block = argument("block", parser::BLOCK_STATE, P::None, true, modes);
    let corner = |name, next| argument(name, parser::BLOCK_POS, P::None, false, vec![next]);
    word(name, false, vec![corner("from", corner("to", block))])
}

fn read(words: &mut Words<'_>, state: &State) -> Parsed<Ready> {
    let mut fill = Fill {
        corners: [words.place(true)?, words.place(true)?],
        block: words.block(&state.config.blocks)?,
        instead: Instead::Replace,
        shape: Shape::Full,
        only: None,
    };
    let mut how = words.take();
    if let Some((_, "replace")) = how {
        if words.peek().is_some() {
            fill.only = Some(words.block(&state.config.blocks)?);
        }
        how = words.take();
    }
    match how {
        None => {}
        Some((_, "strict")) => fill.instead = Instead::Strict,
        Some((_, "destroy")) => fill.instead = Instead::Destroy,
        Some((_, "hollow")) => fill.shape = Shape::Hollow,
        Some((_, "outline")) => fill.shape = Shape::Outline,
        Some((_, "keep")) if fill.only.is_none() => fill.instead = Instead::Keep,
        Some((at, _)) => return unknown_word(at),
    }
    Ok(Box::new(move |state, source, _| {
        Ok(state.fill(source, &fill))
    }))
}

impl State {
    /// Whether the column belongs to what the players have around them.
    fn is_loaded(&self, x: i32, z: i32) -> bool {
        let view = self.config.view();
        let near = |at: i32, player: f64| ((at >> 4) - (player.floor() as i32 >> 4)).abs() <= view;
        let mut playing = self
            .peers
            .values()
            .filter(|peer| peer.session.phase() == Phase::Play);
        playing.any(|peer| {
            let [px, _, pz] = peer.session.position();
            near(x, px) && near(z, pz)
        })
    }

    fn fill(&mut self, source: &Source, fill: &Fill) -> Answer {
        let corners = fill
            .corners
            .map(|corner| self.resolve(source, corner).map(|v| v.floor() as i32));
        for [x, y, z] in corners {
            if !self.is_loaded(x, z) {
                return Err(refuse("argument.pos.unloaded", Vec::new()));
            }
            if self.world.block(x, y, z).is_none() {
                return Err(refuse("argument.pos.outofworld", Vec::new()));
            }
        }
        let [one, other] = corners;
        let low: [i32; 3] = std::array::from_fn(|axis| one[axis].min(other[axis]));
        let high: [i32; 3] = std::array::from_fn(|axis| one[axis].max(other[axis]));
        let size = |axis: usize| i64::from(high[axis] - low[axis]) + 1;
        let volume = size(0) * size(1) * size(2);
        if volume > MOST_BLOCKS {
            let numbers = [MOST_BLOCKS, volume].map(|n| i32::try_from(n).unwrap_or(i32::MAX));
            let with = numbers.map(Nbt::Int).to_vec();
            return Err(refuse("commands.fill.toobig", with));
        }
        // Two players far apart have both corners around them, but not what lies between.
        let chunks = |axis: usize| low[axis] >> 4..=high[axis] >> 4;
        if chunks(0).any(|x| chunks(2).any(|z| !self.is_loaded(x << 4, z << 4))) {
            return Err(refuse("argument.pos.unloaded", Vec::new()));
        }
        let named = fill.block.named();
        let mut changed = 0;
        let mut told = Vec::new();
        for z in low[2]..=high[2] {
            for y in low[1]..=high[1] {
                for x in low[0]..=high[0] {
                    let at = [x, y, z];
                    let outer = (0..3).any(|axis| at[axis] == low[axis] || at[axis] == high[axis]);
                    let wanted = match fill.shape {
                        Shape::Outline if !outer => continue,
                        Shape::Hollow if !outer => AIR,
                        _ => fill.block.state,
                    };
                    let Some(before) = self.world.block(x, y, z) else {
                        continue;
                    };
                    let blocks = &self.config.blocks;
                    let other = |only: &TypedBlock| !only.is_like(blocks, before);
                    if fill.only.as_ref().is_some_and(other) {
                        continue;
                    }
                    let at = (x, y, z);
                    let (broken, put) = match fill.instead {
                        Instead::Keep if before != AIR => continue,
                        Instead::Strict => (self.world.change(at, wanted, How::STRICT), false),
                        Instead::Destroy => (
                            self.world.ground().break_block(at, true),
                            wanted != AIR && self.world.command_puts(at, wanted, &named),
                        ),
                        _ => (false, self.world.command_puts(at, wanted, &named)),
                    };
                    if put {
                        told.push((at, before));
                    }
                    if broken || put {
                        changed += 1;
                        if fill.instead != Instead::Destroy {
                            self.forget_held(BlockPos { x, y, z }, before, wanted);
                        }
                    }
                }
            }
        }
        for (at, before) in told {
            self.world.command_tells(at, before);
        }
        self.send_happened();
        if changed == 0 {
            return Err(refuse("commands.fill.failed", Vec::new()));
        }
        let with = vec![Nbt::Int(changed)];
        Ok(vec![tr("commands.fill.success", with)])
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::super::super::hostile_tests::{OWNER, Server, command, config};
    use super::*;
    use crate::v774::block_ticks::shown as changed;

    /// Half a chest without the other becomes a whole one while the fill goes on.
    #[test]
    fn a_fill_with_half_chests_shows_what_the_world_has() {
        let mut server = Server::new(config());
        let y = server.y;
        server.owner.try_iter().for_each(drop);
        let fill = format!("fill 10 {y} 2 13 {y} 2 chest[facing=north,type=left]");
        server.send(OWNER, &command(&fill));
        let mut shown = HashMap::new();
        for payload in server.owner.try_iter() {
            shown.extend(changed(&payload));
        }
        for x in 10..14 {
            let there = server.state.world.block(x, y, 2);
            assert_ne!(there, Some(AIR));
            assert_eq!(shown.get(&BlockPos { x, y, z: 2 }).copied(), there, "{x}");
        }
    }
}
