//! What players hear of each other: who is in the world, who comes and goes, and what everybody
//! looks like. A real host tells it the same way (Oracle traces run 52754128808).

use mako_protocol::packet::Packet;
use mako_protocol::v774::configuration::serverbound::ClientInformation;
use mako_protocol::v774::entities::LpVec3;
use mako_protocol::v774::entities::clientbound::{PlayerInfoEntry, PlayerInfoUpdate, SpawnEntity};
use mako_protocol::v774::metadata::clientbound::SetEntityData;
use mako_protocol::v774::metadata::{EntityDataEntry, EntityDataValue};
use mako_protocol::v774::nbt::Nbt;
use mako_protocol::v774::play::clientbound::SystemChat;

use super::{State, angle_byte};
use crate::v774::commands::{string, tr};
use crate::v774::session::{Phase, Session};

/// All eight fields of an entry: that is how a player gets into the list.
const WHOLE_ENTRY: u8 = 0xff;
/// Where a player's entity data has the main hand and the shown parts of the skin.
const DATA_MAIN_HAND: u8 = 15;
const DATA_SKIN_PARTS: u8 = 16;
/// The hat among the parts of a skin (Wiki: "Java Edition protocol/Packets", Client Information).
const PART_HAT: u8 = 0x40;

/// How a player wants to be seen. The default is what a client assumes when it hears nothing.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Looks {
    skin_parts: u8,
    left_handed: bool,
}

impl Looks {
    pub(in crate::v774) fn of(info: &ClientInformation) -> Self {
        Self {
            skin_parts: info.skin_parts,
            left_handed: info.main_hand == 0,
        }
    }
}

fn entry(session: &Session) -> PlayerInfoEntry {
    PlayerInfoEntry {
        uuid: session.uuid(),
        name: Some(session.name().to_owned()),
        properties: session.properties().to_vec(),
        chat_session: None,
        game_mode: Some(session.mode().id().into()),
        listed: Some(true),
        latency: Some(0),
        display_name: None,
        list_order: Some(0),
        show_hat: Some(session.looks().skin_parts & PART_HAT != 0),
    }
}

fn info(entries: Vec<PlayerInfoEntry>) -> Option<Vec<u8>> {
    let actions = WHOLE_ENTRY;
    (PlayerInfoUpdate { actions, entries }).encode().ok()
}

/// What is different about a player's looks since `before`.
fn looks(session: &Session, before: Looks) -> Option<Vec<u8>> {
    let now = session.looks();
    let hand = EntityDataEntry {
        index: DATA_MAIN_HAND,
        value: EntityDataValue::HumanoidArm(i32::from(!now.left_handed)),
    };
    let skin = EntityDataEntry {
        index: DATA_SKIN_PARTS,
        value: EntityDataValue::Byte(now.skin_parts.cast_signed()),
    };
    let mut entries = Vec::new();
    entries.extend((now.left_handed != before.left_handed).then_some(hand));
    entries.extend((now.skin_parts != before.skin_parts).then_some(skin));
    if entries.is_empty() {
        return None;
    }
    let entity_id = session.entity_id();
    (SetEntityData { entity_id, entries }).encode().ok()
}

/// The packets that put a player into the world of another.
fn spawn(session: &Session, kind: i32) -> impl Iterator<Item = Vec<u8>> {
    let entity = (SpawnEntity {
        entity_id: session.entity_id(),
        uuid: session.uuid(),
        kind,
        position: session.position(),
        velocity: LpVec3([0.0; 3]),
        pitch: angle_byte(session.pitch()),
        yaw: angle_byte(session.yaw()),
        head_yaw: angle_byte(session.yaw()),
        data: 0,
    })
    .encode()
    .ok();
    entity.into_iter().chain(looks(session, Looks::default()))
}

/// The yellow line about somebody who comes or goes.
pub(super) fn line(key: &str, session: &Session) -> Option<Vec<u8>> {
    let mut content = tr(key, vec![session.chat_name()]);
    if let Nbt::Compound(parts) = &mut content {
        parts.push(("color".to_owned(), string("yellow")));
    }
    let action_bar = false;
    (SystemChat {
        content,
        action_bar,
    })
    .encode()
    .ok()
}

impl State {
    pub(super) fn announce_join(&mut self, id: u64) {
        let player = self.config.entity_ids().player;
        let others = || {
            let playing = |session: &&Session| session.phase() == Phase::Play;
            let others = self.peers.iter().filter(|(other, _)| **other != id);
            others.map(|(_, peer)| &peer.session).filter(playing)
        };
        let Some(joiner) = self.peers.get(&id).map(|peer| &peer.session) else {
            return;
        };
        let mut own: Vec<Vec<u8>> = Vec::new();
        own.extend(info(others().map(entry).collect()));
        own.extend(info(vec![entry(joiner)]));
        own.extend(others().flat_map(|other| spawn(other, player)));
        own.extend(self.items.announce());
        own.extend(self.mobs.announce());

        let mut about: Vec<Vec<u8>> = Vec::new();
        about.extend(line("multiplayer.player.joined", joiner));
        about.extend(info(vec![entry(joiner)]));
        about.extend(spawn(joiner, player));
        self.broadcast_except(id, &about);

        if let Some(joiner) = self.peers.get_mut(&id) {
            for payload in own {
                let _ = joiner.tx.send(payload);
            }
            joiner.announced = true;
            joiner.told_looks = joiner.session.looks();
            joiner.last_pos = joiner.session.position();
            joiner.last_yaw = angle_byte(joiner.session.yaw());
            joiner.last_pitch = angle_byte(joiner.session.pitch());
        }
    }

    /// Tells whose looks changed since the last tick.
    pub(super) fn tell_looks(&mut self) {
        let mut changes = Vec::new();
        for (id, peer) in &mut self.peers {
            let before = std::mem::replace(&mut peer.told_looks, peer.session.looks());
            if peer.announced {
                changes.extend(looks(&peer.session, before).map(|payload| (*id, payload)));
            }
        }
        for (id, payload) in changes {
            self.broadcast_except(id, &[payload]);
        }
    }
}
