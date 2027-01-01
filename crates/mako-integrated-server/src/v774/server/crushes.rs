//! Who stands where something heavy lands.

use super::super::falling::Crush;
use super::{Output, State};

impl State {
    pub(super) fn crush(&mut self, crush: &Crush) {
        let under = self
            .peers
            .iter()
            .filter(|(_, peer)| peer.session.is_under(crush));
        let under: Vec<u64> = under.map(|(id, _)| *id).collect();
        for id in under {
            let Some(peer) = self.peers.get_mut(&id) else {
                continue;
            };
            let mut reply = Output::default();
            if let Err(error) = peer.session.crushed(crush, &mut reply) {
                log::warn!("cannot hurt a player by what falls: {error}");
                continue;
            }
            if reply.woken
                && let Err(error) = peer.session.wake(&mut self.world, &mut reply)
            {
                log::warn!("cannot wake a player who was hurt: {error}");
            }
            let drops = std::mem::take(&mut reply.drops);
            self.reply(id, reply);
            self.spawn_drops(drops);
        }
    }
}
