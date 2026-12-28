//! What the players of a world see of each other beside the way they walk: how they stand, what they
//! hold and wear, their arm swings, and what they say. Recorded from the real server with a second
//! player (`1.21.11-players-seen`, run 52365120048).

use mako_protocol::packet::Packet;
use mako_protocol::v774::entities::clientbound::{self as ent_cb, EntityEvent};
use mako_protocol::v774::hud::clientbound::{BlockDestruction, PlayerChat};
use mako_protocol::v774::hud::{ChatTypeBound, ChatTypeHolder, FilterMask};
use mako_protocol::v774::metadata::clientbound::SetEntityData;
use mako_protocol::v774::metadata::{EntityDataEntry, EntityDataValue};
use mako_protocol::v774::nbt::Nbt;
use mako_protocol::v774::play::BlockPos;
use mako_protocol::v774::play::clientbound::SystemChat;
use mako_protocol::v774::slot::Slot;
use mako_protocol::v774::slot::clientbound::SetEquipment;

use super::{Phase, Session, State, info_payload, spawn_payload};
use crate::save::now_ms;

const DATA_FLAGS: u8 = 0;
const DATA_POSE: u8 = 6;
const DATA_HEALTH: u8 = 9;
const DATA_SKIN_PARTS: u8 = 16;
const POSE_STANDING: i32 = 0;
const POSE_CROUCHING: i32 = 5;
/// The fire comes with the hazards, see `Session::environment_tick`.
const FLAG_BURNING: u8 = 0x01;
/// The menu slot shown in each equipment slot after the main hand: other hand, feet, legs, chest, head.
const WORN: [usize; 5] = [45, 8, 7, 6, 5];
const EVENT_POOF: i8 = 60;
/// A dead player is gone for the others after this many ticks.
const DEAD_TICKS: u32 = 20;
const CHAT_TYPE_CHAT: i32 = 0;
const NO_CRACKS: i8 = -1;

/// What the others were last told about a player.
#[derive(Debug, Clone, PartialEq, Default)]
pub(super) struct Told {
    flags: u8,
    pose: i32,
    health: f32,
    skin_parts: u8,
    equipment: [Slot; 6],
    cracks: Option<(BlockPos, i8)>,
    dead_ticks: u32,
}

fn pose(session: &Session) -> i32 {
    if session.is_sneaking() {
        POSE_CROUCHING
    } else {
        POSE_STANDING
    }
}

fn shown(session: &Session, slot: usize) -> &Slot {
    let inventory = session.inventory();
    let menu = match slot.checked_sub(1) {
        Some(worn) => WORN[worn],
        None => 36 + inventory.held_slot as usize,
    };
    &inventory.player_slots[menu]
}

impl Told {
    /// Everything that is not as it is without a word about it, for somebody who sees the player for the
    /// first time.
    pub fn all(&mut self, session: &Session) -> Vec<Vec<u8>> {
        *self = Self {
            cracks: self.cracks,
            dead_ticks: self.dead_ticks,
            ..Self::default()
        };
        self.news(session)
    }

    /// What changed since the others were told the last time.
    pub fn news(&mut self, session: &Session) -> Vec<Vec<u8>> {
        let mut entries = Vec::new();
        let mut tell = |index, value| entries.push(EntityDataEntry { index, value });
        let flags = session.flags();
        if (flags ^ self.flags) & !FLAG_BURNING != 0 {
            tell(DATA_FLAGS, EntityDataValue::Byte(flags as i8));
        }
        self.flags = flags;
        // Lying down and getting up say their pose themselves.
        if !session.is_sleeping() {
            let pose = pose(session);
            if pose != self.pose {
                tell(DATA_POSE, EntityDataValue::Pose(pose));
            }
            self.pose = pose;
        }
        let health = session.vitals().health;
        if health != self.health {
            tell(DATA_HEALTH, EntityDataValue::Float(health));
            self.health = health;
        }
        let parts = session.skin_parts();
        if parts != self.skin_parts {
            tell(DATA_SKIN_PARTS, EntityDataValue::Byte(parts as i8));
            self.skin_parts = parts;
        }
        let entity_id = session.entity_id();
        let mut payloads = Vec::new();
        if !entries.is_empty() {
            payloads.extend(SetEntityData { entity_id, entries }.encode());
        }
        let mut slots = Vec::new();
        for (slot, told) in self.equipment.iter_mut().enumerate() {
            let now = shown(session, slot);
            if now != told {
                told.clone_from(now);
                slots.push((slot as u8, told.clone()));
            }
        }
        if !slots.is_empty() {
            payloads.extend(SetEquipment { entity_id, slots }.encode());
        }
        payloads
    }

    /// The cracks in the block the player digs, when they are not as they were.
    fn crack(&mut self, entity_id: i32, now: Option<(BlockPos, i8)>) -> Vec<Vec<u8>> {
        if now == self.cracks {
            return Vec::new();
        }
        let before = std::mem::replace(&mut self.cracks, now);
        let healed = before
            .filter(|(pos, _)| now.is_none_or(|(at, _)| at != *pos))
            .map(|(pos, _)| (pos, NO_CRACKS));
        healed
            .into_iter()
            .chain(now)
            .filter_map(|(location, stage)| {
                let packet = BlockDestruction {
                    entity_id,
                    location,
                    stage,
                };
                packet.encode().ok()
            })
            .collect()
    }

    /// One tick of a dead player: the others see it lie there and then vanish. Whoever came back is a new
    /// entity for them.
    fn dead_tick(&mut self, session: &Session) -> Vec<Vec<u8>> {
        let entity_id = session.entity_id();
        let gone = ent_cb::RemoveEntities {
            entity_ids: vec![entity_id],
        };
        let before = self.dead_ticks;
        let mut payloads = Vec::new();
        if session.vitals().dead {
            self.dead_ticks = before.saturating_add(1);
            if self.dead_ticks == DEAD_TICKS {
                let poof = EntityEvent {
                    entity_id,
                    status: EVENT_POOF,
                };
                payloads.extend(poof.encode());
                payloads.extend(gone.encode());
            }
        } else if before > 0 {
            self.dead_ticks = 0;
            if before < DEAD_TICKS {
                payloads.extend(gone.encode());
            }
            payloads.extend(spawn_payload(session));
            payloads.extend(self.all(session));
        }
        payloads
    }

    /// The others don't have this player in their world at the moment.
    pub fn gone(&self) -> bool {
        self.dead_ticks >= DEAD_TICKS
    }
}

impl State {
    /// Everybody else who plays hears about what changed in how a player looks.
    pub(super) fn tick_looks(&mut self) {
        let mut news: Vec<(u64, Vec<Vec<u8>>)> = Vec::new();
        for (id, peer) in &mut self.peers {
            if !peer.announced || peer.session.phase() != Phase::Play {
                continue;
            }
            let mut payloads = peer.told.dead_tick(&peer.session);
            if !peer.told.gone() {
                payloads.extend(peer.told.news(&peer.session));
            }
            let cracks = peer.session.cracks(&mut self.world);
            payloads.extend(peer.told.crack(peer.session.entity_id(), cracks));
            if !payloads.is_empty() {
                news.push((*id, payloads));
            }
        }
        for (id, payloads) in news {
            self.broadcast_except(id, &payloads);
        }
    }

    /// Who comes in sees everybody who is here, and they see the one who comes.
    pub(super) fn announce_players(&mut self, id: u64) -> Vec<Vec<u8>> {
        let mut here = Vec::new();
        for (other, peer) in &mut self.peers {
            if *other == id || peer.session.phase() != Phase::Play {
                continue;
            }
            here.extend(info_payload(&peer.session));
            if !peer.told.gone() {
                here.extend(spawn_payload(&peer.session));
                here.extend(peer.told.clone().all(&peer.session));
            }
        }
        let Some(joiner) = self.peers.get_mut(&id) else {
            return here;
        };
        let mut about: Vec<Vec<u8>> = Vec::new();
        about.extend(info_payload(&joiner.session));
        about.extend(spawn_payload(&joiner.session));
        about.extend(joiner.told.all(&joiner.session));
        let name = joiner.session.chat_name();
        about.extend(line("multiplayer.player.joined", name));
        self.broadcast_except(id, &about);
        here
    }

    /// A line of chat reaches everybody, also the one who typed it, without a signature.
    pub(super) fn say(&mut self, id: u64, said: String) {
        let Some(peer) = self.peers.get(&id) else {
            return;
        };
        let mut packet = PlayerChat {
            global_index: 0,
            sender: peer.session.uuid(),
            index: 0,
            signature: None,
            plain_message: said,
            timestamp: now_ms(),
            salt: 0,
            previous_messages: Vec::new(),
            unsigned_content: None,
            filter_mask: FilterMask::PassThrough,
            chat_type: ChatTypeBound {
                chat_type: ChatTypeHolder::Registry(CHAT_TYPE_CHAT),
                name: peer.session.chat_name(),
                target_name: None,
            },
        };
        for peer in self.peers.values_mut() {
            if peer.session.phase() != Phase::Play {
                continue;
            }
            packet.global_index = peer.chat_index;
            peer.chat_index = peer.chat_index.wrapping_add(1);
            if let Ok(payload) = packet.encode() {
                let _ = peer.tx.send(payload);
            }
        }
    }
}

pub(super) fn left(session: &Session) -> Option<Vec<u8>> {
    line("multiplayer.player.left", session.chat_name())
}

/// A yellow line about a player who comes or goes.
fn line(key: &str, name: Nbt) -> Option<Vec<u8>> {
    SystemChat {
        content: Nbt::Compound(vec![
            ("translate".into(), Nbt::String(key.into())),
            ("color".into(), Nbt::String("yellow".into())),
            ("with".into(), Nbt::List(vec![name])),
        ]),
        action_bar: false,
    }
    .encode()
    .ok()
}
