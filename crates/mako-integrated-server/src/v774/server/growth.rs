//! Lets the blocks around the players grow (`v774/growth`) and shows it to them.

use mako_protocol::Packet;
use mako_protocol::v774::play::clientbound::SectionBlocksUpdate;
use mako_protocol::v774::play::{SectionBlockChange, SectionPos};

use super::State;
use crate::v774::growth::Cell;
use crate::v774::session::Phase;

impl State {
    pub(super) fn tick_growth(&mut self) {
        let playing = self
            .peers
            .values()
            .filter(|peer| peer.session.phase() == Phase::Play);
        self.growth
            .surround(playing.map(|peer| peer.session.position()));
        let (speed, radius) = (self.config.random_tick_speed, self.config.simulation());
        self.growth.raining = self.weather.raining();
        self.growth.tick(&mut self.world, speed, radius);
        if self.growth.changed.is_empty() {
            return;
        }
        let section = |cell: &Cell| [cell.x, cell.z, cell.y].map(|v| v >> 4);
        let changed = &mut self.growth.changed;
        changed.sort_unstable_by_key(|cell| (section(cell), *cell));
        changed.dedup();
        let mut updates = Vec::new();
        for cells in changed.chunk_by(|a, b| section(a) == section(b)) {
            let [x, z, y] = section(&cells[0]);
            let records = cells.iter().filter_map(|&Cell { x, y, z }| {
                let state = self.world.block(x, y, z)?;
                let [x, y, z] = [x, y, z].map(|v| (v & 15) as u8);
                Some(SectionBlockChange { x, y, z, state })
            });
            let update = SectionBlocksUpdate {
                section: SectionPos { x, y, z },
                records: records.collect(),
            };
            updates.extend(update.encode().ok());
        }
        self.broadcast(&updates);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use mako_protocol::packet::packet_id;

    use super::super::hostile_tests::Server;
    use super::*;
    use crate::v774::growth::plots::{blocks, plots};
    use crate::v774::session::ServerConfig;

    fn server(random_tick_speed: u32) -> Server {
        Server::new(ServerConfig {
            blocks: Arc::new(blocks().clone()),
            view_distance: 2,
            random_tick_speed,
            ..ServerConfig::default()
        })
    }

    /// The cane the real server grew, with as many random ticks.
    #[test]
    fn a_world_grows_as_fast_as_the_real_one() {
        const TICKS: u32 = 160;
        for plot in plots("B2") {
            let speed = plot.picks * 4096.0 / f64::from(TICKS);
            let mut server = server(speed.round() as u32);
            let low = -48;
            plot.each_block(low, |Cell { x, y, z }, state| {
                server.state.world.set_block(x, y, z, state);
            });
            (0..TICKS).for_each(|_| server.state.tick_growth());
            let world = &mut server.state.world;
            let found = plot.compare(low, |Cell { x, y, z }| world.block(x, y, z).unwrap());
            found.unwrap();
        }
    }

    #[test]
    fn what_grew_in_a_tick_is_shown_section_by_section() {
        let mut server = server(600);
        let cane = blocks().default_state("sugar_cane").unwrap();
        let y = server.y;
        for cell in 0..1024 {
            let world = &mut server.state.world;
            world.set_block(cell & 31, y + 20, cell >> 5, cane);
        }
        server.owner.try_iter().for_each(drop);
        server.state.tick_growth();
        let shown: Vec<Vec<u8>> = server.owner.try_iter().collect();
        assert_eq!(shown.len(), 4, "one packet for each section");
        let mut records = 0;
        for payload in shown {
            assert_eq!(packet_id(&payload).unwrap(), SectionBlocksUpdate::ID);
            let update = SectionBlocksUpdate::decode(&payload).unwrap();
            let SectionPos { x, y, z } = update.section;
            for SectionBlockChange {
                x: dx,
                y: dy,
                z: dz,
                state,
            } in update.records
            {
                let [dx, dy, dz] = [dx, dy, dz].map(i32::from);
                let at = [x * 16 + dx, y * 16 + dy, z * 16 + dz];
                assert_eq!(server.state.world.block(at[0], at[1], at[2]), Some(state));
                assert_ne!(state, cane);
                records += 1;
            }
        }
        let world = &mut server.state.world;
        let grown =
            (0..1024).filter(|cell| world.block(cell & 31, y + 20, cell >> 5) != Some(cane));
        assert_eq!(records, grown.count());
    }
}
