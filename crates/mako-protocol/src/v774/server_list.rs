//! The server list ping of the 1.21.11 client, measured on the real one (`list.json` in
//! `scenarios/1.21.11-network`): the handshake carries the typed address, odd fields of an answer
//! only cost themselves, and a server that gives no answer is asked the way clients before 1.7
//! did.

use std::io::{BufReader, Read, Write};
use std::net::TcpStream;
use std::sync::LazyLock;
use std::time::{Duration, Instant};

use serde_json::Value;

use super::PROTOCOL;
use crate::codec::{read_u8, read_u16};
use crate::error::{Error, Result};
use crate::frame::FrameCodec;
use crate::packet::{Handshake, NextState, Packet, Ping, Pong, StatusRequest, StatusResponse};
use crate::resolve::Endpoint;
use crate::status::{self, Players, Status, Version};

/// What the list shows for a server that does not say its version.
const OLD: &str = "Old";
const LEGACY_CHANNEL: &str = "MC|PingHost";
/// The protocol number in the old ping (recorded).
const LEGACY_PROTOCOL: u8 = 0x7f;
const MAX_LEGACY_CHARS: u16 = 4096;

/// The number in the ping is a clock in milliseconds that started with the game (recorded: 10814 in
/// the first list ping, then as many more as time went by).
static CLOCK: LazyLock<Instant> = LazyLock::new(Instant::now);

/// Starts the clock of the pings.
pub fn start_clock() {
    LazyLock::force(&CLOCK);
}

/// Asks `endpoint` for its status; `host` and `port` are what the player typed.
pub fn ping(endpoint: &Endpoint, host: &str, port: u16, timeout: Duration) -> Result<Status> {
    let mut stream = open(endpoint, timeout)?;
    let answer = ask(&mut stream, host, port);
    drop(stream);
    match answer {
        Ok((info, latency)) => Ok(read_status(&info, latency)),
        Err(error) => legacy(endpoint, host, port, timeout).map_err(|_| error),
    }
}

fn open(endpoint: &Endpoint, timeout: Duration) -> Result<TcpStream> {
    let stream = status::connect(&endpoint.host, endpoint.port, timeout)?;
    stream.set_read_timeout(Some(timeout))?;
    stream.set_write_timeout(Some(timeout))?;
    stream.set_nodelay(true)?;
    Ok(stream)
}

fn ask(stream: &mut TcpStream, host: &str, port: u16) -> Result<(Value, Option<Duration>)> {
    let codec = &FrameCodec::new();
    status::send(
        stream,
        codec,
        &Handshake {
            protocol_version: PROTOCOL,
            server_address: host.to_owned(),
            server_port: port,
            next_state: NextState::Status,
        },
    )?;
    status::send(stream, codec, &StatusRequest)?;
    let mut reader = BufReader::new(stream.try_clone()?);
    let response = StatusResponse::decode(&codec.read_frame(&mut reader)?)?;
    let info: Value = serde_json::from_str(&response.json).map_err(Error::InvalidStatus)?;
    if !info.is_object() {
        return Err(Error::InvalidStatus(serde::de::Error::custom(
            "not an object",
        )));
    }
    let started = Instant::now();
    let payload = i64::try_from(CLOCK.elapsed().as_millis()).unwrap_or(0);
    let latency = status::send(stream, codec, &Ping { payload })
        .and_then(|()| Pong::decode(&codec.read_frame(&mut reader)?))
        .ok()
        // Any number in the pong counts (`wrong_pong`).
        .map(|_| started.elapsed());
    Ok((info, latency))
}

fn read_status(info: &Value, latency: Option<Duration>) -> Status {
    let number = |value: &Value| value.as_i64().and_then(|n| i32::try_from(n).ok());
    let version = &info["version"];
    let version = version["name"]
        .as_str()
        .zip(number(&version["protocol"]))
        .map_or_else(
            || Version {
                name: OLD.into(),
                protocol: 0,
            },
            |(name, protocol)| Version {
                name: name.into(),
                protocol,
            },
        );
    let players = &info["players"];
    let players = number(&players["max"])
        .zip(number(&players["online"]))
        .map(|(max, online)| Players { max, online });
    Status {
        version: Some(version),
        players,
        description: info["description"].clone(),
        favicon: info["favicon"].as_str().map(str::to_owned),
        latency,
    }
}

fn utf16(text: &str) -> Vec<u8> {
    text.encode_utf16().flat_map(u16::to_be_bytes).collect()
}

/// The question of clients before 1.7: `FE 01`, then the plugin message `MC|PingHost`.
fn legacy_question(host: &str, port: u16) -> Result<Vec<u8>> {
    let length = |bytes: usize| {
        u16::try_from(bytes).map_err(|_| Error::StringTooLong {
            len: bytes,
            max: usize::from(u16::MAX),
        })
    };
    let name = utf16(host);
    let mut out = vec![0xfe, 0x01, 0xfa];
    out.extend(length(LEGACY_CHANNEL.len())?.to_be_bytes());
    out.extend(utf16(LEGACY_CHANNEL));
    out.extend(length(name.len() + 7)?.to_be_bytes());
    out.push(LEGACY_PROTOCOL);
    out.extend(length(name.len() / 2)?.to_be_bytes());
    out.extend(name);
    out.extend(i32::from(port).to_be_bytes());
    Ok(out)
}

fn legacy(endpoint: &Endpoint, host: &str, port: u16, timeout: Duration) -> Result<Status> {
    let mut stream = open(endpoint, timeout)?;
    let started = Instant::now();
    stream.write_all(&legacy_question(host, port)?)?;
    legacy_answer(&mut stream, || started.elapsed())
}

fn legacy_answer(stream: &mut impl Read, elapsed: impl Fn() -> Duration) -> Result<Status> {
    if read_u8(stream)? != 0xff {
        return Err(Error::UnexpectedEof);
    }
    let length = read_u16(stream)?;
    if length > MAX_LEGACY_CHARS {
        return Err(Error::StringTooLong {
            len: usize::from(length),
            max: usize::from(MAX_LEGACY_CHARS),
        });
    }
    let units: Vec<u16> = (0..length)
        .map(|_| read_u16(stream))
        .collect::<Result<_>>()?;
    let text = String::from_utf16_lossy(&units);
    let mut fields = text.split('\0');
    if fields.next() != Some("\u{a7}1") {
        return Err(Error::UnexpectedEof);
    }
    let mut next = || fields.next().unwrap_or_default();
    let number = |text: &str| text.parse().unwrap_or(-1);
    let protocol = number(next());
    let name = next().to_owned();
    let motd = next().to_owned();
    let online = number(next());
    let max = number(next());
    Ok(Status {
        version: Some(Version { name, protocol }),
        players: Some(Players { max, online }),
        description: Value::String(motd),
        favicon: None,
        latency: Some(elapsed()),
    })
}
