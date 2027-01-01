//! The blocks that come with a block entity. A chunk lists theirs beside its blocks, and the real
//! client draws a chest, a bed or a head only when it is in that list.
//!
//! `block_entities.txt` is what the real host lists for every block of the game: the type and the
//! blocks that have it (Oracle traces run 52793215019). With some of them it also sends the values
//! of a block nobody used yet, like four empty lines for a sign. Ours leaves those out: a client
//! has them already, and a chunk full of signs would not fit into one packet.

use mako_protocol::v774::chunk::BlockEntity;
use mako_world_v774::{BlockRegistry, BlockState, Section};
use rustc_hash::{FxHashMap, FxHashSet};

const TABLE: &str = include_str!("block_entities.txt");

#[derive(Debug, Default)]
pub struct BlockEntities {
    states: FxHashSet<BlockState>,
    kinds: FxHashMap<BlockState, i32>,
}

impl BlockEntities {
    pub fn new(registry: &BlockRegistry) -> Self {
        let mut of = FxHashMap::default();
        for line in TABLE.lines() {
            let mut words = line.split(' ');
            if let Some(kind) = words.next().and_then(|kind| kind.parse::<i32>().ok()) {
                of.extend(words.map(|block| (block, kind)));
            }
        }
        let states = 0..registry.state_count() as BlockState;
        let kinds: FxHashMap<_, _> = states
            .filter_map(|state| Some((state, *of.get(registry.short_name(state)?)?)))
            .collect();
        let states = kinds.keys().copied().collect();
        Self { states, kinds }
    }

    pub fn has(&self, state: BlockState) -> bool {
        self.states.contains(&state)
    }

    /// The block entities of a column whose lowest block is at `low`.
    pub fn of_column(&self, sections: &[Section], low: i32) -> Vec<BlockEntity> {
        let mut found = Vec::new();
        for (section, bottom) in sections.iter().zip((low..).step_by(16)) {
            section.cells_holding(&self.states, |cell| {
                let (x, y, z) = (cell & 15, cell >> 8, (cell >> 4) & 15);
                let kind = self.kinds.get(&section.get(x, y, z));
                let height = i16::try_from(bottom + y as i32);
                if let (Some(&kind), Ok(y)) = (kind, height) {
                    let (x, z, data) = (x as u8, z as u8, None);
                    found.push(BlockEntity {
                        x,
                        z,
                        y,
                        kind,
                        data,
                    });
                }
            });
        }
        found
    }
}

#[cfg(test)]
mod tests {
    use std::fmt::Write;

    use mako_protocol::v774::play::BlockPos;
    use mako_world_v774::Dimension;

    use super::*;
    use crate::v774::world::{FlatBlocks, ServerWorld};

    /// The blocks of the table and a few that have no block entity, one state each.
    fn registry() -> std::sync::Arc<BlockRegistry> {
        let plain = [
            "air",
            "stone",
            "crafting_table",
            "cartography_table",
            "oak_door",
        ];
        let blocks = TABLE.lines().flat_map(|line| line.split(' ').skip(1));
        let mut report = String::from("{");
        for (id, name) in plain.into_iter().chain(blocks).enumerate() {
            let comma = if id == 0 { "" } else { "," };
            let states = format!(r#"[{{"id": {id}, "default": true}}]"#);
            write!(
                report,
                r#"{comma}"minecraft:{name}": {{"states": {states}}}"#
            )
            .unwrap();
        }
        report.push('}');
        BlockRegistry::from_blocks_report(report.as_bytes())
            .unwrap()
            .into()
    }

    #[test]
    fn a_chunk_lists_every_block_entity_in_it() {
        let registry = registry();
        assert_eq!(registry.state_count(), 205);
        let ground = FlatBlocks {
            bedrock: 1,
            dirt: 1,
            grass: 1,
            stone: 1,
        };
        let mut world = ServerWorld::flat(Dimension::OVERWORLD, ground);
        world.set_registry(registry.clone());
        let place = |state: u32| BlockPos {
            x: -16 + (state % 16) as i32,
            y: if state.is_multiple_of(2) { -60 } else { 100 },
            z: 32 + (state / 16) as i32,
        };
        for state in 1..205 {
            let at = place(state);
            assert!(world.set_block(at.x, at.y, at.z, state));
        }
        let packet = world.chunk_packet(-1, 2);
        assert_eq!(packet.block_entities.len(), 200);
        for entity in &packet.block_entities {
            let (x, y, z) = (entity.x.into(), entity.y.into(), entity.z.into());
            let state = world.block(-16 + i32::from(entity.x), y, 32 + i32::from(entity.z));
            let at = place(state.unwrap());
            assert_eq!((at.x + 16, at.y, at.z - 32), (x, y, z));
            let name = registry.short_name(state.unwrap()).unwrap();
            let kind = match name {
                "chest" | "waxed_oxidized_copper_chest" => 1,
                "trapped_chest" => 2,
                "oak_wall_sign" => 7,
                "oak_wall_hanging_sign" => 8,
                "player_wall_head" | "dragon_head" => 16,
                "red_wall_banner" => 20,
                "shulker_box" => 24,
                "red_bed" => 25,
                "copper_golem_statue" => 48,
                _ => continue,
            };
            assert_eq!(entity.kind, kind, "{name}");
        }
        assert!(world.chunk_packet(0, 2).block_entities.is_empty());
    }
}
