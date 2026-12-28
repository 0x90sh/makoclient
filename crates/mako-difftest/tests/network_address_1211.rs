//! Addresses and server list pings on 1.21.11 against the real client: SRV records, the name in
//! the handshake, the id of a player without an account, odd status answers and the ping of
//! clients before 1.7. Recorded by Oracle traces runs 52112146328, 52112143183 and 52174349774
//! (reverse names, two SRV records) from `scenarios/1.21.11-network/dns.json` and `list.json`, and
//! 52340864739 (transfers) from `dns_transfer.json`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod network_fixture;

use std::io::{Read, Write};
use std::net::{IpAddr, Shutdown, TcpListener};
use std::time::Duration;

use mako_protocol::Packet;
use mako_protocol::packet::Handshake;
use mako_protocol::resolve::{Endpoint, split_address};
use mako_protocol::v774::address::{find_with, named, offline_uuid};
use mako_protocol::v774::login::LoginStart;
use mako_protocol::v774::server_list::ping;
use network_fixture::{connections, hex, json, unhex};
use serde_json::Value;

/// The zone of `tools/fixture-dns.py`: the first record of each answer.
fn record(name: &str) -> Option<Endpoint> {
    let port = match name.to_ascii_lowercase().as_str() {
        "_minecraft._tcp.srv.mako.test" | "_minecraft._tcp.owt.mako.test" => 25599,
        "_minecraft._tcp.two.mako.test" => 25565,
        _ => return None,
    };
    Some(Endpoint {
        host: "host.mako.test.".into(),
        port,
    })
}

/// The reverse names of that zone and of the recording machine, those that lead back.
fn pointer(address: IpAddr) -> Option<String> {
    match address.to_string().as_str() {
        "127.0.0.1" => Some("localhost".into()),
        "127.0.0.2" => Some("ptr.mako.test".into()),
        _ => None,
    }
}

fn scenario(file: &str, name: &str) -> Value {
    json(&format!("scenarios/1.21.11-network/{file}.json"))
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["name"] == name)
        .unwrap()
        .clone()
}

#[test]
fn joins_look_up_and_announce_the_address_like_the_real_client() {
    for name in [
        "srv",
        "srv_default_port_typed",
        "srv_other_port_typed",
        "no_srv",
        "srv_upper_case",
        "trailing_dot",
        "warmup",
        "by_reverse_name",
        "by_false_reverse_name",
        "srv_two",
        "srv_two_reversed",
    ] {
        let typed = scenario("dns", name)["address"]
            .as_str()
            .unwrap()
            .to_owned();
        let (host, port) = split_address(&typed).unwrap();
        let address = named(find_with(&record, &host, port), pointer);
        let real = connections("dns", name).remove(0);
        assert_eq!(address.endpoint.port, real["port"], "{name}");
        assert_eq!(address.endpoint.port, real["handshake"]["port"], "{name}");
        assert_eq!(address.announced, real["handshake"]["host"], "{name}");
    }
}

/// The address of a Transfer packet is looked up like a typed one, also after a join by an SRV
/// record.
#[test]
fn transfers_look_up_and_announce_the_address_like_the_real_client() {
    for name in [
        "transfer_srv",
        "transfer_srv_other_port",
        "transfer_name",
        "transfer_after_srv",
    ] {
        let transfer = scenario("dns_transfer", name)["script"][0].clone();
        let host = transfer["host"].as_str().unwrap();
        let port = u16::try_from(transfer["port"].as_u64().unwrap()).unwrap();
        let address = named(find_with(&record, host, Some(port)), pointer);
        let real = connections("dns_transfer", name).remove(1);
        assert_eq!(address.endpoint.port, real["port"], "{name}");
        assert_eq!(address.endpoint.port, real["handshake"]["port"], "{name}");
        assert_eq!(address.announced, real["handshake"]["host"], "{name}");
        assert_eq!(real["handshake"]["intent"], 3, "{name}");
    }
}

#[test]
fn a_player_without_an_account_has_the_real_clients_id() {
    let real = connections("dns", "srv").remove(0);
    let login = real["events"].as_array().unwrap()[1].clone();
    let wire = unhex(login["hex"].as_str().unwrap());
    let login = LoginStart::decode_body(&mut wire.as_slice()).unwrap();
    assert_eq!(login.uuid, offline_uuid(&login.name));
}

fn read_some(stream: &mut impl Read, want: usize) -> Vec<u8> {
    let mut out = vec![0; want];
    let mut got = 0;
    while got < want {
        match stream.read(&mut out[got..]) {
            Ok(0) | Err(_) => break,
            Ok(n) => got += n,
        }
    }
    out.truncate(got);
    out
}

/// Answers like the fixture did; gives the first bytes of each connection.
fn serve(scenario: &Value, connections: usize) -> (u16, std::thread::JoinHandle<Vec<Vec<u8>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let status = scenario["status"].as_str().map(str::to_owned);
    let pong = scenario["pong"].as_str().unwrap_or("ok").to_owned();
    let legacy = scenario["legacy"].as_str().map(str::to_owned);
    let handle = std::thread::spawn(move || {
        let mut seen = Vec::new();
        for _ in 0..connections {
            let (mut stream, _) = listener.accept().unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            let first = read_some(&mut stream, 1);
            if first == [0xfe] {
                let mut question = first;
                question.extend(read_some(&mut stream, 2 + 2 + 22 + 2));
                let rest = usize::from(u16::from_be_bytes([question[27], question[28]]));
                question.extend(read_some(&mut stream, rest));
                if let Some(text) = &legacy {
                    let units: Vec<u16> = text.encode_utf16().collect();
                    let mut answer = vec![0xff];
                    answer.extend((units.len() as u16).to_be_bytes());
                    answer.extend(units.iter().flat_map(|u| u.to_be_bytes()));
                    stream.write_all(&answer).unwrap();
                }
                seen.push(question);
                continue;
            }
            let body = read_some(&mut stream, usize::from(first[0]));
            seen.push(body);
            assert_eq!(read_some(&mut stream, 2), [1, 0], "status request");
            let Some(status) = &status else {
                continue;
            };
            let mut answer = vec![0];
            mako_protocol::codec::write_string(&mut answer, status, 32767).unwrap();
            let mut frame = Vec::new();
            mako_protocol::codec::write_var_int(&mut frame, answer.len() as i32);
            frame.extend(answer);
            stream.write_all(&frame).unwrap();
            let question = read_some(&mut stream, 10);
            if question.len() < 10 {
                continue;
            }
            let answer = match pong.as_str() {
                "none" => {
                    let _ = stream.shutdown(Shutdown::Write);
                    continue;
                }
                "wrong" => [9, 1, 0, 0, 0, 0, 0, 0, 0, 1],
                _ => question.try_into().unwrap(),
            };
            stream.write_all(&answer).unwrap();
        }
        seen
    });
    (port, handle)
}

fn shown(name: &str) -> Value {
    json("traces/1.21.11-network/list-shown.json")
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["scenario"] == name && e["label"] == "list")
        .unwrap()
        .clone()
}

#[test]
fn the_server_list_understands_what_the_real_one_does() {
    for name in [
        "normal",
        "by_name",
        "no_pong",
        "wrong_pong",
        "no_version",
        "no_players",
        "no_description",
        "odd_sample",
        "text_numbers",
        "bad_favicon",
        "empty_object",
        "not_json",
        "closes",
        "other_version",
    ] {
        let real = connections("list", name);
        let typed = scenario("list", name);
        let host = typed["address"]
            .as_str()
            .map_or("127.0.0.1", |address| address.split(':').next().unwrap());
        let (port, server) = serve(&typed, real.len());
        let endpoint = Endpoint {
            host: "127.0.0.1".into(),
            port,
        };
        let status = ping(&endpoint, host, 25599, Duration::from_secs(5)).unwrap();
        let seen = server.join().unwrap();
        let handshake = Handshake::decode(&seen[0]).unwrap();
        assert_eq!(handshake.server_address, real[0]["handshake"]["host"]);
        assert_eq!(handshake.server_port, real[0]["handshake"]["port"]);
        assert_eq!(handshake.protocol_version, real[0]["handshake"]["protocol"]);
        assert_eq!(handshake.next_state.id(), 1);
        if let Some(old) = real.get(1) {
            assert_eq!(hex(&seen[1]), old["legacy"], "{name}");
        }

        let list = shown(name);
        let version = status.version.clone().unwrap();
        assert_eq!(version.name, list["version"], "{name}");
        // After the old ping the real list keeps its own number and marks the server.
        if real.len() == 1 {
            assert_eq!(version.protocol, list["protocol"], "{name}");
        } else {
            assert_ne!(version.protocol, 774, "{name}");
        }
        let players = status
            .players
            .as_ref()
            .map(|p| format!("{}/{}", p.online, p.max));
        assert_eq!(players.as_deref(), list["players"].as_str(), "{name}");
        assert_eq!(status.motd(), list["motd"], "{name}");
        assert_eq!(status.latency.is_some(), name != "no_pong", "{name}");
    }
}

#[test]
fn a_server_that_answers_neither_ping_is_offline() {
    let (port, server) = serve(&scenario("list", "closes_without_legacy"), 2);
    let endpoint = Endpoint {
        host: "127.0.0.1".into(),
        port,
    };
    assert!(ping(&endpoint, "127.0.0.1", 25599, Duration::from_secs(5)).is_err());
    assert_eq!(server.join().unwrap().len(), 2);
}
