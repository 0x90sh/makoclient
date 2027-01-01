//! Lets the blocks around the players grow (`v774/growth`) and shows it to them.

use mako_protocol::Packet;
use mako_protocol::v774::play::clientbound::SectionBlocksUpdate;
use mako_protocol::v774::play::{SectionBlockChange, SectionPos};
use mako_protocol::v774::slot::Slot;

use super::State;
use crate::v774::commands::Sky;
use crate::v774::drops::harvest_drop;
use crate::v774::growth::{Cell, darkening};
use crate::v774::items::{BLOCK_PICKUP_DELAY, ItemDrop};
use crate::v774::session::{Output, Phase};

const PLAYER_WIDTH: f64 = 0.6;

impl State {
    pub(super) fn tick_growth(&mut self) {
        let playing = self
            .peers
            .values()
            .filter(|peer| peer.session.phase() == Phase::Play);
        self.growth
            .surround(playing.map(|peer| peer.session.position()));
        let (speed, radius) = (self.config.random_tick_speed, self.config.simulation());
        let sky = match (self.weather.raining(), self.weather.thundering()) {
            (_, true) => Sky::Thunder,
            (true, false) => Sky::Rain,
            (false, false) => Sky::Clear,
        };
        self.growth.raining = sky != Sky::Clear;
        self.growth.darkening = darkening(self.time_of_day, sky);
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
        self.lift();
        self.drop_broken();
    }

    /// Nobody sinks into what was farmland. The real server was recorded to do this for a player in
    /// the tick in which a field is trampled; after a random tick it was not recorded.
    fn lift(&mut self) {
        let mut shown = Vec::new();
        for &cell in &self.growth.raised {
            self.mobs.lift(cell);
            for peer in self.peers.values_mut() {
                let session = &mut peer.session;
                if session.phase() != Phase::Play || session.vitals().dead || session.is_spectator()
                {
                    continue;
                }
                let [x, y, z] = session.position();
                let Some(top) = cell.lifts([x, y, z], PLAYER_WIDTH) else {
                    continue;
                };
                let mut out = Output::default();
                if let Err(error) = session.put_at([x, top, z], None, &mut self.world, &mut out) {
                    log::warn!("cannot lift a player out of the ground: {error}");
                }
                for payload in out.own {
                    let _ = peer.tx.send(payload);
                }
                shown.extend(out.broadcast);
            }
        }
        self.broadcast(&shown);
    }

    fn drop_broken(&mut self) {
        let drops = self.growth.broken.iter().filter_map(|&(at, state)| {
            let (item, count) = harvest_drop(self.config.blocks.short_name(state)?)?;
            let stack = Slot {
                count,
                item_id: i32::from(self.config.items.index(&item)?),
                ..Slot::empty()
            };
            Some(ItemDrop {
                stack,
                position: [at.x, at.y, at.z].map(|v| f64::from(v) + 0.5),
                velocity: [0.0, 0.2, 0.0],
                pickup_delay: BLOCK_PICKUP_DELAY,
            })
        });
        let drops = drops.collect();
        self.spawn_drops(drops);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use mako_protocol::packet::packet_id;
    use mako_protocol::v774::play::clientbound::SyncPosition;
    use mako_world_v774::ItemRegistry;

    use super::super::hostile_tests::{OWNER, Server};
    use super::*;
    use crate::v774::growth::plots::{self, blocks, plots};
    use crate::v774::mobs::MobKind;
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

    #[test]
    fn who_stands_on_farmland_is_on_top_of_the_dirt_it_becomes() {
        let mut server = server(20_000);
        let (ground, top) = (server.y - 1, f64::from(server.y));
        let dry = plots::state("farmland[moisture=0]");
        server.state.world.set_block(20, ground, 20, dry);
        let feet = top - 1.0 / 16.0;
        // The sheep only reaches over the edge.
        let mobs = [(MobKind::Cow, 20.5), (MobKind::Sheep, 21.3)]
            .map(|(kind, x)| server.state.mobs.spawn(kind, [x, feet, 20.5], 0.0).0);
        let state = &mut server.state;
        let mut out = Output::default();
        let peer = state.peers.get_mut(&OWNER).unwrap();
        peer.session
            .put_at([20.2, feet, 20.7], None, &mut state.world, &mut out)
            .unwrap();
        server.owner.try_iter().for_each(drop);
        while server.state.world.block(20, ground, 20) == Some(dry) {
            server.state.tick_growth();
        }
        // Grass may have spread onto the dirt in the same tick.
        let now = server.state.world.block(20, ground, 20).unwrap();
        assert!(["dirt", "grass_block"].contains(&blocks().short_name(now).unwrap()));
        let sent: Vec<Vec<u8>> = server.owner.try_iter().collect();
        let sent: Vec<SyncPosition> = sent
            .iter()
            .filter(|payload| packet_id(payload).unwrap() == SyncPosition::ID)
            .map(|payload| SyncPosition::decode(payload).unwrap())
            .collect();
        assert_eq!(sent.len(), 1, "the client hears of it once");
        assert_eq!(sent[0].position, [20.2, top, 20.7]);
        assert_eq!(
            server.state.peers[&OWNER].session.position(),
            [20.2, top, 20.7]
        );
        for _ in 0..60 {
            for &mob in &mobs {
                let y = server.state.mobs.get(mob).unwrap().position[1];
                assert!(y >= top, "mob {mob} is in the ground: {y}, {top}");
            }
            server.state.tick_mobs();
        }
    }

    #[test]
    fn only_who_has_the_feet_in_the_cell_is_lifted() {
        let cell = Cell {
            x: 3,
            y: -61,
            z: -2,
        };
        for (feet, lifted) in [
            ([3.5, -60.0625, -1.5], true),
            ([2.8, -60.0625, -1.5], true),
            ([3.5, -60.0625, -0.8], true),
            ([2.7, -60.0625, -1.5], false),
            ([3.5, -60.0625, -0.7], false),
            ([3.5, -60.0, -1.5], false),
            ([3.5, -61.5, -1.5], false),
        ] {
            let found = cell.lifts(feet, PLAYER_WIDTH);
            assert_eq!(found, lifted.then_some(-60.0), "{feet:?}");
        }
    }

    #[test]
    fn a_cactus_that_finds_no_room_becomes_an_item() {
        let items = br#"{"minecraft:air": {}, "minecraft:cactus": {"components": {"minecraft:max_stack_size": 64}}}"#;
        let mut server = Server::new(ServerConfig {
            blocks: Arc::new(blocks().clone()),
            items: Arc::new(ItemRegistry::from_items_report(items).unwrap()),
            view_distance: 2,
            // One pick at most can hit it in a tick.
            random_tick_speed: 1,
            ..ServerConfig::default()
        });
        let y = server.y + 20;
        let state = |text| crate::v774::growth::plots::state(text);
        let world = &mut server.state.world;
        world.set_block(20, y, 20, state("cactus[age=15]"));
        world.set_block(21, y + 1, 20, state("stone"));
        let before = server.state.items.len();
        while server.state.items.len() == before {
            server.state.tick_growth();
        }
        assert_eq!(server.state.items.len(), before + 1);
        let world = &mut server.state.world;
        assert_eq!(world.block(20, y, 20), Some(state("cactus[age=0]")));
        assert_eq!(world.block(20, y + 1, 20), Some(0));
    }
}
