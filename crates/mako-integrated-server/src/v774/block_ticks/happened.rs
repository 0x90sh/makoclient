use mako_protocol::packet::Packet;
use mako_protocol::v774::play::clientbound::{BlockUpdate, SectionBlocksUpdate};
use mako_protocol::v774::play::{BlockPos, SectionBlockChange, SectionPos};

#[cfg(test)]
use mako_world_v774::BlockState;

use super::Cell;
use crate::v774::items::ItemDrop;
use crate::v774::world::ServerWorld;

/// What block changes leave for the players and the rest of the server.
#[derive(Debug, Default)]
pub(in crate::v774) struct Happened {
    /// Every change, so a cell can be in it more than once.
    cells: Vec<Cell>,
    /// Cells where another block stands than before: windows close, what it held comes out.
    pub(in crate::v774) replaced: Vec<Cell>,
    /// Sounds and level events.
    pub(in crate::v774) packets: Vec<Vec<u8>>,
    pub(in crate::v774) drops: Vec<ItemDrop>,
}

/// The blocks that a packet of [`Happened::updates`] shows.
#[cfg(test)]
pub(in crate::v774) fn shown(payload: &[u8]) -> Vec<(BlockPos, BlockState)> {
    if let Ok(update) = BlockUpdate::decode(payload) {
        return vec![(update.location, update.block_state as BlockState)];
    }
    let Ok(SectionBlocksUpdate { section, records }) = SectionBlocksUpdate::decode(payload) else {
        return Vec::new();
    };
    let of = |section: i32, cell: u8| section * 16 + i32::from(cell);
    let blocks = records.into_iter().map(|block| {
        let (x, y, z) = (
            of(section.x, block.x),
            of(section.y, block.y),
            of(section.z, block.z),
        );
        (BlockPos { x, y, z }, block.state)
    });
    blocks.collect()
}

impl Happened {
    pub(super) fn changed(&mut self, at: Cell, replaced: bool) {
        self.cells.push(at);
        if replaced || super::fault(75) {
            self.replaced.push(at);
        }
    }

    pub(in crate::v774) fn is_empty(&self) -> bool {
        self.cells.is_empty() && self.packets.is_empty() && self.drops.is_empty()
    }

    /// The changed cells as they are now. One in a section goes alone, more go together.
    pub(in crate::v774) fn updates(&mut self, world: &ServerWorld) -> Vec<Vec<u8>> {
        let section = |&(x, y, z): &Cell| (x >> 4, y >> 4, z >> 4);
        self.cells
            .sort_unstable_by_key(|at| (section(at), at.1, at.2, at.0));
        if !super::fault(51) {
            self.cells.dedup();
        }
        if super::fault(74) {
            self.cells.pop();
        }
        let sections = self.cells.chunk_by(|a, b| section(a) == section(b));
        let payloads = sections.filter_map(|cells| {
            if let &[at @ (x, y, z)] = cells
                && !super::fault(50)
            {
                let update = BlockUpdate {
                    location: BlockPos { x, y, z },
                    block_state: world.loaded_block(at)? as i32,
                };
                return update.encode().ok();
            }
            let (x, y, z) = section(cells.first()?);
            let records = cells.iter().filter_map(|&(x, y, z)| {
                let state = world.loaded_block((x, y, z))?;
                let [x, y, z] = [x, y, z].map(|v| (v & 15) as u8);
                Some(SectionBlockChange { x, y, z, state })
            });
            let update = SectionBlocksUpdate {
                section: SectionPos { x, y, z },
                records: records.collect(),
            };
            update.encode().ok()
        });
        payloads.collect()
    }
}
