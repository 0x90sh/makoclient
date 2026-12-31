//! What the server sends when mobs and other players of a scene die, in the picture tool, which has no
//! server. The packets and their ticks are those of `1.21.11-shots-dying` (oracle run 52849102119).

use mako_protocol::v774::PlayEvent;
use mako_protocol::v774::entities::clientbound::{EntityEvent, RemoveEntities};
use mako_protocol::v774::hud::clientbound::DamageEvent;
use mako_protocol::v774::metadata::clientbound::SetEntityData;
use mako_protocol::v774::metadata::{EntityDataEntry, EntityDataValue};
use mako_protocol::v774::slot::Slot;
use mako_protocol::v774::slot::clientbound::SetEquipment;

/// How long after the command the client hears of it, and how long after that the body goes.
const HEARD: u32 = 1;
const LIES: u32 = 19;
const POSE: u8 = 6;
const POSE_DYING: i32 = 7;
const HEALTH: u8 = 9;
const DIES: i8 = 3;
const PUFF: i8 = 60;
const EQUIPMENT_SLOTS: u8 = 6;

struct Body {
    id: i32,
    player: bool,
    dies: u32,
    goes: u32,
}

#[derive(Default)]
pub struct Deaths(Vec<Body>);

impl Deaths {
    /// `goes`: the tick the server takes the body away, if the recording has another one than usual.
    pub fn kill(&mut self, id: i32, player: bool, tick: u32, goes: Option<u32>) {
        let dies = tick + HEARD;
        self.0.push(Body {
            id,
            player,
            dies,
            goes: goes.unwrap_or(dies + LIES),
        });
    }

    pub fn advance(&mut self, tick: u32, out: &mut Vec<PlayEvent>) {
        for body in self.0.iter_mut().filter(|body| body.dies <= tick) {
            body.dies = u32::MAX;
            die(body, out);
        }
        for body in self.0.extract_if(.., |body| body.goes <= tick) {
            out.push(PlayEvent::EntityEvent(EntityEvent {
                entity_id: body.id,
                status: PUFF,
            }));
            out.push(PlayEvent::RemoveEntities(RemoveEntities {
                entity_ids: vec![body.id],
            }));
        }
    }
}

fn die(body: &Body, out: &mut Vec<PlayEvent>) {
    let entity_id = body.id;
    out.push(PlayEvent::DamageEvent(Box::new(DamageEvent {
        entity_id,
        source_type_id: 0,
        source_cause_id: None,
        source_direct_id: None,
        source_position: None,
    })));
    out.push(PlayEvent::EntityEvent(EntityEvent {
        entity_id,
        status: DIES,
    }));
    let health = EntityDataEntry {
        index: HEALTH,
        value: EntityDataValue::Float(0.0),
    };
    let pose = EntityDataEntry {
        index: POSE,
        value: EntityDataValue::Pose(POSE_DYING),
    };
    let entries = if body.player {
        // Everything it wore and held flies away.
        out.push(PlayEvent::SetEquipment(SetEquipment {
            entity_id,
            slots: (0..EQUIPMENT_SLOTS)
                .map(|slot| (slot, Slot::empty()))
                .collect(),
        }));
        vec![health]
    } else {
        vec![pose, health]
    };
    out.push(PlayEvent::SetEntityData(SetEntityData {
        entity_id,
        entries,
    }));
}

/// The tag in `kill @e[tag=<tag>]`, and the tick after `until=` behind it.
pub fn killed(command: &str) -> Option<(&str, Option<u32>)> {
    let (tag, rest) = command.strip_prefix("kill @e[tag=")?.split_once(']')?;
    let until = rest.trim().strip_prefix("until=");
    Some((tag, until.and_then(|tick| tick.parse().ok())))
}

/// Replaces the `{tag}` in a packet's hex by the entity's id.
pub fn with_id(hex: &str, id: impl Fn(&str) -> Option<i32>) -> Option<String> {
    let (tag, rest) = hex.strip_prefix('{')?.split_once('}')?;
    let mut left = id(tag)? as u32;
    let mut out = String::new();
    loop {
        let byte = left & 0x7f;
        left >>= 7;
        let more = if left == 0 { 0 } else { 0x80 };
        out.push_str(&format!("{:02x}", byte | more));
        if left == 0 {
            return Some(out + rest);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_body_dies_a_tick_after_the_command_and_lies_for_nineteen() {
        let mut deaths = Deaths::default();
        deaths.kill(5, false, 30, None);
        let mut seen = Vec::new();
        for tick in 30..=60 {
            let mut out = Vec::new();
            deaths.advance(tick, &mut out);
            seen.extend((!out.is_empty()).then_some((tick, out.len())));
        }
        assert_eq!(seen, [(31, 3), (50, 2)]);
    }

    #[test]
    fn commands_and_tags_are_read() {
        assert_eq!(killed("kill @e[tag=d]"), Some(("d", None)));
        assert_eq!(killed("kill @e[tag=d] until=60"), Some(("d", Some(60))));
        assert_eq!(killed("kill @p"), None);
        let id = |tag: &str| (tag == "a").then_some(300);
        assert_eq!(with_id("{a}09ff", id).as_deref(), Some("ac0209ff"));
        assert_eq!(with_id("{b}09ff", id), None);
    }
}
