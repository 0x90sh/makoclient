//! What the 1.21.11 client answers to chunk batches, against the real client. Recorded by
//! Oracle traces runs 52113181929 (`limbo.json`), 52113185383 (`more.json`), 52114080323
//! (`last.json`) and 52133057656 (`state.json`) from `scenarios/1.21.11-network`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod network_fixture;

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::time::{Duration, Instant};

use mako_protocol::v774::chunk_rate::ChunkRate;
use mako_protocol::v774::{self, ConnectOptions};
use network_fixture::{connections, unhex};
use serde_json::Value;

const CHUNK_BATCH_RECEIVED: i64 = 0x0a;

fn answers(events: &[Value]) -> Vec<f32> {
    events
        .iter()
        .filter(|e| e["dir"] == "in" && e["state"] == "play" && e["id"] == CHUNK_BATCH_RECEIVED)
        .map(|e| {
            let bytes = unhex(e["hex"].as_str().unwrap());
            f32::from_be_bytes(bytes.try_into().unwrap())
        })
        .collect()
}

fn events(file: &str, scenario: &str) -> Vec<Value> {
    let connection = connections(file, scenario).remove(0);
    connection["events"].as_array().unwrap().clone()
}

/// Seventy batches of 100000 chunks in no time: every sample is as small as one may be, so the
/// answers show the weight of the mean and where it stops growing, bit for bit.
#[test]
fn batches_that_take_no_time_have_the_recorded_answers() {
    let real = answers(&events("limbo-last", "chunk_rate_cap"));
    assert_eq!(real.len(), 71);
    let now = Instant::now();
    let mut rate = ChunkRate::new(now);
    for (nth, real) in real.into_iter().enumerate() {
        rate.start_batch(now);
        let ours = rate.finish_batch(100_000, now);
        assert_eq!(ours.to_bits(), real.to_bits(), "batch {nth}");
    }
}

/// A batch end without a start, an empty batch, a single chunk.
#[test]
fn odd_batches_have_the_recorded_answers() {
    let real = answers(&events("limbo", "chunk_batches"));
    let start = Instant::now();
    let mut rate = ChunkRate::new(start);
    rate.start_batch(start);
    let mut ours = vec![rate.finish_batch(9, start)];
    ours.push(rate.finish_batch(1, start + Duration::from_millis(500)));
    rate.start_batch(start + Duration::from_millis(800));
    ours.push(rate.finish_batch(0, start + Duration::from_millis(800)));
    rate.start_batch(start + Duration::from_millis(1100));
    ours.push(rate.finish_batch(1, start + Duration::from_millis(1100)));
    assert_eq!(ours, real[..4]);
}

/// Batches the fixture spread over 200 ms: 100 chunks (2 ms each) and 20 chunks (10 ms each). The
/// times are the server's, so the answers agree to 1 %.
#[test]
fn slow_batches_bring_the_answer_down_like_the_real_one() {
    for (scenario, chunks) in [("chunk_rate_scale", 100), ("chunk_rate_slow", 20)] {
        let events = events("limbo-more", scenario);
        let real = answers(&events);
        let at = |kind: &str| -> Vec<u64> {
            events
                .iter()
                .filter(|e| e["kind"] == kind)
                .map(|e| e["ms"].as_u64().unwrap())
                .collect()
        };
        let start = Instant::now();
        let mut rate = ChunkRate::new(start);
        rate.start_batch(start);
        let mut ours = vec![rate.finish_batch(9, start)];
        for (from, to) in at("chunk_batch_start")
            .into_iter()
            .zip(at("chunk_batch_end"))
        {
            rate.start_batch(start + Duration::from_millis(from));
            ours.push(rate.finish_batch(chunks, start + Duration::from_millis(to)));
        }
        assert_eq!(ours.len(), real.len(), "{scenario}");
        for (ours, real) in ours.iter().zip(&real) {
            assert!(
                (ours / real - 1.0).abs() < 0.01,
                "{scenario}: {ours} {real}"
            );
        }
    }
}

fn read_packet(stream: &mut TcpStream) -> (i64, Vec<u8>) {
    let mut length = 0;
    for shift in (0..35).step_by(7) {
        let mut byte = [0];
        stream.read_exact(&mut byte).unwrap();
        length |= usize::from(byte[0] & 0x7f) << shift;
        if byte[0] & 0x80 == 0 {
            break;
        }
    }
    let mut data = vec![0; length];
    stream.read_exact(&mut data).unwrap();
    (i64::from(data[0]), data[1..].to_vec())
}

/// Plays the server's side of a recorded connection to our session, without the packets too long
/// for the log, and gives the chunk answers. A recorded chunk batch becomes an empty one of the
/// same size.
fn answers_of_ours(events: &[Value]) -> Vec<f32> {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let client = std::thread::spawn(move || {
        let options = ConnectOptions::default();
        let session = v774::connect("127.0.0.1", port, "MakoOracle", 0, None, &options).unwrap();
        let mut play = session.play().unwrap();
        while play.next_event(&options).is_ok() {}
    });
    let (mut stream, _) = listener.accept().unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    let mut answers = Vec::new();
    for event in events {
        if event["dir"] == "out" {
            if event["kind"] == "chunk" {
                let size = event["chunks"].as_array().unwrap().len() as u8;
                stream.write_all(&[1, 0x0c, 2, 0x0b, size]).unwrap();
            } else if let Some(frames) = event["frames"].as_str() {
                stream.write_all(&unhex(frames)).unwrap();
            }
            continue;
        }
        let state = event["state"].as_str().unwrap();
        let answered = match state {
            "login" => true,
            // Known Packs, the end of the configuration.
            "config" => event["id"] == 0x07 || event["id"] == 0x03,
            // The chunk answer, the start of a configuration.
            _ => event["id"] == CHUNK_BATCH_RECEIVED || event["id"] == 0x0f,
        };
        if !answered {
            continue;
        }
        loop {
            let (id, body) = read_packet(&mut stream);
            if state == "play" && id == CHUNK_BATCH_RECEIVED {
                answers.push(f32::from_be_bytes(body.try_into().unwrap()));
            }
            if event["id"] == id {
                break;
            }
        }
    }
    drop(stream);
    client.join().unwrap();
    answers
}

/// The client that is configured again asks like a new one: 5.25 after the first quick batch.
#[test]
fn a_new_configuration_starts_the_rate_again() {
    for scenario in ["reconfigure", "reconfigure_new_packs"] {
        let events = events("limbo", scenario);
        let real = answers(&events);
        assert_eq!(real, [5.25, 5.25], "{scenario}");
        assert_eq!(answers_of_ours(&events), real, "{scenario}");
    }
}

/// A second Login without a configuration goes on with the rate of the first.
#[test]
fn a_second_login_keeps_the_rate() {
    let events = events("state", "rejoin_chunks");
    let real = answers(&events);
    assert_eq!(real.len(), 4);
    assert!(real.is_sorted());
    assert_eq!(answers_of_ours(&events), real);
}
