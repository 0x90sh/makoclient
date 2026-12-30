//! Who gets into a world that is open to the network, and as whom: the guests that joined the real
//! 1.21.11 client's world (`tools/lan-guest.py`, Oracle traces run 52754128808 from
//! `scenarios/1.21.11-lan-guests`) join ours, with a session service that answers the same. The
//! guests, their accounts and the service exist only there. Run 52754133769, where the host itself
//! has no account, says the same.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use mako_auth::Endpoints;
use mako_client_v774::v774_accounts::ask_at;
use mako_integrated_server::v774::{
    FlatBlocks, Guests, HostConfig, LanDoor, LocalServer, OpenWorld, PlayerMode, ServerConfig,
    TcpHost,
};
use mako_protocol::crypto::{
    CipherReader, CipherWriter, encrypt_for_server, server_hash, shared_secret,
};
use mako_protocol::frame::FrameCodec;
use mako_protocol::packet::{
    EncryptionResponse, Handshake, LoginDisconnect, NextState, Packet, SetCompression, packet_id,
};
use mako_protocol::v774::PROTOCOL;
use mako_protocol::v774::configuration::{clientbound as cfg_cb, serverbound as cfg_sb};
use mako_protocol::v774::login::{EncryptionRequest, LoginAcknowledged, LoginStart, LoginSuccess};
use mako_protocol::v774::play::clientbound as play_cb;
use serde_json::{Value, json};

/// The world ends for the host when a guest has its account: ours keeps the guest out instead.
const ENDS_THE_REAL_WORLD: &str = "host_account_other_name";

fn trace() -> Value {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/traces/1.21.11-lan-guests/guests.json"
    );
    serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
}

/// The session service of the recording: it answers for the guest that told it the hash.
struct Service {
    base: String,
    joined: Arc<Mutex<HashMap<String, Value>>>,
    asked: Arc<Mutex<Vec<String>>>,
    gone: Arc<AtomicBool>,
}

impl Service {
    fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let service = Self {
            base: format!("http://{}", listener.local_addr().unwrap()),
            joined: Arc::default(),
            asked: Arc::default(),
            gone: Arc::default(),
        };
        let (joined, asked) = (service.joined.clone(), service.asked.clone());
        let gone = service.gone.clone();
        std::thread::spawn(move || {
            while let Ok((stream, _)) = listener.accept() {
                if gone.load(Ordering::Relaxed) {
                    return;
                }
                let (joined, asked) = (joined.clone(), asked.clone());
                std::thread::spawn(move || answer(stream, &joined, &asked));
            }
        });
        service
    }

    fn stop(&self) {
        self.gone.store(true, Ordering::Relaxed);
        let _ = TcpStream::connect(self.base.trim_start_matches("http://"));
        std::thread::sleep(Duration::from_millis(100));
    }

    fn asked(&self) -> usize {
        self.asked.lock().unwrap().len()
    }
}

fn answer(
    mut stream: TcpStream,
    joined: &Mutex<HashMap<String, Value>>,
    asked: &Mutex<Vec<String>>,
) {
    let mut lines = BufReader::new(stream.try_clone().unwrap()).lines();
    let request = lines.next().unwrap().unwrap();
    for line in lines.map_while(Result::ok) {
        if line.is_empty() {
            break;
        }
    }
    let query = request.strip_prefix("GET /session/minecraft/hasJoined?serverId=");
    let (hash, rest) = query.unwrap().split_once('&').unwrap();
    assert!(rest.starts_with("username="), "{request}");
    asked.lock().unwrap().push(rest.to_owned());
    let guest = joined.lock().unwrap().get(hash).cloned();
    let (status, body) = match guest {
        None => (204, Value::Null),
        Some(guest) => {
            std::thread::sleep(Duration::from_secs(guest["hang"].as_u64().unwrap_or(0)));
            match guest["answer"].as_array() {
                Some(answer) => (answer[0].as_u64().unwrap(), answer[1].clone()),
                None => {
                    let mut profile = guest["account"].clone();
                    profile["properties"] = guest.get("properties").cloned().unwrap_or(json!([]));
                    (200, profile)
                }
            }
        }
    };
    let body = if body.is_null() {
        String::new()
    } else {
        body.to_string()
    };
    let head = format!(
        "HTTP/1.1 {status} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.write_all(head.as_bytes());
}

struct Guest {
    reader: CipherReader<BufReader<TcpStream>>,
    writer: CipherWriter<TcpStream>,
    codec: FrameCodec,
}

impl Guest {
    fn new(port: u16) -> Self {
        let stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(40)))
            .unwrap();
        let mut guest = Self {
            reader: CipherReader::new(BufReader::new(stream.try_clone().unwrap())),
            writer: CipherWriter::new(stream),
            codec: FrameCodec::new(),
        };
        guest.send(&Handshake {
            protocol_version: PROTOCOL,
            server_address: "127.0.0.1".into(),
            server_port: port,
            next_state: NextState::Login,
        });
        guest
    }

    fn send(&mut self, packet: &impl Packet) {
        self.send_bytes(&packet.encode().unwrap());
    }

    /// The host may be gone already.
    fn send_bytes(&mut self, payload: &[u8]) {
        let _ = self.codec.write_frame(&mut self.writer, payload);
    }

    fn read(&mut self) -> Option<Vec<u8>> {
        self.codec.read_frame(&mut self.reader).ok()
    }

    /// Answers the Encryption Request as `guest` does in the recording.
    fn answer(&mut self, request: &EncryptionRequest, guest: &Value, service: &Service) {
        let secret = shared_secret().unwrap();
        let hash = server_hash(&request.server_id, &secret, &request.public_key);
        if guest.get("account").is_some() {
            service.joined.lock().unwrap().insert(hash, guest.clone());
        }
        let encrypt = |data: &[u8]| encrypt_for_server(&request.public_key, data).unwrap();
        let mut answer = EncryptionResponse {
            shared_secret: encrypt(&secret),
            verify_token: encrypt(&request.verify_token),
        };
        match guest["do"].as_str() {
            Some("nothing") => return,
            Some("acknowledge") => return self.send(&LoginAcknowledged),
            Some("start_again") => return self.send(&start(guest)),
            Some("wrong_token") => {
                let mut token = request.verify_token.clone();
                token[0] ^= 1;
                answer.verify_token = encrypt(&token);
            }
            Some("garbage") => answer.shared_secret = vec![0x5a; answer.shared_secret.len()],
            Some("short_secret") => answer.shared_secret = encrypt(&secret[..8]),
            Some("no_acknowledge") | None => {
                self.send(&answer);
                self.reader.enable(&secret);
                self.writer.enable(&secret);
                return;
            }
            Some(other) => unreachable!("{other}"),
        }
        self.send(&answer);
    }
}

fn id_of(player: &Value) -> u128 {
    u128::from_str_radix(player["id"].as_str().unwrap(), 16).unwrap()
}

/// The Login Start of a guest: its account, with what it sends instead.
fn start(guest: &Value) -> LoginStart {
    let field = |key: &str| {
        let sent = &guest["sent"][key];
        if sent.is_null() {
            guest["account"][key].clone()
        } else {
            sent.clone()
        }
    };
    LoginStart {
        name: field("name").as_str().unwrap().into(),
        uuid: id_of(&json!({ "id": field("id") })),
    }
}

/// Joins as `spec` says. The events are named like in the recording; the connection comes back if
/// the guest is in the world.
fn join(port: u16, spec: &Value, service: &Service) -> (Vec<Value>, Option<Guest>) {
    let mut guest = Guest::new(port);
    let mut events = Vec::new();
    if spec["do"] != "handshake" {
        let start = start(spec);
        if start.name.chars().count() > 16 {
            let mut payload = vec![0, start.name.len() as u8];
            payload.extend_from_slice(start.name.as_bytes());
            payload.extend_from_slice(&start.uuid.to_be_bytes());
            guest.send_bytes(&payload);
        } else {
            guest.send(&start);
        }
    }
    loop {
        let Some(payload) = guest.read() else {
            events.push(json!({"kind": "closed"}));
            return (events, None);
        };
        match packet_id(&payload).unwrap() {
            LoginDisconnect::ID => {
                let reason = LoginDisconnect::decode(&payload).unwrap().reason;
                let reason: Value = serde_json::from_str(&reason).unwrap();
                events.push(json!({"kind": "disconnect", "reason": reason}));
            }
            EncryptionRequest::ID => {
                let request = EncryptionRequest::decode(&payload).unwrap();
                // The key as DER: a modulus of 1024 bits and 65537 have this length and end.
                assert_eq!(request.public_key.len(), 162);
                assert!(request.public_key.ends_with(&[2, 3, 1, 0, 1]));
                assert!(request.should_authenticate);
                events.push(
                    json!({"kind": "encryption_request", "server_id": request.server_id,
                    "key_bits": 1024, "exponent": 65537, "token": request.verify_token.len()}),
                );
                guest.answer(&request, spec, service);
            }
            SetCompression::ID => {
                let threshold = SetCompression::decode(&payload).unwrap().threshold;
                guest.codec.set_compression(threshold);
                events.push(json!({"kind": "compression", "threshold": threshold}));
            }
            LoginSuccess::ID => {
                let success = LoginSuccess::decode(&payload).unwrap();
                let properties: Vec<Value> = success
                    .properties
                    .iter()
                    .map(|p| json!({"name": p.name, "value": p.value, "signature": p.signature}))
                    .collect();
                events.push(
                    json!({"kind": "success", "id": format!("{:032x}", success.uuid),
                    "name": success.name, "properties": properties}),
                );
                if spec["do"] != "no_acknowledge" {
                    guest.send(&LoginAcknowledged);
                    configure(&mut guest);
                    let login = play_cb::Login::decode(&guest.read().unwrap()).unwrap();
                    let secure = u8::from(login.enforces_secure_chat);
                    events.push(json!({"kind": "joined", "enforces_secure_chat": secure}));
                    return (events, Some(guest));
                }
            }
            other => panic!("packet {other:#x} in the login"),
        }
    }
}

fn configure(guest: &mut Guest) {
    loop {
        let payload = guest.read().unwrap();
        match packet_id(&payload).unwrap() {
            cfg_cb::KnownPacks::ID => {
                guest.send(&cfg_sb::ClientInformation::default());
                guest.send(&cfg_sb::KnownPacks { packs: Vec::new() });
            }
            cfg_cb::FinishConfiguration::ID => {
                return guest.send(&cfg_sb::AcknowledgeFinishConfiguration);
            }
            _ => {}
        }
    }
}

/// How the visit of a guest that stayed ended.
fn end(mut guest: Guest, events: &mut Vec<Value>) {
    guest
        .writer
        .get_ref()
        .set_read_timeout(Some(Duration::from_millis(500)))
        .unwrap();
    loop {
        match guest.codec.read_frame(&mut guest.reader) {
            Ok(payload) if packet_id(&payload).unwrap() == play_cb::Disconnect::ID => {
                let reason = play_cb::Disconnect::decode(&payload).unwrap().reason;
                let key = reason.get("translate").and_then(|key| key.as_str());
                events.push(json!({"kind": "disconnect", "reason": {"translate": key}}));
                events.push(json!({"kind": "closed"}));
                assert!(guest.read().is_none(), "the host closes it");
                return;
            }
            Ok(_) => {}
            Err(_) => return events.push(json!({"kind": "left"})),
        }
    }
}

struct World {
    _owner: Guest,
    door: LanDoor,
    _host: TcpHost,
}

/// Our world with the host of the recording in it, open to this computer only.
fn world(host: &Value, service: &Service) -> World {
    let server = LocalServer::spawn(ServerConfig::default(), FlatBlocks::default()).unwrap();
    let hosted = TcpHost::start(server, HostConfig::localhost(0)).unwrap();
    let mut owner = Guest::new(hosted.local_addr().port());
    owner.send(&LoginStart {
        name: host["name"].as_str().unwrap().into(),
        uuid: id_of(host),
    });
    let success = LoginSuccess::decode(&owner.read().unwrap()).unwrap();
    assert_eq!(success.uuid, id_of(host));
    let door = hosted
        .open_to_lan(
            HostConfig::localhost(0),
            &OpenWorld {
                owner: &success.name,
                motd: "MakoOracle - mako-oracle",
                guests: Guests {
                    mode: PlayerMode::Survival,
                    commands: false,
                },
                ask: ask_at(Endpoints::local(&service.base)),
            },
        )
        .unwrap();
    World {
        _owner: owner,
        door,
        _host: hosted,
    }
}

/// The recording without what it is fine to differ in: the real reasons for broken packets name
/// classes of the game.
fn comparable(events: &Value) -> Vec<Value> {
    let mut events = events.as_array().unwrap().clone();
    for event in &mut events {
        if event["reason"]["translate"] == "disconnect.genericReason" {
            event["reason"] = json!({"translate": "disconnect.genericReason"});
        }
    }
    events
}

fn is_slow(guest: &Value) -> bool {
    let name = guest["probe"].as_str().unwrap();
    name.starts_with("silent") || guest.get("hang").is_some()
}

#[test]
fn guests_get_in_like_in_the_real_clients_world() {
    let trace = trace();
    let service = Service::start();
    let world = world(&trace["host"], &service);
    let port = world.door.port();
    let mut staying: Vec<(String, Vec<Value>, Vec<Value>, Guest)> = Vec::new();
    let mut compared = 0;
    for recorded in trace["guests"].as_array().unwrap() {
        let spec = &recorded["guest"];
        let name = spec["probe"].as_str().unwrap();
        if is_slow(spec) {
            continue;
        }
        if name == "service_gone" {
            // The recording let everybody go before this.
            for (name, mut events, expected, guest) in staying.drain(..) {
                end(guest, &mut events);
                assert_eq!(comparable(&events.into()), expected, "{name}");
            }
            std::thread::sleep(Duration::from_millis(500));
            service.stop();
        }
        let before = service.asked();
        let (mut events, guest) = join(port, spec, &service);
        let mut expected = comparable(&recorded["events"]);
        if name == ENDS_THE_REAL_WORLD {
            assert_eq!(expected.last(), Some(&json!({"kind": "closed"})));
            // Here the service is gone by now, so this guest has no account and is just a guest.
            continue;
        }
        let asked = recorded["asked"].as_u64().unwrap() as usize;
        assert_eq!(service.asked() - before, asked, "{name}");
        compared += 1;
        match guest {
            Some(guest) if spec["stay"] == true => {
                if expected.last() == Some(&json!({"kind": "closed"})) {
                    assert!(expected.iter().any(|event| event["kind"] == "disconnect"));
                }
                staying.push((name.into(), events, std::mem::take(&mut expected), guest));
                continue;
            }
            Some(guest) => {
                drop(guest);
                events.push(json!({"kind": "left"}));
                std::thread::sleep(Duration::from_millis(300));
            }
            None => {}
        }
        assert_eq!(comparable(&events.into()), expected, "{name}");
    }
    assert_eq!(compared, 50);
}

/// Guests that say nothing, and a session service that does not answer in time.
#[test]
fn a_login_takes_no_longer_than_in_the_real_clients_world() {
    let trace = trace();
    let service = Service::start();
    let world = world(&trace["host"], &service);
    let port = world.door.port();
    let guests: Vec<&Value> = trace["guests"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|recorded| is_slow(&recorded["guest"]))
        .collect();
    assert_eq!(guests.len(), 5);
    std::thread::scope(|scope| {
        for recorded in guests {
            let service = &service;
            scope.spawn(move || {
                let began = Instant::now();
                let (mut events, guest) = join(port, &recorded["guest"], service);
                let took = began.elapsed().as_secs_f64();
                let name = &recorded["guest"]["probe"];
                let mut real = recorded["seconds"].as_f64().unwrap();
                if guest.is_some() {
                    events.push(json!({"kind": "left"}));
                    // It stayed in the world for a moment.
                    real = 5.0;
                }
                assert_eq!(
                    comparable(&events.into()),
                    comparable(&recorded["events"]),
                    "{name}"
                );
                assert!((took - real).abs() < 2.0, "{name}: {took} s, not {real} s");
            });
        }
    });
}

/// The real host is thrown out of its own world by this guest.
#[test]
fn a_guest_with_the_account_of_the_host_stays_outside() {
    let trace = trace();
    let service = Service::start();
    let world = world(&trace["host"], &service);
    let guests = trace["guests"].as_array().unwrap();
    let recorded = guests
        .iter()
        .find(|recorded| recorded["guest"]["probe"] == ENDS_THE_REAL_WORLD)
        .unwrap();
    let (events, guest) = join(world.door.port(), &recorded["guest"], &service);
    assert!(guest.is_none());
    let kinds: Vec<&str> = events.iter().map(|e| e["kind"].as_str().unwrap()).collect();
    let expected = ["encryption_request", "compression", "disconnect", "closed"];
    assert_eq!(kinds, expected);
    let reason = &events[2]["reason"]["translate"];
    assert_eq!(reason, "multiplayer.disconnect.duplicate_login");
}
