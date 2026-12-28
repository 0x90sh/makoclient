use std::io::Read;

use base64::Engine;
use mako_world::{
    MetaValue, PlayerInfo, PlayerListUpdate, ProfileProperty, SkinModel, SkinTextures,
};

use crate::codec::{
    MAX_STRING_CHARS, read_bool, read_f32, read_i8, read_i16, read_i32, read_remaining,
    read_string, read_u8, read_uuid, read_var_int, skip_string, write_bool, write_i8, write_i32,
    write_string, write_u8, write_uuid, write_var_int,
};
use crate::error::{Error, Result};
use crate::packet::{Packet, packet_body};
use crate::slot::read_slot;

pub const MAX_LIST_ENTRIES: usize = 1 << 16;
pub const MAX_PROFILE_PROPERTIES: usize = 64;
pub const MAX_PLAYER_NAME_CHARS: usize = 16;
pub const MAX_METADATA: usize = 1 << 20;
pub const TEXTURES_PROPERTY: &str = "textures";
const TEXTURE_HOSTS: [&str; 2] = [
    "http://textures.minecraft.net/texture/",
    "https://textures.minecraft.net/texture/",
];

pub fn valid_player_name(name: &str) -> bool {
    (1..=MAX_PLAYER_NAME_CHARS).contains(&name.len())
        && name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
}

pub fn texture_hash(url: &str) -> Option<&str> {
    let hash = TEXTURE_HOSTS
        .iter()
        .find_map(|prefix| url.strip_prefix(prefix))?;
    ((1..=128).contains(&hash.len()) && hash.bytes().all(|c| c.is_ascii_hexdigit())).then_some(hash)
}

const ACTION_ADD: i32 = 0;
const ACTION_GAMEMODE: i32 = 1;
const ACTION_LATENCY: i32 = 2;
const ACTION_DISPLAY_NAME: i32 = 3;
const ACTION_REMOVE: i32 = 4;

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

fn read_optional_chat<R: Read>(r: &mut R) -> Result<Option<String>> {
    if read_bool(r)? {
        Ok(Some(read_string(r, MAX_STRING_CHARS)?))
    } else {
        Ok(None)
    }
}

fn write_optional_chat(out: &mut Vec<u8>, chat: Option<&str>) -> Result<()> {
    write_bool(out, chat.is_some());
    match chat {
        Some(chat) => write_string(out, chat, MAX_STRING_CHARS),
        None => Ok(()),
    }
}

fn read_property<R: Read>(r: &mut R) -> Result<ProfileProperty> {
    let name = read_string(r, MAX_STRING_CHARS)?;
    let value = read_string(r, MAX_STRING_CHARS)?;
    let signature = if read_bool(r)? {
        Some(read_string(r, MAX_STRING_CHARS)?)
    } else {
        None
    };
    Ok(ProfileProperty {
        name,
        value,
        signature,
    })
}

fn read_player<R: Read>(r: &mut R, uuid: u128) -> Result<PlayerInfo> {
    let name = read_string(r, MAX_PLAYER_NAME_CHARS)?;
    let count = read_count(r, MAX_PROFILE_PROPERTIES)?;
    let mut properties = Vec::with_capacity(count);
    for _ in 0..count {
        properties.push(read_property(r)?);
    }
    let gamemode = read_var_int(r)?;
    let ping = read_var_int(r)?;
    let display_name = read_optional_chat(r)?;
    let textures = properties
        .iter()
        .find(|p| p.name == TEXTURES_PROPERTY)
        .and_then(|p| parse_textures(&p.value));
    Ok(PlayerInfo {
        uuid,
        name,
        properties,
        gamemode,
        ping,
        display_name,
        textures,
    })
}

fn write_player(out: &mut Vec<u8>, info: &PlayerInfo) -> Result<()> {
    write_string(out, &info.name, MAX_PLAYER_NAME_CHARS)?;
    write_count(out, info.properties.len(), MAX_PROFILE_PROPERTIES)?;
    for property in &info.properties {
        write_string(out, &property.name, MAX_STRING_CHARS)?;
        write_string(out, &property.value, MAX_STRING_CHARS)?;
        write_bool(out, property.signature.is_some());
        if let Some(signature) = &property.signature {
            write_string(out, signature, MAX_STRING_CHARS)?;
        }
    }
    write_var_int(out, info.gamemode);
    write_var_int(out, info.ping);
    write_optional_chat(out, info.display_name.as_deref())
}

pub fn parse_textures(value: &str) -> Option<SkinTextures> {
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(value.trim())
        .ok()?;
    let json: serde_json::Value = serde_json::from_slice(&bytes).ok()?;
    let textures = json.get("textures")?;
    let url = |kind: &str| {
        textures
            .get(kind)
            .and_then(|t| t.get("url"))
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned)
    };
    let slim = textures
        .get("SKIN")
        .and_then(|t| t.get("metadata"))
        .and_then(|m| m.get("model"))
        .and_then(serde_json::Value::as_str)
        == Some("slim");
    Some(SkinTextures {
        skin_url: url("SKIN"),
        model: if slim {
            SkinModel::Slim
        } else {
            SkinModel::Classic
        },
        cape_url: url("CAPE"),
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlayerListItem {
    pub update: PlayerListUpdate,
}

impl Packet for PlayerListItem {
    const ID: i32 = 0x38;

    fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
        match &self.update {
            PlayerListUpdate::Add(players) => {
                write_var_int(out, ACTION_ADD);
                write_count(out, players.len(), MAX_LIST_ENTRIES)?;
                for info in players {
                    write_uuid(out, info.uuid);
                    write_player(out, info)?;
                }
            }
            PlayerListUpdate::Gamemode(entries) | PlayerListUpdate::Latency(entries) => {
                let action = if matches!(self.update, PlayerListUpdate::Gamemode(_)) {
                    ACTION_GAMEMODE
                } else {
                    ACTION_LATENCY
                };
                write_var_int(out, action);
                write_count(out, entries.len(), MAX_LIST_ENTRIES)?;
                for &(uuid, value) in entries {
                    write_uuid(out, uuid);
                    write_var_int(out, value);
                }
            }
            PlayerListUpdate::DisplayName(entries) => {
                write_var_int(out, ACTION_DISPLAY_NAME);
                write_count(out, entries.len(), MAX_LIST_ENTRIES)?;
                for (uuid, name) in entries {
                    write_uuid(out, *uuid);
                    write_optional_chat(out, name.as_deref())?;
                }
            }
            PlayerListUpdate::Remove(uuids) => {
                write_var_int(out, ACTION_REMOVE);
                write_count(out, uuids.len(), MAX_LIST_ENTRIES)?;
                for &uuid in uuids {
                    write_uuid(out, uuid);
                }
            }
        }
        Ok(())
    }

    fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
        let action = read_var_int(r)?;
        if !(ACTION_ADD..=ACTION_REMOVE).contains(&action) {
            return Err(Error::InvalidPlayerListAction(action));
        }
        let count = read_count(r, MAX_LIST_ENTRIES)?;
        let capacity = count.min(256);
        let update = match action {
            ACTION_ADD => {
                let mut players = Vec::with_capacity(capacity);
                for _ in 0..count {
                    let uuid = read_uuid(r)?;
                    players.push(read_player(r, uuid)?);
                }
                PlayerListUpdate::Add(players)
            }
            ACTION_GAMEMODE | ACTION_LATENCY => {
                let mut entries = Vec::with_capacity(capacity);
                for _ in 0..count {
                    entries.push((read_uuid(r)?, read_var_int(r)?));
                }
                if action == ACTION_GAMEMODE {
                    PlayerListUpdate::Gamemode(entries)
                } else {
                    PlayerListUpdate::Latency(entries)
                }
            }
            ACTION_DISPLAY_NAME => {
                let mut entries = Vec::with_capacity(capacity);
                for _ in 0..count {
                    entries.push((read_uuid(r)?, read_optional_chat(r)?));
                }
                PlayerListUpdate::DisplayName(entries)
            }
            _ => {
                let mut uuids = Vec::with_capacity(capacity);
                for _ in 0..count {
                    uuids.push(read_uuid(r)?);
                }
                PlayerListUpdate::Remove(uuids)
            }
        };
        Ok(Self { update })
    }
}

pub const ANIMATION_SWING_ARM: u8 = 0;
pub const ANIMATION_TAKE_DAMAGE: u8 = 1;
pub const ANIMATION_LEAVE_BED: u8 = 2;
pub const ANIMATION_CRITICAL_EFFECT: u8 = 4;
pub const ANIMATION_MAGIC_CRITICAL_EFFECT: u8 = 5;
pub const STATUS_HURT: i8 = 2;
pub const STATUS_ITEM_USE_FINISHED: i8 = 9;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Animation {
    pub entity_id: i32,
    pub animation: u8,
}

impl Packet for Animation {
    const ID: i32 = 0x0b;

    fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
        write_var_int(out, self.entity_id);
        write_u8(out, self.animation);
        Ok(())
    }

    fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
        Ok(Self {
            entity_id: read_var_int(r)?,
            animation: read_u8(r)?,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EntityStatus {
    pub entity_id: i32,
    pub status: i8,
}

impl Packet for EntityStatus {
    const ID: i32 = 0x1a;

    fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
        write_i32(out, self.entity_id);
        write_i8(out, self.status);
        Ok(())
    }

    fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
        Ok(Self {
            entity_id: read_i32(r)?,
            status: read_i8(r)?,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EntityMetadata {
    pub entity_id: i32,
    pub metadata: Vec<u8>,
}

impl EntityMetadata {
    /// The entity id and the metadata bytes, borrowed from the packet.
    pub(crate) fn split(payload: &[u8]) -> Result<(i32, &[u8])> {
        let mut r = packet_body(payload, Self::ID)?;
        let entity_id = read_var_int(&mut r)?;
        if r.len() > MAX_METADATA {
            return Err(Error::ArrayTooLong {
                len: r.len(),
                max: MAX_METADATA,
            });
        }
        Ok((entity_id, r))
    }
}

impl Packet for EntityMetadata {
    const ID: i32 = 0x1c;

    fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
        if self.metadata.len() > MAX_METADATA {
            return Err(Error::ArrayTooLong {
                len: self.metadata.len(),
                max: MAX_METADATA,
            });
        }
        write_var_int(out, self.entity_id);
        out.extend_from_slice(&self.metadata);
        Ok(())
    }

    fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
        Ok(Self {
            entity_id: read_var_int(r)?,
            metadata: read_remaining(r, MAX_METADATA)?,
        })
    }
}

const METADATA_END: u8 = 0x7f;
const METADATA_SLOT: u8 = 5;
const MAX_METADATA_ENTRIES: usize = 32;

pub const METADATA_FLAGS: u8 = 0;
pub const METADATA_AIR: u8 = 1;
pub const METADATA_SKIN_PARTS: u8 = 10;
pub const METADATA_ABSORPTION: u8 = 17;
pub const METADATA_SCORE: u8 = 18;

const KIND_BYTE: u8 = 0;
const KIND_SHORT: u8 = 1;
const KIND_INT: u8 = 2;
const KIND_FLOAT: u8 = 3;
const KIND_STRING: u8 = 4;
const KIND_POSITION: u8 = 6;
const KIND_ROTATION: u8 = 7;

pub fn metadata_entries(mut data: &[u8]) -> Result<Vec<(u8, MetaValue)>> {
    let r = &mut data;
    let mut out = Vec::with_capacity((r.len() / 2).min(8));
    for _ in 0..MAX_METADATA_ENTRIES {
        let key = read_u8(r)?;
        if key == METADATA_END {
            return Ok(out);
        }
        let (kind, index) = (key >> 5, key & 0x1f);
        let value = match kind {
            KIND_BYTE => MetaValue::Int(i32::from(read_i8(r)?)),
            KIND_SHORT => MetaValue::Int(i32::from(read_i16(r)?)),
            KIND_INT => MetaValue::Int(read_i32(r)?),
            KIND_FLOAT => MetaValue::Float(read_f32(r)?),
            KIND_STRING => MetaValue::Text(read_string(r, MAX_STRING_CHARS)?),
            METADATA_SLOT => MetaValue::Slot(read_slot(r)?),
            KIND_POSITION => {
                read_i32(r)?;
                read_i32(r)?;
                read_i32(r)?;
                continue;
            }
            KIND_ROTATION => MetaValue::Triple([read_f32(r)?, read_f32(r)?, read_f32(r)?]),
            _ => return Err(Error::UnexpectedEof),
        };
        out.push((index, value));
    }
    Err(Error::TooManyEntries {
        len: MAX_METADATA_ENTRIES + 1,
        max: MAX_METADATA_ENTRIES,
    })
}

pub fn metadata_flags(data: &[u8]) -> Result<Option<u8>> {
    metadata_byte(data, METADATA_FLAGS)
}

pub fn metadata_byte(data: &[u8], wanted: u8) -> Result<Option<u8>> {
    metadata_value(data, wanted, KIND_BYTE, |r| read_u8(r))
}

pub fn metadata_short(data: &[u8], wanted: u8) -> Result<Option<i16>> {
    metadata_value(data, wanted, KIND_SHORT, |r| read_i16(r))
}

pub fn metadata_float(data: &[u8], wanted: u8) -> Result<Option<f32>> {
    metadata_value(data, wanted, KIND_FLOAT, |r| read_f32(r))
}

pub fn metadata_int(data: &[u8], wanted: u8) -> Result<Option<i32>> {
    metadata_value(data, wanted, KIND_INT, |r| read_i32(r))
}

fn metadata_value<T>(
    mut data: &[u8],
    wanted: u8,
    wanted_kind: u8,
    read: impl Fn(&mut &[u8]) -> Result<T>,
) -> Result<Option<T>> {
    let r = &mut data;
    for _ in 0..MAX_METADATA_ENTRIES {
        let key = read_u8(r)?;
        if key == METADATA_END {
            return Ok(None);
        }
        let (kind, index) = (key >> 5, key & 0x1f);
        if index == wanted && kind == wanted_kind {
            return Ok(Some(read(r)?));
        }
        let skip = match kind {
            0 => 1,
            1 => 2,
            2 | 3 => 4,
            4 => {
                skip_string(r, MAX_STRING_CHARS)?;
                0
            }
            METADATA_SLOT => return Ok(None),
            _ => 12,
        };
        if r.len() < skip {
            return Err(Error::UnexpectedEof);
        }
        *r = &r[skip..];
    }
    Err(Error::TooManyEntries {
        len: MAX_METADATA_ENTRIES + 1,
        max: MAX_METADATA_ENTRIES,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn round_trip<P: Packet + PartialEq + std::fmt::Debug>(p: P) {
        let bytes = p.encode().unwrap();
        assert_eq!(P::decode(&bytes).unwrap(), p);
        crate::mutation::packet::<P>(&bytes);
    }

    fn textures_value(json: &str) -> String {
        base64::engine::general_purpose::STANDARD.encode(json)
    }

    fn player(uuid: u128, name: &str, properties: Vec<ProfileProperty>) -> PlayerInfo {
        let textures = properties
            .iter()
            .find(|p| p.name == TEXTURES_PROPERTY)
            .and_then(|p| parse_textures(&p.value));
        PlayerInfo {
            uuid,
            name: name.into(),
            properties,
            gamemode: 1,
            ping: 42,
            display_name: Some("{\"text\":\"Shown\"}".into()),
            textures,
        }
    }

    #[test]
    fn every_action_round_trips() {
        let skin = ProfileProperty {
            name: TEXTURES_PROPERTY.into(),
            value: textures_value(
                r#"{"textures":{"SKIN":{"url":"http://textures.minecraft.net/texture/abc","metadata":{"model":"slim"}},"CAPE":{"url":"http://textures.minecraft.net/texture/cape"}}}"#,
            ),
            signature: Some("sig".into()),
        };
        let unsigned = ProfileProperty {
            name: "other".into(),
            value: "v".into(),
            signature: None,
        };
        let mut plain = player(2, "Bob", Vec::new());
        plain.display_name = None;
        round_trip(PlayerListItem {
            update: PlayerListUpdate::Add(vec![player(1, "Alice", vec![skin, unsigned]), plain]),
        });
        round_trip(PlayerListItem {
            update: PlayerListUpdate::Gamemode(vec![(1, 3), (u128::MAX, 0)]),
        });
        round_trip(PlayerListItem {
            update: PlayerListUpdate::Latency(vec![(1, 250)]),
        });
        round_trip(PlayerListItem {
            update: PlayerListUpdate::DisplayName(vec![(1, None), (2, Some("x".into()))]),
        });
        round_trip(PlayerListItem {
            update: PlayerListUpdate::Remove(vec![1, 2, 3]),
        });
    }

    #[test]
    fn add_decodes_known_wire_bytes() {
        let mut bytes = vec![0x38, 0, 1];
        bytes.extend_from_slice(&7u128.to_be_bytes());
        bytes.extend_from_slice(&[3, b'S', b'a', b'm', 0, 2, 0x96, 0x01, 0]);
        let packet = PlayerListItem::decode(&bytes).unwrap();
        let PlayerListUpdate::Add(players) = packet.update else {
            panic!("expected add");
        };
        assert_eq!(players.len(), 1);
        let sam = &players[0];
        assert_eq!((sam.uuid, sam.name.as_str()), (7, "Sam"));
        assert_eq!((sam.gamemode, sam.ping), (2, 150));
        assert!(sam.properties.is_empty() && sam.display_name.is_none());
        assert_eq!(sam.textures, None);
    }

    #[test]
    fn textures_property_is_parsed() {
        let slim = parse_textures(&textures_value(
            r#"{"timestamp":1,"profileName":"A","textures":{"SKIN":{"url":"u","metadata":{"model":"slim"}}}}"#,
        ))
        .unwrap();
        assert_eq!(slim.skin_url.as_deref(), Some("u"));
        assert_eq!((slim.model, slim.cape_url), (SkinModel::Slim, None));
        let classic = parse_textures(&textures_value(
            r#"{"textures":{"SKIN":{"url":"s"},"CAPE":{"url":"c"}}}"#,
        ))
        .unwrap();
        assert_eq!(classic.model, SkinModel::Classic);
        assert_eq!(classic.cape_url.as_deref(), Some("c"));
        let empty = parse_textures(&textures_value(r#"{"textures":{}}"#)).unwrap();
        assert_eq!(empty.skin_url, None);
        assert_eq!(parse_textures("not base64!"), None);
        assert_eq!(parse_textures(&textures_value("[1,2]")), None);
        assert_eq!(parse_textures(&textures_value("{")), None);
    }

    #[test]
    fn session_server_textures_keep_http_urls_and_default_to_classic() {
        let value = textures_value(
            r#"{
  "timestamp" : 1794495157339,
  "profileId" : "853c80ef3c3749fdaa49938b674adae6",
  "profileName" : "jeb_",
  "textures" : {
    "SKIN" : { "url" : "http://textures.minecraft.net/texture/7fd9ba42" },
    "CAPE" : { "url" : "http://textures.minecraft.net/texture/9e507afc" }
  }
}"#,
        );
        let textures = parse_textures(&format!("{value}\n")).unwrap();
        assert_eq!(textures.model, SkinModel::Classic);
        assert_eq!(
            textures.skin_url.as_deref(),
            Some("http://textures.minecraft.net/texture/7fd9ba42")
        );
        assert_eq!(
            textures.cape_url.as_deref(),
            Some("http://textures.minecraft.net/texture/9e507afc")
        );
        let wide =
            textures_value(r#"{"textures":{"SKIN":{"url":"u","metadata":{"model":"default"}}}}"#);
        assert_eq!(parse_textures(&wide).unwrap().model, SkinModel::Classic);
    }

    #[test]
    fn bad_textures_do_not_reject_the_packet() {
        let info = player(
            5,
            "Eve",
            vec![ProfileProperty {
                name: TEXTURES_PROPERTY.into(),
                value: "%%%".into(),
                signature: None,
            }],
        );
        assert_eq!(info.textures, None);
        round_trip(PlayerListItem {
            update: PlayerListUpdate::Add(vec![info]),
        });
    }

    #[test]
    fn sizes_are_validated() {
        let mut bytes = vec![0x38, 5, 0];
        assert!(matches!(
            PlayerListItem::decode(&bytes),
            Err(Error::InvalidPlayerListAction(5))
        ));
        bytes = vec![0x38, 0];
        write_var_int(&mut bytes, i32::MAX);
        assert!(matches!(
            PlayerListItem::decode(&bytes),
            Err(Error::TooManyEntries { .. })
        ));
        bytes = vec![0x38, 4];
        write_var_int(&mut bytes, -1);
        assert!(matches!(
            PlayerListItem::decode(&bytes),
            Err(Error::NegativeLength(-1))
        ));
        bytes = vec![0x38, 4, 2];
        bytes.extend_from_slice(&[0; 16]);
        assert!(matches!(
            PlayerListItem::decode(&bytes),
            Err(Error::UnexpectedEof)
        ));

        let mut long_name = vec![0x38, 0, 1];
        long_name.extend_from_slice(&[0; 16]);
        write_string(&mut long_name, &"x".repeat(17), 32).unwrap();
        assert!(matches!(
            PlayerListItem::decode(&long_name),
            Err(Error::StringTooLong { .. })
        ));

        let mut many_properties = vec![0x38, 0, 1];
        many_properties.extend_from_slice(&[0; 16]);
        write_string(&mut many_properties, "Max", 16).unwrap();
        write_var_int(&mut many_properties, MAX_PROFILE_PROPERTIES as i32 + 1);
        assert!(matches!(
            PlayerListItem::decode(&many_properties),
            Err(Error::TooManyEntries { .. })
        ));

        let mut trailing = PlayerListItem {
            update: PlayerListUpdate::Remove(vec![1]),
        }
        .encode()
        .unwrap();
        trailing.push(0);
        assert!(matches!(
            PlayerListItem::decode(&trailing),
            Err(Error::TrailingBytes(1))
        ));

        let too_many = PlayerListItem {
            update: PlayerListUpdate::Remove(vec![0; MAX_LIST_ENTRIES + 1]),
        };
        assert!(too_many.encode().is_err());
    }

    #[test]
    fn entity_event_packets_round_trip() {
        round_trip(Animation {
            entity_id: 300,
            animation: ANIMATION_SWING_ARM,
        });
        round_trip(EntityStatus {
            entity_id: -7,
            status: STATUS_HURT,
        });
        round_trip(EntityMetadata {
            entity_id: 9,
            metadata: vec![0x00, 0x02, 0x7f],
        });
        assert_eq!(
            Animation {
                entity_id: 1,
                animation: 1
            }
            .encode()
            .unwrap(),
            vec![0x0b, 1, 1]
        );
        assert_eq!(
            EntityStatus {
                entity_id: 1,
                status: 2
            }
            .encode()
            .unwrap(),
            vec![0x1a, 0, 0, 0, 1, 2]
        );
    }

    #[test]
    fn metadata_flags_skip_other_entries() {
        assert_eq!(metadata_flags(&[0x00, 0x02, 0x7f]).unwrap(), Some(2));
        assert_eq!(metadata_flags(&[0x7f]).unwrap(), None);
        let mut data = vec![0x21, 0x01, 0x2c, 0x42];
        data.extend_from_slice(&7i32.to_be_bytes());
        data.push(0x63);
        data.extend_from_slice(&1.0f32.to_be_bytes());
        data.push(0x84);
        write_var_int(&mut data, 3);
        data.extend_from_slice(b"abc");
        data.push(0xc5);
        data.extend_from_slice(&[0; 12]);
        data.push(0xe6);
        data.extend_from_slice(&[0; 12]);
        data.extend_from_slice(&[0x00, 0x03, 0x7f]);
        assert_eq!(metadata_flags(&data).unwrap(), Some(3));
        assert_eq!(metadata_byte(&data, METADATA_SKIN_PARTS).unwrap(), None);
        let parts = [0x00, 0x02, 0x0a, 0x7e, 0x7f];
        assert_eq!(
            metadata_byte(&parts, METADATA_SKIN_PARTS).unwrap(),
            Some(0x7e)
        );
        assert_eq!(metadata_byte(&[0x2a, 0, 1, 0x7f], 10).unwrap(), None);
        let mut score = vec![0x00, 0x02, 0x52];
        score.extend_from_slice(&42i32.to_be_bytes());
        score.push(0x7f);
        assert_eq!(metadata_int(&score, METADATA_SCORE).unwrap(), Some(42));
        assert_eq!(metadata_int(&parts, METADATA_SCORE).unwrap(), None);
        assert!(metadata_int(&[0x52, 0, 0], METADATA_SCORE).is_err());
        assert_eq!(metadata_flags(&[0xaa, 0x00, 0x7f]).unwrap(), None);
        assert!(metadata_flags(&[0x21, 0x01]).is_err());
        assert!(metadata_flags(&[0x84, 0x05, b'a']).is_err());
        assert!(metadata_flags(&[]).is_err());
        assert!(matches!(
            metadata_flags(&[0x01; 80]),
            Err(Error::TooManyEntries { .. })
        ));
    }

    #[test]
    fn split_metadata_matches_the_owned_packet() {
        let packet = EntityMetadata {
            entity_id: 300,
            metadata: vec![0x00, 0x02, 0x7f],
        };
        let bytes = packet.encode().unwrap();
        assert_eq!(
            EntityMetadata::split(&bytes).unwrap(),
            (300, &packet.metadata[..])
        );
        assert!(EntityMetadata::split(&[0x1b, 1]).is_err());
        let mut long = vec![0x1c, 1];
        long.resize(MAX_METADATA + 3, 0);
        assert!(matches!(
            EntityMetadata::split(&long),
            Err(Error::ArrayTooLong { .. })
        ));
    }

    #[test]
    fn metadata_short_and_float_read_their_own_entries() {
        let mut data = vec![0x00, 0x02, 0x21];
        data.extend_from_slice(&300i16.to_be_bytes());
        data.push(0x71);
        data.extend_from_slice(&4.5f32.to_be_bytes());
        data.extend_from_slice(&[0x52, 0, 0, 0, 9, 0x7f]);
        assert_eq!(metadata_short(&data, METADATA_AIR).unwrap(), Some(300));
        assert_eq!(
            metadata_float(&data, METADATA_ABSORPTION).unwrap(),
            Some(4.5)
        );
        assert_eq!(metadata_int(&data, METADATA_SCORE).unwrap(), Some(9));
        assert_eq!(metadata_short(&data, METADATA_ABSORPTION).unwrap(), None);
        assert_eq!(metadata_float(&data, METADATA_AIR).unwrap(), None);
        assert_eq!(metadata_short(&[0x7f], METADATA_AIR).unwrap(), None);
        assert!(metadata_short(&[0x21, 0x01], METADATA_AIR).is_err());
        assert!(metadata_float(&[0x71, 0, 0], METADATA_ABSORPTION).is_err());
    }
}

#[cfg(test)]
mod entry_tests {
    use super::*;

    #[test]
    fn metadata_entries_read_every_kind_including_slots_and_rotations() {
        let mut data = vec![0x00, 0x01, 0x21, 0x00, 0x14, 0x66];
        data.extend_from_slice(&7.5f32.to_be_bytes());
        data.extend_from_slice(&[0xaa, 0x00, 0x01, 0x01, 0x00, 0x00, 0x00]);
        data.extend_from_slice(&[0xea]);
        for v in [10.0f32, 20.0, 30.0] {
            data.extend_from_slice(&v.to_be_bytes());
        }
        data.push(0x7f);
        let entries = metadata_entries(&data).unwrap();
        assert_eq!(entries[0], (0, MetaValue::Int(1)));
        assert_eq!(entries[1], (1, MetaValue::Int(20)));
        assert_eq!(entries[2], (6, MetaValue::Float(7.5)));
        assert!(matches!(&entries[3], (10, MetaValue::Slot(Some(s))) if s.item == 1));
        assert_eq!(entries[4], (10, MetaValue::Triple([10.0, 20.0, 30.0])));
    }

    #[test]
    fn metadata_entries_keep_strings() {
        let data = [0x82, 3, b'B', b'o', b'b', 0x03, 1, 0x7f];
        let entries = metadata_entries(&data).unwrap();
        assert_eq!(entries[0], (2, MetaValue::Text("Bob".into())));
        assert_eq!(entries[1], (3, MetaValue::Int(1)));
        assert!(metadata_entries(&[0x82, 9, b'B']).is_err());
    }

    #[test]
    fn metadata_entries_reject_truncated_data() {
        assert!(metadata_entries(&[0x00]).is_err());
        assert!(metadata_entries(&[]).is_err());
        assert!(metadata_entries(&[0x7f]).unwrap().is_empty());
    }
}
