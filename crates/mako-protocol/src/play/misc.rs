use std::io::Read;

use crate::codec::{
    MAX_STRING_CHARS, Position, read_byte_array, read_f64, read_i8, read_i32, read_position,
    read_string, read_u8, read_var_int, read_var_long, write_byte_array, write_f64, write_i8,
    write_i32, write_position, write_string, write_u8, write_var_int, write_var_long,
};
use crate::error::{Error, Result};
use crate::nbt::{self, Nbt};
use crate::packet::Packet;

pub const MAX_MAP_ICONS: usize = 1 << 12;
pub const MAX_MAP_DATA: usize = 128 * 128;

fn read_count<R: Read>(r: &mut R, max: usize) -> Result<usize> {
    let count = read_var_int(r)?;
    let count = usize::try_from(count).map_err(|_| Error::NegativeLength(i64::from(count)))?;
    if count > max {
        return Err(Error::TooManyEntries { len: count, max });
    }
    Ok(count)
}

fn write_count(out: &mut Vec<u8>, len: usize, max: usize) -> Result<()> {
    if len > max {
        return Err(Error::TooManyEntries { len, max });
    }
    write_var_int(out, len as i32);
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UseBed {
    pub entity_id: i32,
    pub position: Position,
}

impl Packet for UseBed {
    const ID: i32 = 0x0a;

    fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
        write_var_int(out, self.entity_id);
        write_position(out, self.position);
        Ok(())
    }

    fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
        Ok(Self {
            entity_id: read_var_int(r)?,
            position: read_position(r)?,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CollectItem {
    pub collected_id: i32,
    pub collector_id: i32,
}

impl Packet for CollectItem {
    const ID: i32 = 0x0d;

    fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
        write_var_int(out, self.collected_id);
        write_var_int(out, self.collector_id);
        Ok(())
    }

    fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
        Ok(Self {
            collected_id: read_var_int(r)?,
            collector_id: read_var_int(r)?,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EntityIdle {
    pub entity_id: i32,
}

impl Packet for EntityIdle {
    const ID: i32 = 0x14;

    fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
        write_var_int(out, self.entity_id);
        Ok(())
    }

    fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
        Ok(Self {
            entity_id: read_var_int(r)?,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MapIcon {
    pub direction_and_type: u8,
    pub x: i8,
    pub z: i8,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MapPatch {
    pub columns: u8,
    pub rows: u8,
    pub x: u8,
    pub z: u8,
    pub data: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Map {
    pub item_damage: i32,
    pub scale: i8,
    pub icons: Vec<MapIcon>,
    pub patch: Option<MapPatch>,
}

impl Packet for Map {
    const ID: i32 = 0x34;

    fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
        write_var_int(out, self.item_damage);
        write_i8(out, self.scale);
        write_count(out, self.icons.len(), MAX_MAP_ICONS)?;
        for icon in &self.icons {
            write_u8(out, icon.direction_and_type);
            write_i8(out, icon.x);
            write_i8(out, icon.z);
        }
        match &self.patch {
            Some(patch) if patch.columns > 0 => {
                write_u8(out, patch.columns);
                write_u8(out, patch.rows);
                write_u8(out, patch.x);
                write_u8(out, patch.z);
                write_byte_array(out, &patch.data, MAX_MAP_DATA)
            }
            _ => {
                write_u8(out, 0);
                Ok(())
            }
        }
    }

    fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
        let item_damage = read_var_int(r)?;
        let scale = read_i8(r)?;
        let count = read_count(r, MAX_MAP_ICONS)?;
        let mut icons = Vec::with_capacity(count.min(64));
        for _ in 0..count {
            icons.push(MapIcon {
                direction_and_type: read_u8(r)?,
                x: read_i8(r)?,
                z: read_i8(r)?,
            });
        }
        let columns = read_u8(r)?;
        let patch = if columns > 0 {
            Some(MapPatch {
                columns,
                rows: read_u8(r)?,
                x: read_u8(r)?,
                z: read_u8(r)?,
                data: read_byte_array(r, MAX_MAP_DATA)?,
            })
        } else {
            None
        };
        Ok(Self {
            item_damage,
            scale,
            icons,
            patch,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SignEditorOpen {
    pub position: Position,
}

impl Packet for SignEditorOpen {
    const ID: i32 = 0x36;

    fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
        write_position(out, self.position);
        Ok(())
    }

    fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
        Ok(Self {
            position: read_position(r)?,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ServerDifficulty {
    pub difficulty: u8,
}

impl Packet for ServerDifficulty {
    const ID: i32 = 0x41;

    fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
        write_u8(out, self.difficulty);
        Ok(())
    }

    fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
        Ok(Self {
            difficulty: read_u8(r)?,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CombatEvent {
    EnterCombat,
    EndCombat {
        duration: i32,
        entity_id: i32,
    },
    EntityDead {
        player_id: i32,
        entity_id: i32,
        message: String,
    },
}

impl Packet for CombatEvent {
    const ID: i32 = 0x42;

    fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
        match self {
            Self::EnterCombat => write_var_int(out, 0),
            Self::EndCombat {
                duration,
                entity_id,
            } => {
                write_var_int(out, 1);
                write_var_int(out, *duration);
                write_i32(out, *entity_id);
            }
            Self::EntityDead {
                player_id,
                entity_id,
                message,
            } => {
                write_var_int(out, 2);
                write_var_int(out, *player_id);
                write_i32(out, *entity_id);
                write_string(out, message, MAX_STRING_CHARS)?;
            }
        }
        Ok(())
    }

    fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
        Ok(match read_var_int(r)? {
            0 => Self::EnterCombat,
            1 => Self::EndCombat {
                duration: read_var_int(r)?,
                entity_id: read_i32(r)?,
            },
            2 => Self::EntityDead {
                player_id: read_var_int(r)?,
                entity_id: read_i32(r)?,
                message: read_string(r, MAX_STRING_CHARS)?,
            },
            value => {
                return Err(Error::InvalidAction {
                    what: "combat event",
                    value,
                });
            }
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Camera {
    pub entity_id: i32,
}

impl Packet for Camera {
    const ID: i32 = 0x43;

    fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
        write_var_int(out, self.entity_id);
        Ok(())
    }

    fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
        Ok(Self {
            entity_id: read_var_int(r)?,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum WorldBorder {
    SetSize {
        diameter: f64,
    },
    LerpSize {
        old_diameter: f64,
        new_diameter: f64,
        speed: i64,
    },
    SetCenter {
        x: f64,
        z: f64,
    },
    Initialize {
        x: f64,
        z: f64,
        old_diameter: f64,
        new_diameter: f64,
        speed: i64,
        portal_teleport_boundary: i32,
        warning_time: i32,
        warning_blocks: i32,
    },
    SetWarningTime(i32),
    SetWarningBlocks(i32),
}

impl Packet for WorldBorder {
    const ID: i32 = 0x44;

    fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
        match *self {
            Self::SetSize { diameter } => {
                write_var_int(out, 0);
                write_f64(out, diameter);
            }
            Self::LerpSize {
                old_diameter,
                new_diameter,
                speed,
            } => {
                write_var_int(out, 1);
                write_f64(out, old_diameter);
                write_f64(out, new_diameter);
                write_var_long(out, speed);
            }
            Self::SetCenter { x, z } => {
                write_var_int(out, 2);
                write_f64(out, x);
                write_f64(out, z);
            }
            Self::Initialize {
                x,
                z,
                old_diameter,
                new_diameter,
                speed,
                portal_teleport_boundary,
                warning_time,
                warning_blocks,
            } => {
                write_var_int(out, 3);
                write_f64(out, x);
                write_f64(out, z);
                write_f64(out, old_diameter);
                write_f64(out, new_diameter);
                write_var_long(out, speed);
                write_var_int(out, portal_teleport_boundary);
                write_var_int(out, warning_time);
                write_var_int(out, warning_blocks);
            }
            Self::SetWarningTime(time) => {
                write_var_int(out, 4);
                write_var_int(out, time);
            }
            Self::SetWarningBlocks(blocks) => {
                write_var_int(out, 5);
                write_var_int(out, blocks);
            }
        }
        Ok(())
    }

    fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
        Ok(match read_var_int(r)? {
            0 => Self::SetSize {
                diameter: read_f64(r)?,
            },
            1 => Self::LerpSize {
                old_diameter: read_f64(r)?,
                new_diameter: read_f64(r)?,
                speed: read_var_long(r)?,
            },
            2 => Self::SetCenter {
                x: read_f64(r)?,
                z: read_f64(r)?,
            },
            3 => Self::Initialize {
                x: read_f64(r)?,
                z: read_f64(r)?,
                old_diameter: read_f64(r)?,
                new_diameter: read_f64(r)?,
                speed: read_var_long(r)?,
                portal_teleport_boundary: read_var_int(r)?,
                warning_time: read_var_int(r)?,
                warning_blocks: read_var_int(r)?,
            },
            4 => Self::SetWarningTime(read_var_int(r)?),
            5 => Self::SetWarningBlocks(read_var_int(r)?),
            value => {
                return Err(Error::InvalidAction {
                    what: "world border action",
                    value,
                });
            }
        })
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct UpdateEntityNbt {
    pub entity_id: i32,
    pub tag: Option<Nbt>,
}

impl Packet for UpdateEntityNbt {
    const ID: i32 = 0x49;

    fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
        write_var_int(out, self.entity_id);
        nbt::write_root(out, self.tag.as_ref());
        Ok(())
    }

    fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
        Ok(Self {
            entity_id: read_var_int(r)?,
            tag: nbt::read_root(r)?,
        })
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::play::ClientboundPacket;

    fn round_trip<P: Packet + PartialEq + std::fmt::Debug>(packet: P) -> Vec<u8> {
        let bytes = packet.encode().unwrap();
        assert_eq!(P::decode(&bytes).unwrap(), packet);
        crate::mutation::packet::<P>(&bytes);
        for len in 1..bytes.len() {
            assert!(P::decode(&bytes[..len]).is_err(), "{packet:?} cut at {len}");
        }
        let mut trailing = bytes.clone();
        trailing.push(0);
        assert!(matches!(P::decode(&trailing), Err(Error::TrailingBytes(1))));
        bytes
    }

    const AT: Position = Position {
        x: -30,
        y: 64,
        z: 1000,
    };

    #[test]
    fn small_packets_match_hand_built_bytes() {
        let bed = round_trip(UseBed {
            entity_id: 300,
            position: AT,
        });
        let mut expected = vec![0x0a, 0xac, 0x02];
        crate::codec::write_position(&mut expected, AT);
        assert_eq!(bed, expected);
        assert_eq!(
            round_trip(CollectItem {
                collected_id: 5,
                collector_id: 128,
            }),
            vec![0x0d, 5, 0x80, 0x01]
        );
        assert_eq!(round_trip(EntityIdle { entity_id: 9 }), vec![0x14, 9]);
        assert_eq!(
            round_trip(ServerDifficulty { difficulty: 3 }),
            vec![0x41, 3]
        );
        assert_eq!(round_trip(Camera { entity_id: 1 }), vec![0x43, 1]);
        let sign = round_trip(SignEditorOpen { position: AT });
        assert_eq!(sign.len(), 9);
        assert_eq!(sign[0], 0x36);
    }

    #[test]
    fn map_with_and_without_a_patch() {
        let icons = vec![
            MapIcon {
                direction_and_type: 0x12,
                x: -128,
                z: 127,
            },
            MapIcon {
                direction_and_type: 0,
                x: 0,
                z: 0,
            },
        ];
        let empty = round_trip(Map {
            item_damage: 2,
            scale: 0,
            icons: Vec::new(),
            patch: None,
        });
        assert_eq!(empty, vec![0x34, 2, 0, 0, 0]);
        let bytes = round_trip(Map {
            item_damage: 7,
            scale: 4,
            icons,
            patch: Some(MapPatch {
                columns: 2,
                rows: 1,
                x: 10,
                z: 20,
                data: vec![34, 35],
            }),
        });
        assert_eq!(
            bytes,
            vec![
                0x34, 7, 4, 2, 0x12, 0x80, 0x7f, 0, 0, 0, 2, 1, 10, 20, 2, 34, 35
            ]
        );
        let mut huge = vec![0x34, 0, 0];
        crate::codec::write_var_int(&mut huge, i32::MAX);
        assert!(matches!(
            Map::decode(&huge),
            Err(Error::TooManyEntries { .. })
        ));
        let mut big_patch = vec![0x34, 0, 0, 0, 128, 128, 0, 0];
        crate::codec::write_var_int(&mut big_patch, (MAX_MAP_DATA + 1) as i32);
        assert!(matches!(
            Map::decode(&big_patch),
            Err(Error::ArrayTooLong { .. })
        ));
    }

    #[test]
    fn combat_events() {
        assert_eq!(round_trip(CombatEvent::EnterCombat), vec![0x42, 0]);
        assert_eq!(
            round_trip(CombatEvent::EndCombat {
                duration: 40,
                entity_id: -1,
            }),
            vec![0x42, 1, 40, 0xff, 0xff, 0xff, 0xff]
        );
        let dead = round_trip(CombatEvent::EntityDead {
            player_id: 3,
            entity_id: 4,
            message: "{\"text\":\"x\"}".into(),
        });
        assert_eq!(&dead[..8], &[0x42, 2, 3, 0, 0, 0, 4, 12]);
        assert!(matches!(
            CombatEvent::decode(&[0x42, 3]),
            Err(Error::InvalidAction { value: 3, .. })
        ));
    }

    #[test]
    fn world_border_actions() {
        let size = round_trip(WorldBorder::SetSize { diameter: 1.0 });
        assert_eq!(size, vec![0x44, 0, 0x3f, 0xf0, 0, 0, 0, 0, 0, 0]);
        round_trip(WorldBorder::LerpSize {
            old_diameter: 100.0,
            new_diameter: 50.0,
            speed: 60_000,
        });
        round_trip(WorldBorder::SetCenter { x: -0.5, z: 12.5 });
        round_trip(WorldBorder::Initialize {
            x: 0.0,
            z: 0.0,
            old_diameter: 60_000_000.0,
            new_diameter: 60_000_000.0,
            speed: 0,
            portal_teleport_boundary: 29_999_984,
            warning_time: 15,
            warning_blocks: 5,
        });
        assert_eq!(
            round_trip(WorldBorder::SetWarningTime(15)),
            vec![0x44, 4, 15]
        );
        assert_eq!(
            round_trip(WorldBorder::SetWarningBlocks(300)),
            vec![0x44, 5, 0xac, 0x02]
        );
        assert!(matches!(
            WorldBorder::decode(&[0x44, 6]),
            Err(Error::InvalidAction { value: 6, .. })
        ));
    }

    #[test]
    fn entity_nbt() {
        round_trip(UpdateEntityNbt {
            entity_id: 2,
            tag: Some(Nbt::Compound(vec![("Health".into(), Nbt::Short(20))])),
        });
        assert_eq!(
            round_trip(UpdateEntityNbt {
                entity_id: 2,
                tag: None,
            }),
            vec![0x49, 2, 0]
        );
    }

    #[test]
    fn every_1_8_clientbound_id_is_decoded() {
        let mut unknown = Vec::new();
        for id in 0x00..=0x49 {
            let mut payload = Vec::new();
            crate::codec::write_var_int(&mut payload, id);
            if matches!(
                ClientboundPacket::decode(&payload),
                Ok(ClientboundPacket::Unknown(_))
            ) {
                unknown.push(id);
            }
        }
        assert!(unknown.is_empty(), "unknown ids: {unknown:x?}");
    }
}
