//! Replays the server side of a connection the real 1.21.11 client made to
//! `tools/net-fixture-server.py` (`traces/1.21.11-network/*.json`) to our client.

#![allow(dead_code, clippy::unwrap_used, clippy::expect_used)]

use std::collections::HashMap;
use std::fs;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::thread::JoinHandle;
use std::time::Duration;

use mako_protocol::FrameCodec;
use serde_json::Value;

pub const CONFIG_BRAND: i64 = 0x02;
pub const PLAY_TICK_END: i64 = 0x0c;

pub fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

pub fn json(path: &str) -> Value {
    serde_json::from_str(&fs::read_to_string(root().join(path)).unwrap()).unwrap()
}

pub fn unhex(text: &str) -> Vec<u8> {
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).unwrap())
        .collect()
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// The packets in what the server sent: id and body.
pub fn packets(mut frames: &[u8]) -> Vec<(i32, Vec<u8>)> {
    let mut out = Vec::new();
    while !frames.is_empty() {
        let digits = 1 + frames.iter().position(|byte| byte & 0x80 == 0).unwrap();
        let length = frames[..digits]
            .iter()
            .rev()
            .fold(0, |sum, byte| sum << 7 | usize::from(byte & 0x7f));
        let (packet, rest) = frames[digits..].split_at(length);
        // The ids from 0x80 on take two bytes; none of them matters here.
        out.push((i32::from(packet[0]), packet[1..].to_vec()));
        frames = rest;
    }
    out
}

/// The connections of a recorded scenario of `traces/1.21.11-network/<file>.json`.
pub fn connections(file: &str, scenario: &str) -> Vec<Value> {
    let recorded = json(&format!("traces/1.21.11-network/{file}.json"));
    let found = recorded["scenarios"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["name"] == scenario)
        .unwrap_or_else(|| panic!("no scenario {scenario}"));
    found["connections"].as_array().unwrap().clone()
}

/// A packet the client sent: state, id and body.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sent {
    pub state: String,
    pub id: i64,
    pub hex: String,
    /// Compressed, as a server that has set a threshold expects of long packets.
    pub packed: bool,
}

/// What the real client sent on a recorded connection in login and configuration, without its
/// brand (the recorder's is "fabric").
pub fn sent_before_play(connection: &Value) -> Vec<Sent> {
    connection["events"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|e| e["dir"] == "in" && e["state"] != "play")
        .filter(|e| !(e["state"] == "config" && e["id"] == CONFIG_BRAND))
        .map(|e| Sent {
            state: e["state"].as_str().unwrap().into(),
            id: e["id"].as_i64().unwrap(),
            hex: e["hex"].as_str().unwrap().into(),
            packed: e.get("packed").is_some(),
        })
        .collect()
}

fn var_int(mut value: usize) -> Vec<u8> {
    let mut out = Vec::new();
    loop {
        let byte = (value & 0x7f) as u8;
        value >>= 7;
        if value == 0 {
            out.push(byte);
            return out;
        }
        out.push(byte | 0x80);
    }
}

fn frame(id: u8, body: &[u8]) -> Vec<u8> {
    let mut out = var_int(body.len() + 1);
    out.push(id);
    out.extend_from_slice(body);
    out
}

fn take_var_int(data: &mut &[u8]) -> usize {
    let mut value = 0;
    for shift in (0..35).step_by(7) {
        let byte = data[0];
        *data = &data[1..];
        value |= usize::from(byte & 0x7f) << shift;
        if byte & 0x80 == 0 {
            break;
        }
    }
    value
}

fn take_string(data: &mut &[u8]) -> Vec<u8> {
    let length = take_var_int(data);
    let (text, rest) = data.split_at(length);
    *data = rest;
    [var_int(length), text.to_vec()].concat()
}

/// A recorded Registry Data of names only, with an empty compound as each entry's data: the
/// game's own values are never logged (`own_data` in the fixture server).
fn with_data(names_only: &[u8]) -> Vec<u8> {
    let mut data = names_only;
    take_var_int(&mut data);
    data = &data[1..];
    let mut body = take_string(&mut data);
    let count = take_var_int(&mut data);
    body.extend(var_int(count));
    for _ in 0..count {
        body.extend(take_string(&mut data));
        data = &data[1..];
        body.extend([1, 10, 0]);
    }
    frame(0x07, &body)
}

/// The packets too long for the log: the recorded registries and tags.
fn long_frames() -> HashMap<String, Vec<u8>> {
    let mut out = HashMap::new();
    let join = json("traces/1.21.11-sound/join.json");
    for entry in &join["traffic"].as_array().unwrap()[..40] {
        if entry["name"] == "minecraft:registry_data" {
            let wire = unhex(entry["wire"].as_str().unwrap());
            let id = String::from_utf8(wire[1..1 + usize::from(wire[0])].to_vec()).unwrap();
            out.insert(id, frame(0x07, &wire));
        }
    }
    let tags = fs::read_to_string(root().join("fixtures/update-tags-1211.hex")).unwrap();
    out.insert("tags".into(), frame(0x0d, &unhex(tags.trim())));
    out
}

fn read_var_int(stream: &mut TcpStream) -> Option<usize> {
    let mut value = 0;
    for shift in (0..35).step_by(7) {
        let mut byte = [0];
        stream.read_exact(&mut byte).ok()?;
        value |= usize::from(byte[0] & 0x7f) << shift;
        if byte[0] & 0x80 == 0 {
            return Some(value);
        }
    }
    None
}

/// Id, body and whether it came compressed.
fn read_frame(stream: &mut TcpStream, codec: &FrameCodec) -> Option<(i64, Vec<u8>, bool)> {
    let mut data = vec![0; read_var_int(stream)?];
    stream.read_exact(&mut data).ok()?;
    let packed = codec.compression_threshold().is_some() && data[0] != 0;
    let data = codec.decode(&data).ok()?;
    Some((i64::from(data[0]), data[1..].to_vec(), packed))
}

/// Recorded frames as a server that has set a threshold sends them.
fn framed(codec: &FrameCodec, frames: Vec<u8>) -> Vec<u8> {
    if codec.compression_threshold().is_none() {
        return frames;
    }
    let mut out = Vec::new();
    for (id, body) in packets(&frames) {
        let payload = [&[id as u8], &body[..]].concat();
        codec.encode(&payload, &mut out).unwrap();
    }
    out
}

/// What a client sent to `replay`: the handshake's body and the packets in the shape of
/// `sent_before_play`.
pub struct Served {
    pub handshake: Vec<u8>,
    pub sent: Vec<Sent>,
    /// The client closed the connection after the last event, without another packet
    /// (`replay_until_left`).
    pub left: bool,
}

/// Plays the server's side of a recorded connection up to the end of configuration to whoever
/// connects to the port.
pub fn replay(connection: &Value) -> (u16, JoinHandle<Served>) {
    serve(connection, None)
}

/// The same; `played` runs after the last event, and then the server waits for the client to leave.
pub fn replay_until_left(
    connection: &Value,
    played: impl FnOnce() + Send + 'static,
) -> (u16, JoinHandle<Served>) {
    assert_eq!(connection["closed_by_client"], true);
    serve(connection, Some(Box::new(played)))
}

fn serve(
    connection: &Value,
    played: Option<Box<dyn FnOnce() + Send>>,
) -> (u16, JoinHandle<Served>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let events = connection["events"].as_array().unwrap().clone();
    let long = long_frames();
    let handle = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(10)))
            .unwrap();
        let mut sent = Vec::new();
        let mut handshake = Vec::new();
        let mut codec = FrameCodec::new();
        for event in events {
            if event["state"] == "play" {
                break;
            }
            if event["dir"] == "out" {
                let bytes = match event["frames"].as_str() {
                    Some(bytes) => unhex(bytes),
                    None if event["kind"] == "tags" => long["tags"].clone(),
                    None if event["own_data"] == true => {
                        with_data(&long[event["id"].as_str().unwrap()])
                    }
                    None => long[event["id"].as_str().unwrap()].clone(),
                };
                if stream.write_all(&framed(&codec, bytes)).is_err() {
                    break;
                }
                if event["kind"] == "set_compression" {
                    codec.set_compression(event["threshold"].as_i64().unwrap() as i32);
                }
                continue;
            }
            let Some((id, body, packed)) = read_frame(&mut stream, &codec) else {
                break;
            };
            if sent.is_empty() && handshake.is_empty() {
                handshake.clone_from(&body);
            }
            let state = event["state"].as_str().unwrap();
            if state == "config" && id == CONFIG_BRAND {
                continue;
            }
            sent.push(Sent {
                state: state.into(),
                id,
                hex: hex(&body),
                packed,
            });
        }
        let left = played.is_some_and(|played| {
            played();
            matches!(stream.read(&mut [0]), Ok(0))
        });
        Served {
            handshake,
            sent,
            left,
        }
    });
    (port, handle)
}
