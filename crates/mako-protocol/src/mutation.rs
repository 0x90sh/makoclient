//! Feeds the packet decoders damaged copies of valid packets. A decoder may refuse them, but it
//! must never panic: the release build ends the whole client on a panic.

use std::time::{Duration, Instant};

use crate::packet::Packet;
use crate::play::ClientboundPacket;

const ROUNDS: usize = 200;
const MAX_CUTS: usize = 256;
const MAX_TIME: Duration = Duration::from_secs(5);

struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Self(seed | 1)
    }

    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
}

/// VarInts and big-endian integers at their limits.
const LENGTHS: [&[u8]; 8] = [
    &[0xff, 0xff, 0xff, 0xff, 0x07],
    &[0xff, 0xff, 0xff, 0xff, 0x0f],
    &[0x80, 0x80, 0x80, 0x80, 0x08],
    &[0x7f, 0xff, 0xff, 0xff],
    &[0x80, 0x00, 0x00, 0x00],
    &[0xff, 0xff],
    &[0x00],
    &[0x7f, 0xf8, 0, 0, 0, 0, 0, 0],
];

fn damage(rng: &mut Rng, bytes: &mut Vec<u8>) {
    for _ in 0..=rng.below(3) {
        let at = rng.below(bytes.len() + 1);
        match rng.below(6) {
            0 => bytes.truncate(at),
            1 => {
                if let Some(byte) = bytes.get_mut(at) {
                    *byte ^= 1 << rng.below(8);
                }
            }
            2 => {
                if let Some(byte) = bytes.get_mut(at) {
                    *byte = rng.next() as u8;
                }
            }
            3 => {
                let value = LENGTHS[rng.below(LENGTHS.len())];
                let end = (at + value.len()).min(bytes.len());
                bytes.splice(at..end, value.iter().copied());
            }
            4 => {
                let end = (at + rng.below(16)).min(bytes.len());
                let copy = bytes[at..end].to_vec();
                bytes.splice(at..at, copy);
            }
            _ => {
                let extra: Vec<u8> = (0..rng.below(24)).map(|_| rng.next() as u8).collect();
                bytes.splice(at..at, extra);
            }
        }
    }
}

fn seed_of(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |hash, &byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x100_0000_01b3)
    })
}

fn survives(valid: &[u8], decode: impl Fn(&[u8])) {
    let run = |bytes: &[u8]| {
        let started = Instant::now();
        decode(bytes);
        assert!(started.elapsed() < MAX_TIME, "{} bytes", bytes.len());
    };
    for len in 0..valid.len().min(MAX_CUTS) {
        run(&valid[..len]);
    }
    let mut rng = Rng::new(seed_of(valid));
    for _ in 0..ROUNDS {
        let mut bytes = valid.to_vec();
        damage(&mut rng, &mut bytes);
        run(&bytes);
    }
}

pub(crate) fn packet<P: Packet>(valid: &[u8]) {
    survives(valid, |bytes| drop(P::decode(bytes)));
}

/// Decodes a 1.8.9 packet and what the client decodes from its body later.
fn decode_189(bytes: &[u8]) {
    use crate::play::clientbound::{ChunkDataView, MapChunkBulkView};
    use crate::play::players::{EntityMetadata, metadata_entries, metadata_flags};
    use crate::play::server_ui::boss_metadata;
    match ClientboundPacket::decode(bytes) {
        Ok(ClientboundPacket::ChunkData(p)) => drop(p.column_or_empty(true)),
        Ok(ClientboundPacket::MapChunkBulk(p)) => drop(p.columns()),
        Ok(ClientboundPacket::Explosion(p)) => drop(p.affected_blocks().count()),
        Ok(ClientboundPacket::SpawnMob(p)) => {
            drop(metadata_entries(&p.metadata));
            drop(boss_metadata(&p.metadata));
        }
        Ok(ClientboundPacket::EntityMetadata(p)) => drop(metadata_entries(&p.metadata)),
        _ => {}
    }
    // The connection reads these three where they lie in its buffer.
    if let Ok(chunk) = ChunkDataView::decode(bytes) {
        drop(chunk.column_or_empty(true));
    }
    if let Ok(chunks) = MapChunkBulkView::decode(bytes) {
        drop(chunks.columns().map(Iterator::count));
    }
    if let Ok((_, metadata)) = EntityMetadata::split(bytes) {
        drop(metadata_entries(metadata));
        drop(metadata_flags(metadata));
        drop(boss_metadata(metadata));
    }
}

fn random_bodies(ids: std::ops::Range<i32>, decode: impl Fn(&[u8])) {
    const BODIES: usize = 400;
    let mut rng = Rng::new(7);
    for id in ids {
        for _ in 0..BODIES {
            let mut bytes = Vec::new();
            crate::codec::write_var_int(&mut bytes, id);
            // Small bytes make counts, flags and lengths that lead on into the packet.
            let small = rng.below(2) == 0;
            for _ in 0..rng.below(120) {
                let byte = rng.next() as u8;
                bytes.push(if small && rng.below(3) > 0 {
                    byte & 7
                } else {
                    byte
                });
            }
            decode(&bytes);
        }
    }
}

#[test]
fn random_packets_never_panic() {
    random_bodies(0..0x4a, decode_189);
    random_bodies(0..0x8d, |bytes| {
        drop(crate::v774::play::clientbound::decode(bytes));
    });
    random_bodies(0..0x14, |bytes| {
        drop(crate::v774::configuration::clientbound::decode(bytes));
    });
}

#[test]
fn damaged_recorded_packets_never_panic() {
    const PER_ID: usize = 6;
    const LONGEST: usize = 64 * 1024;
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../mako-difftest/recordings/astralmc-join-check.makorec"
    );
    let file = std::fs::File::open(path).unwrap();
    let mut reader = crate::recording::RecordingReader::new(file).unwrap();
    let mut seen = std::collections::HashMap::<u8, usize>::new();
    while let Ok(Some(record)) = reader.next_record() {
        let Some(&id) = record.payload.first() else {
            continue;
        };
        let count = seen.entry(id).or_default();
        *count += 1;
        if *count <= PER_ID && record.payload.len() <= LONGEST {
            survives(&record.payload, decode_189);
        }
    }
    assert!(seen.len() > 10, "{} kinds of packets", seen.len());
}

fn der(tag: u8, body: &[u8]) -> Vec<u8> {
    let mut out = vec![tag];
    if body.len() < 128 {
        out.push(body.len() as u8);
    } else {
        out.extend([0x82, (body.len() >> 8) as u8, body.len() as u8]);
    }
    out.extend(body);
    out
}

fn der_integer(bytes: &[u8]) -> Vec<u8> {
    let mut value: Vec<u8> = bytes.iter().copied().skip_while(|&b| b == 0).collect();
    if value.first().is_none_or(|b| b & 0x80 != 0) {
        value.insert(0, 0);
    }
    der(2, &value)
}

/// The server sends the key the shared secret is encrypted with.
#[test]
fn odd_public_keys_never_panic() {
    let algorithm = der(
        0x30,
        &[6, 9, 0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 1, 1, 1, 5, 0],
    );
    for bits in [0usize, 1, 2, 7, 8, 64, 65, 96, 128, 1023, 1024, 1025] {
        for low in [0u8, 1, 2, 0xff] {
            for exponent in [
                &[0u8][..],
                &[1],
                &[2],
                &[3],
                &[1, 0, 1],
                &[0xff; 8],
                &[0xff; 200],
            ] {
                let mut modulus = vec![0u8; bits.div_ceil(8)];
                if let Some(first) = modulus.first_mut() {
                    *first = 1 << ((bits + 7) % 8);
                }
                if let Some(last) = modulus.last_mut() {
                    *last |= low;
                }
                let key = der(
                    0x30,
                    &[der_integer(&modulus), der_integer(exponent)].concat(),
                );
                let key = der(3, &[&[0][..], &key].concat());
                let key = der(0x30, &[algorithm.clone(), key].concat());
                drop(crate::crypto::encrypt_for_server(&key, &[1; 16]));
            }
        }
    }
}
