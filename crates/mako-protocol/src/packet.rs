use std::io::Read;

use crate::codec::{
    MAX_STRING_CHARS, read_byte_array, read_i64, read_string, read_u16, read_var_int,
    write_byte_array, write_i64, write_string, write_u16, write_var_int,
};
use crate::error::{Error, Result};

pub const PROTOCOL_VERSION: i32 = 47;

const MAX_STATUS_CHARS: usize = 1 << 20;
const MAX_KEY_BYTES: usize = 1024;
/// Fits every movement, look, swing and attack packet, so they are built with one allocation.
const SMALL_PACKET: usize = 48;

pub trait Packet: Sized {
    const ID: i32;

    fn encode_body(&self, out: &mut Vec<u8>) -> Result<()>;

    fn decode_body<R: Read>(r: &mut R) -> Result<Self>;

    fn encode(&self) -> Result<Vec<u8>> {
        let mut out = Vec::with_capacity(SMALL_PACKET);
        write_var_int(&mut out, Self::ID);
        self.encode_body(&mut out)?;
        Ok(out)
    }

    fn decode(payload: &[u8]) -> Result<Self> {
        let mut r = packet_body(payload, Self::ID)?;
        let packet = Self::decode_body(&mut r)?;
        expect_end(r)?;
        Ok(packet)
    }
}

pub(crate) fn packet_body(payload: &[u8], expected: i32) -> Result<&[u8]> {
    let mut r = payload;
    let got = read_var_int(&mut r)?;
    if got != expected {
        return Err(Error::UnexpectedPacket { expected, got });
    }
    Ok(r)
}

pub(crate) fn expect_end(rest: &[u8]) -> Result<()> {
    if rest.is_empty() {
        Ok(())
    } else {
        Err(Error::TrailingBytes(rest.len()))
    }
}

pub fn packet_id(payload: &[u8]) -> Result<i32> {
    let mut r = payload;
    read_var_int(&mut r)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NextState {
    Status,
    Login,
}

impl NextState {
    pub fn id(self) -> i32 {
        match self {
            NextState::Status => 1,
            NextState::Login => 2,
        }
    }

    pub fn from_id(id: i32) -> Result<Self> {
        match id {
            1 => Ok(NextState::Status),
            2 => Ok(NextState::Login),
            other => Err(Error::InvalidNextState(other)),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Handshake {
    pub protocol_version: i32,
    pub server_address: String,
    pub server_port: u16,
    pub next_state: NextState,
}

impl Packet for Handshake {
    const ID: i32 = 0x00;

    fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
        write_var_int(out, self.protocol_version);
        write_string(out, &self.server_address, 255)?;
        write_u16(out, self.server_port);
        write_var_int(out, self.next_state.id());
        Ok(())
    }

    fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
        Ok(Self {
            protocol_version: read_var_int(r)?,
            server_address: read_string(r, 255)?,
            server_port: read_u16(r)?,
            next_state: NextState::from_id(read_var_int(r)?)?,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StatusRequest;

impl Packet for StatusRequest {
    const ID: i32 = 0x00;

    fn encode_body(&self, _out: &mut Vec<u8>) -> Result<()> {
        Ok(())
    }

    fn decode_body<R: Read>(_r: &mut R) -> Result<Self> {
        Ok(Self)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatusResponse {
    pub json: String,
}

impl Packet for StatusResponse {
    const ID: i32 = 0x00;

    fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
        write_string(out, &self.json, MAX_STATUS_CHARS)
    }

    fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
        Ok(Self {
            json: read_string(r, MAX_STATUS_CHARS)?,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ping {
    pub payload: i64,
}

impl Packet for Ping {
    const ID: i32 = 0x01;

    fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
        write_i64(out, self.payload);
        Ok(())
    }

    fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
        Ok(Self {
            payload: read_i64(r)?,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pong {
    pub payload: i64,
}

impl Packet for Pong {
    const ID: i32 = 0x01;

    fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
        write_i64(out, self.payload);
        Ok(())
    }

    fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
        Ok(Self {
            payload: read_i64(r)?,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoginStart {
    pub name: String,
}

impl Packet for LoginStart {
    const ID: i32 = 0x00;

    fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
        write_string(out, &self.name, 16)
    }

    fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
        Ok(Self {
            name: read_string(r, 16)?,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoginDisconnect {
    pub reason: String,
}

impl Packet for LoginDisconnect {
    const ID: i32 = 0x00;

    fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
        write_string(out, &self.reason, MAX_STRING_CHARS)
    }

    fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
        Ok(Self {
            reason: read_string(r, MAX_STRING_CHARS)?,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EncryptionRequest {
    pub server_id: String,
    pub public_key: Vec<u8>,
    pub verify_token: Vec<u8>,
}

impl EncryptionRequest {
    pub fn decode(payload: &[u8]) -> Result<Self> {
        <Self as Packet>::decode(payload)
    }
}

impl Packet for EncryptionRequest {
    const ID: i32 = 0x01;

    fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
        write_string(out, &self.server_id, 20)?;
        write_byte_array(out, &self.public_key, MAX_KEY_BYTES)?;
        write_byte_array(out, &self.verify_token, MAX_KEY_BYTES)
    }

    fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
        Ok(Self {
            server_id: read_string(r, 20)?,
            public_key: read_byte_array(r, MAX_KEY_BYTES)?,
            verify_token: read_byte_array(r, MAX_KEY_BYTES)?,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EncryptionResponse {
    pub shared_secret: Vec<u8>,
    pub verify_token: Vec<u8>,
}

impl Packet for EncryptionResponse {
    const ID: i32 = 0x01;

    fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
        write_byte_array(out, &self.shared_secret, MAX_KEY_BYTES)?;
        write_byte_array(out, &self.verify_token, MAX_KEY_BYTES)
    }

    fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
        Ok(Self {
            shared_secret: read_byte_array(r, MAX_KEY_BYTES)?,
            verify_token: read_byte_array(r, MAX_KEY_BYTES)?,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoginSuccess {
    pub uuid: String,
    pub name: String,
}

impl Packet for LoginSuccess {
    const ID: i32 = 0x02;

    fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
        write_string(out, &self.uuid, 36)?;
        write_string(out, &self.name, 16)
    }

    fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
        Ok(Self {
            uuid: read_string(r, 36)?,
            name: read_string(r, 16)?,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SetCompression {
    pub threshold: i32,
}

impl Packet for SetCompression {
    const ID: i32 = 0x03;

    fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
        write_var_int(out, self.threshold);
        Ok(())
    }

    fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
        Ok(Self {
            threshold: read_var_int(r)?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn round_trip<P: Packet + PartialEq + std::fmt::Debug>(p: P) {
        let bytes = p.encode().unwrap();
        assert_eq!(P::decode(&bytes).unwrap(), p);
        crate::mutation::packet::<P>(&bytes);
    }

    #[test]
    fn handshake_bytes_and_round_trip() {
        let p = Handshake {
            protocol_version: PROTOCOL_VERSION,
            server_address: "localhost".into(),
            server_port: 25565,
            next_state: NextState::Status,
        };
        let bytes = p.encode().unwrap();
        let mut expected = vec![0x00, 47, 9];
        expected.extend_from_slice(b"localhost");
        expected.extend_from_slice(&[0x63, 0xdd, 0x01]);
        assert_eq!(bytes, expected);
        round_trip(p);
        round_trip(Handshake {
            protocol_version: 47,
            server_address: "a".into(),
            server_port: 1,
            next_state: NextState::Login,
        });
    }

    #[test]
    fn handshake_invalid_next_state() {
        let mut bytes = Handshake {
            protocol_version: 47,
            server_address: "a".into(),
            server_port: 1,
            next_state: NextState::Login,
        }
        .encode()
        .unwrap();
        let last = bytes.len() - 1;
        bytes[last] = 3;
        assert!(matches!(
            Handshake::decode(&bytes),
            Err(Error::InvalidNextState(3))
        ));
    }

    #[test]
    fn status_and_ping_packets() {
        round_trip(StatusRequest);
        round_trip(StatusResponse {
            json: "{\"a\":1}".into(),
        });
        round_trip(Ping { payload: -42 });
        round_trip(Pong { payload: i64::MAX });
        assert_eq!(StatusRequest.encode().unwrap(), vec![0x00]);
        assert_eq!(
            Ping { payload: 1 }.encode().unwrap(),
            vec![0x01, 0, 0, 0, 0, 0, 0, 0, 1]
        );
    }

    #[test]
    fn login_packets() {
        round_trip(LoginStart {
            name: "Steve".into(),
        });
        round_trip(LoginDisconnect {
            reason: "{\"text\":\"bye\"}".into(),
        });
        round_trip(LoginSuccess {
            uuid: "00000000-0000-0000-0000-000000000000".into(),
            name: "Steve".into(),
        });
        round_trip(SetCompression { threshold: 256 });
        assert_eq!(
            SetCompression { threshold: 256 }.encode().unwrap(),
            vec![0x03, 0x80, 0x02]
        );
        assert!(
            LoginStart {
                name: "x".repeat(17)
            }
            .encode()
            .is_err()
        );
    }

    #[test]
    fn encryption_request_decode() {
        let p = EncryptionRequest {
            server_id: String::new(),
            public_key: vec![1, 2, 3, 4],
            verify_token: vec![9, 8, 7, 6],
        };
        let bytes = p.encode().unwrap();
        assert_eq!(EncryptionRequest::decode(&bytes).unwrap(), p);
        round_trip(EncryptionResponse {
            shared_secret: vec![1; 128],
            verify_token: vec![2; 128],
        });
    }

    #[test]
    fn malformed_or_oversized_encryption_requests_are_rejected() {
        let mut oversized_key = Vec::new();
        write_var_int(&mut oversized_key, EncryptionRequest::ID);
        write_string(&mut oversized_key, "", 20).unwrap();
        write_var_int(&mut oversized_key, (MAX_KEY_BYTES + 1) as i32);
        oversized_key.extend(std::iter::repeat_n(0, MAX_KEY_BYTES + 1));
        write_var_int(&mut oversized_key, 4);
        oversized_key.extend([1, 2, 3, 4]);
        assert!(matches!(
            EncryptionRequest::decode(&oversized_key),
            Err(Error::ArrayTooLong { .. })
        ));

        let mut huge_length = Vec::new();
        write_var_int(&mut huge_length, EncryptionRequest::ID);
        write_string(&mut huge_length, "", 20).unwrap();
        write_var_int(&mut huge_length, i32::MAX);
        assert!(matches!(
            EncryptionRequest::decode(&huge_length),
            Err(Error::ArrayTooLong { .. })
        ));

        let mut negative = Vec::new();
        write_var_int(&mut negative, EncryptionRequest::ID);
        write_string(&mut negative, "", 20).unwrap();
        write_var_int(&mut negative, -1);
        assert!(matches!(
            EncryptionRequest::decode(&negative),
            Err(Error::NegativeLength(-1))
        ));

        let mut long_id = Vec::new();
        write_var_int(&mut long_id, EncryptionRequest::ID);
        write_string(&mut long_id, &"x".repeat(21), 21).unwrap();
        assert!(matches!(
            EncryptionRequest::decode(&long_id),
            Err(Error::StringTooLong { .. })
        ));

        let valid = EncryptionRequest {
            server_id: "abc".into(),
            public_key: vec![9; 162],
            verify_token: vec![1, 2, 3, 4],
        }
        .encode()
        .unwrap();
        for cut in [1, 5, 100, valid.len() - 1] {
            assert!(EncryptionRequest::decode(&valid[..cut]).is_err(), "{cut}");
        }
        let mut trailing = valid.clone();
        trailing.push(0);
        assert!(matches!(
            EncryptionRequest::decode(&trailing),
            Err(Error::TrailingBytes(1))
        ));
    }

    #[test]
    fn wrong_id_and_trailing_bytes() {
        let bytes = Ping { payload: 1 }.encode().unwrap();
        assert!(matches!(
            SetCompression::decode(&bytes),
            Err(Error::UnexpectedPacket {
                expected: 0x03,
                got: 0x01
            })
        ));
        let mut bytes = bytes;
        bytes.push(0);
        assert!(matches!(Ping::decode(&bytes), Err(Error::TrailingBytes(1))));
        assert_eq!(packet_id(&bytes).unwrap(), 1);
    }
}
