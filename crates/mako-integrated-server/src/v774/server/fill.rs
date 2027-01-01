//! `/fill`: many blocks with one command (`1.21.11-own-worlds`, `09_fill`).

use mako_protocol::v774::nbt::Nbt;
use mako_protocol::v774::play::BlockPos;
use mako_world_v774::AIR;

use super::super::block_ticks::How;
use super::super::commands::{Fill, Instead, Shape, tr};
use super::super::session::{Output, Phase, SessionError};
use super::State;
use super::commands::{Answer, refuse};

/// What the game rule for it is in a new world.
const MOST_BLOCKS: i64 = 32_768;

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

    /// Whether `state` is a block as a filter names it: of any state, or with these properties.
    fn is_like(&self, state: u32, filter: &str) -> bool {
        let blocks = &self.config.blocks;
        let (name, properties) = filter.split_once('[').unwrap_or((filter, ""));
        let has = |property: &str| {
            let (key, value) = property.split_once('=').unwrap_or((property, ""));
            blocks.property(state, key) == Some(value)
        };
        blocks.block_name(state) == Some(name)
            && (properties.is_empty() || properties.trim_end_matches(']').split(',').all(has))
    }

    pub(super) fn fill(
        &mut self,
        id: u64,
        fill: &Fill,
        out: &mut Output,
    ) -> Result<Answer, SessionError> {
        let corners = fill
            .corners
            .map(|corner| self.resolve(id, corner).map(|v| v.floor() as i32));
        for [x, y, z] in corners {
            if !self.is_loaded(x, z) {
                return Ok(Err(refuse("argument.pos.unloaded", Vec::new())));
            }
            if self.world.block(x, y, z).is_none() {
                return Ok(Err(refuse("argument.pos.outofworld", Vec::new())));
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
            return Ok(Err(refuse("commands.fill.toobig", with)));
        }
        // Two players far apart have both corners around them, but not what lies between.
        let chunks = |axis: usize| low[axis] >> 4..=high[axis] >> 4;
        if chunks(0).any(|x| chunks(2).any(|z| !self.is_loaded(x << 4, z << 4))) {
            return Ok(Err(refuse("argument.pos.unloaded", Vec::new())));
        }
        let Some(state) = self.block_state(&fill.block) else {
            return Ok(Err(refuse("commands.fill.failed", Vec::new())));
        };
        let mut changed = 0;
        for y in low[1]..=high[1] {
            for z in low[2]..=high[2] {
                for x in low[0]..=high[0] {
                    let at = [x, y, z];
                    let outer = (0..3).any(|axis| at[axis] == low[axis] || at[axis] == high[axis]);
                    let wanted = match fill.shape {
                        Shape::Outline if !outer => continue,
                        Shape::Hollow if !outer => AIR,
                        _ => state,
                    };
                    let Some(before) = self.world.block(x, y, z) else {
                        continue;
                    };
                    let left_alone = match fill.instead {
                        Instead::Replace => before == wanted,
                        Instead::Destroy => before == wanted && before == AIR,
                        Instead::Keep => before == wanted || before != AIR,
                    };
                    let filter = fill.only.as_deref();
                    if left_alone || filter.is_some_and(|filter| !self.is_like(before, filter)) {
                        continue;
                    }
                    let pos = BlockPos { x, y, z };
                    if fill.instead == Instead::Destroy {
                        let held = self.empty(pos);
                        if let Some(peer) = self.peers.get_mut(&id) {
                            peer.session.break_open(before, held, pos, out)?;
                        }
                    }
                    self.forget_held(pos, before, wanted);
                    self.world.change((x, y, z), wanted, How::ALL);
                    changed += 1;
                }
            }
        }
        self.send_happened();
        if changed == 0 {
            return Ok(Err(refuse("commands.fill.failed", Vec::new())));
        }
        let with = vec![Nbt::Int(changed)];
        Ok(Ok(vec![tr("commands.fill.success", with)]))
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::super::hostile_tests::{OWNER, Server, command, config};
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
