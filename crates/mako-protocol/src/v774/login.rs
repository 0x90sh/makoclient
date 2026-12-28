use std::io::Read;

use super::wire;
use crate::codec::{
    MAX_STRING_CHARS, read_bool, read_byte_array, read_remaining, read_string, read_u16, read_uuid,
    read_var_int, write_bool, write_byte_array, write_string, write_uuid, write_var_int,
};
use crate::error::{Error, Result};
use crate::frame::MAX_FRAME_LEN;
use crate::packet::{Handshake, NextState, Packet};

pub const MAX_KEY_BYTES: usize = 1024;
pub const MAX_COOKIE_BYTES: usize = 5120;
pub const MAX_PROFILE_PROPERTIES: usize = 16;
const MAX_PROPERTY_NAME: usize = 64;
const MAX_PROPERTY_SIGNATURE: usize = 1024;
const MAX_SERVER_ID: usize = 20;

/// The next state of a connection a Transfer packet asked for (protocol wiki, Handshake).
const NEXT_STATE_TRANSFER: i32 = 3;

/// The handshake of a client another server sent here.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TransferHandshake(pub Handshake);

impl Packet for TransferHandshake {
    const ID: i32 = Handshake::ID;

    fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
        self.0.encode_body(out)?;
        // Login and transfer both take one byte.
        out.pop();
        write_var_int(out, NEXT_STATE_TRANSFER);
        Ok(())
    }

    fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
        let protocol_version = read_var_int(r)?;
        let server_address = read_string(r, 255)?;
        let server_port = read_u16(r)?;
        match read_var_int(r)? {
            NEXT_STATE_TRANSFER => Ok(Self(Handshake {
                protocol_version,
                server_address,
                server_port,
                next_state: NextState::Login,
            })),
            other => Err(Error::InvalidNextState(other)),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoginStart {
    pub name: String,
    pub uuid: u128,
}

impl Packet for LoginStart {
    const ID: i32 = 0x00;

    fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
        write_string(out, &self.name, 16)?;
        write_uuid(out, self.uuid);
        Ok(())
    }

    fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
        Ok(Self {
            name: read_string(r, 16)?,
            uuid: read_uuid(r)?,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EncryptionRequest {
    pub server_id: String,
    pub public_key: Vec<u8>,
    pub verify_token: Vec<u8>,
    pub should_authenticate: bool,
}

impl Packet for EncryptionRequest {
    const ID: i32 = 0x01;

    fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
        write_string(out, &self.server_id, MAX_SERVER_ID)?;
        write_byte_array(out, &self.public_key, MAX_KEY_BYTES)?;
        write_byte_array(out, &self.verify_token, MAX_KEY_BYTES)?;
        write_bool(out, self.should_authenticate);
        Ok(())
    }

    fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
        Ok(Self {
            server_id: read_string(r, MAX_SERVER_ID)?,
            public_key: read_byte_array(r, MAX_KEY_BYTES)?,
            verify_token: read_byte_array(r, MAX_KEY_BYTES)?,
            should_authenticate: read_bool(r)?,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProfileProperty {
    pub name: String,
    pub value: String,
    pub signature: Option<String>,
}

pub(super) fn read_properties_bounded(
    r: &mut &[u8],
    max_props: usize,
) -> Result<Vec<ProfileProperty>> {
    let count = wire::read_var_int(r)?;
    let count = usize::try_from(count).map_err(|_| Error::NegativeLength(i64::from(count)))?;
    if count > max_props {
        return Err(Error::TooManyEntries {
            len: count,
            max: max_props,
        });
    }
    let mut properties = Vec::with_capacity(count);
    for _ in 0..count {
        let name = wire::read_string(r, MAX_PROPERTY_NAME)?;
        let value = wire::read_string(r, MAX_STRING_CHARS)?;
        let signature = if read_bool(r)? {
            Some(wire::read_string(r, MAX_PROPERTY_SIGNATURE)?)
        } else {
            None
        };
        properties.push(ProfileProperty {
            name,
            value,
            signature,
        });
    }
    Ok(properties)
}

pub(super) fn write_properties_bounded(
    out: &mut Vec<u8>,
    properties: &[ProfileProperty],
    max_props: usize,
) -> Result<()> {
    if properties.len() > max_props {
        return Err(Error::TooManyEntries {
            len: properties.len(),
            max: max_props,
        });
    }
    write_var_int(out, properties.len() as i32);
    for property in properties {
        write_string(out, &property.name, MAX_PROPERTY_NAME)?;
        write_string(out, &property.value, MAX_STRING_CHARS)?;
        write_bool(out, property.signature.is_some());
        if let Some(signature) = &property.signature {
            write_string(out, signature, MAX_PROPERTY_SIGNATURE)?;
        }
    }
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoginSuccess {
    pub uuid: u128,
    pub name: String,
    pub properties: Vec<ProfileProperty>,
}

impl Packet for LoginSuccess {
    const ID: i32 = 0x02;

    fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
        write_uuid(out, self.uuid);
        write_string(out, &self.name, 16)?;
        write_properties_bounded(out, &self.properties, MAX_PROFILE_PROPERTIES)
    }

    slice_body!(|s| {
        let uuid = read_uuid(s)?;
        let name = wire::read_string(s, 16)?;
        let properties = read_properties_bounded(s, MAX_PROFILE_PROPERTIES)?;
        Ok(Self {
            uuid,
            name,
            properties,
        })
    });
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoginPluginRequest {
    pub message_id: i32,
    pub channel: String,
    pub data: Vec<u8>,
}

impl Packet for LoginPluginRequest {
    const ID: i32 = 0x04;

    fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
        write_var_int(out, self.message_id);
        write_string(out, &self.channel, MAX_STRING_CHARS)?;
        out.extend_from_slice(&self.data);
        Ok(())
    }

    fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
        Ok(Self {
            message_id: read_var_int(r)?,
            channel: read_string(r, MAX_STRING_CHARS)?,
            data: read_remaining(r, MAX_FRAME_LEN)?,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoginPluginResponse {
    pub message_id: i32,
    pub data: Option<Vec<u8>>,
}

impl Packet for LoginPluginResponse {
    const ID: i32 = 0x02;

    fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
        write_var_int(out, self.message_id);
        write_bool(out, self.data.is_some());
        if let Some(data) = &self.data {
            out.extend_from_slice(data);
        }
        Ok(())
    }

    fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
        let message_id = read_var_int(r)?;
        let data = if read_bool(r)? {
            Some(read_remaining(r, MAX_FRAME_LEN)?)
        } else {
            None
        };
        Ok(Self { message_id, data })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LoginAcknowledged;

impl Packet for LoginAcknowledged {
    const ID: i32 = 0x03;

    fn encode_body(&self, _out: &mut Vec<u8>) -> Result<()> {
        Ok(())
    }

    fn decode_body<R: Read>(_r: &mut R) -> Result<Self> {
        Ok(Self)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CookieRequest {
    pub key: String,
}

impl CookieRequest {
    pub(crate) fn write_fields(&self, out: &mut Vec<u8>) -> Result<()> {
        write_string(out, &self.key, MAX_STRING_CHARS)
    }

    pub(crate) fn read_fields<R: Read>(r: &mut R) -> Result<Self> {
        Ok(Self {
            key: read_string(r, MAX_STRING_CHARS)?,
        })
    }
}

impl Packet for CookieRequest {
    const ID: i32 = 0x05;

    fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
        self.write_fields(out)
    }

    fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
        Self::read_fields(r)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CookieResponse {
    pub key: String,
    pub value: Option<Vec<u8>>,
}

impl CookieResponse {
    pub(crate) fn write_fields(&self, out: &mut Vec<u8>) -> Result<()> {
        write_string(out, &self.key, MAX_STRING_CHARS)?;
        write_bool(out, self.value.is_some());
        if let Some(value) = &self.value {
            write_byte_array(out, value, MAX_COOKIE_BYTES)?;
        }
        Ok(())
    }

    pub(crate) fn read_fields<R: Read>(r: &mut R) -> Result<Self> {
        let key = read_string(r, MAX_STRING_CHARS)?;
        let value = if read_bool(r)? {
            Some(read_byte_array(r, MAX_COOKIE_BYTES)?)
        } else {
            None
        };
        Ok(Self { key, value })
    }
}

impl Packet for CookieResponse {
    const ID: i32 = 0x04;

    fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
        self.write_fields(out)
    }

    fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
        Self::read_fields(r)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::codec::write_var_int;

    fn round_trip<P: Packet + PartialEq + std::fmt::Debug>(p: P) {
        let bytes = p.encode().unwrap();
        assert_eq!(P::decode(&bytes).unwrap(), p);
        crate::mutation::packet::<P>(&bytes);
    }

    #[test]
    fn login_start_bytes() {
        let p = LoginStart {
            name: "Steve".into(),
            uuid: 0x0102030405060708090a0b0c0d0e0f10,
        };
        let mut expected = vec![0x00, 5];
        expected.extend_from_slice(b"Steve");
        expected.extend((1..=16u8).collect::<Vec<_>>());
        assert_eq!(p.encode().unwrap(), expected);
        round_trip(p);
        assert!(
            LoginStart {
                name: "x".repeat(17),
                uuid: 0
            }
            .encode()
            .is_err()
        );
    }

    #[test]
    fn encryption_request_has_the_authenticate_flag_last() {
        let p = EncryptionRequest {
            server_id: String::new(),
            public_key: vec![1, 2, 3],
            verify_token: vec![4, 5, 6, 7],
            should_authenticate: true,
        };
        let bytes = p.encode().unwrap();
        assert_eq!(bytes, vec![0x01, 0, 3, 1, 2, 3, 4, 4, 5, 6, 7, 1]);
        round_trip(p);
    }

    #[test]
    fn login_success_has_binary_uuid_and_properties() {
        let p = LoginSuccess {
            uuid: 7,
            name: "Alex".into(),
            properties: vec![
                ProfileProperty {
                    name: "textures".into(),
                    value: "abc".into(),
                    signature: Some("sig".into()),
                },
                ProfileProperty {
                    name: "other".into(),
                    value: String::new(),
                    signature: None,
                },
            ],
        };
        let bytes = p.encode().unwrap();
        assert_eq!(bytes[0], 0x02);
        assert_eq!(&bytes[1..17], &7u128.to_be_bytes());
        assert_eq!(&bytes[17..22], &[4, b'A', b'l', b'e', b'x']);
        assert_eq!(bytes[22], 2);
        round_trip(p);
        round_trip(LoginSuccess {
            uuid: 0,
            name: "A".into(),
            properties: Vec::new(),
        });
    }

    #[test]
    fn login_success_rejects_too_many_properties() {
        let mut bytes = vec![0x02];
        bytes.extend_from_slice(&[0; 16]);
        bytes.extend_from_slice(&[1, b'A']);
        write_var_int(&mut bytes, MAX_PROFILE_PROPERTIES as i32 + 1);
        assert!(matches!(
            LoginSuccess::decode(&bytes),
            Err(Error::TooManyEntries { .. })
        ));
        let mut negative = vec![0x02];
        negative.extend_from_slice(&[0; 16]);
        negative.extend_from_slice(&[1, b'A']);
        write_var_int(&mut negative, -1);
        assert!(matches!(
            LoginSuccess::decode(&negative),
            Err(Error::NegativeLength(-1))
        ));
    }

    #[test]
    fn plugin_cookie_and_acknowledge_packets() {
        round_trip(LoginPluginRequest {
            message_id: 3,
            channel: "velocity:player_info".into(),
            data: vec![1, 2, 3],
        });
        round_trip(LoginPluginResponse {
            message_id: 3,
            data: None,
        });
        round_trip(LoginPluginResponse {
            message_id: 4,
            data: Some(vec![9, 9]),
        });
        assert_eq!(
            LoginPluginResponse {
                message_id: 3,
                data: None
            }
            .encode()
            .unwrap(),
            vec![0x02, 3, 0]
        );
        assert_eq!(LoginAcknowledged.encode().unwrap(), vec![0x03]);
        round_trip(CookieRequest {
            key: "minecraft:x".into(),
        });
        round_trip(CookieResponse {
            key: "minecraft:x".into(),
            value: Some(vec![1, 2]),
        });
        assert_eq!(
            CookieResponse {
                key: "a".into(),
                value: None
            }
            .encode()
            .unwrap(),
            vec![0x04, 1, b'a', 0]
        );
    }
}
