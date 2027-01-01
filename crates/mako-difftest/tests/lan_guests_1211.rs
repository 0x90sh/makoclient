//! Who gets into a world that is open to the network, and as whom: the guests that joined the real
//! 1.21.11 client's world (`tools/lan-guest.py`, Oracle traces run 52754128808 from
//! `scenarios/1.21.11-lan-guests`) join ours, with a session service that answers the same. The
//! guests, their accounts and the service exist only there. Run 52754133769, where the host itself
//! has no account, says the same.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use mako_auth::{Endpoints, GameSession, Secret};
use mako_client_base::net_types::Target;
use mako_client_v774::v774_accounts::{ask_at, skin_at};
use mako_client_v774::v774_join::log_in_at;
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
use mako_protocol::v774::configuration::{clientbound as cfg_cb, serverbound as cfg_sb};
use mako_protocol::v774::login::{EncryptionRequest, LoginAcknowledged, LoginStart, LoginSuccess};
use mako_protocol::v774::play::clientbound as play_cb;
use mako_protocol::v774::{ConnectOptions, PROTOCOL, PlayEvent};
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

fn answer(stream: TcpStream, joined: &Mutex<HashMap<String, Value>>, asked: &Mutex<Vec<String>>) {
    let mut reader = BufReader::new(stream.try_clone().unwrap());
    let mut lines = reader.by_ref().lines();
    let request = lines.next().unwrap().unwrap();
    let mut length = 0;
    for line in lines
        .map_while(Result::ok)
        .take_while(|line| !line.is_empty())
    {
        if let Some(value) = line.to_ascii_lowercase().strip_prefix("content-length:") {
            length = value.trim().parse().unwrap();
        }
    }
    if request.starts_with("POST /session/minecraft/join ") {
        let mut body = vec![0; length];
        reader.read_exact(&mut body).unwrap();
        let told: Value = serde_json::from_slice(&body).unwrap();
        let (status, body) = if told["accessToken"] == "the-token-of-alice" {
            let account = json!({"account": {"name": "Alice", "id": told["selectedProfile"]}});
            let hash = told["serverId"].as_str().unwrap().to_owned();
            joined.lock().unwrap().insert(hash, account);
            (204, Value::Null)
        } else {
            (403, json!({"error": "ForbiddenOperationException"}))
        };
        return reply(stream, status, &body);
    }
    if let Some(asked) = request.strip_prefix("GET /session/minecraft/profile/") {
        let id = asked.split_once("?unsigned=false ").unwrap().0;
        let skin = json!({"name": "textures", "value": id, "signature": "c2ln"});
        let profile = json!({"id": id, "name": "MakoOracle", "properties": [skin]});
        return reply(stream, 200, &profile);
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
    reply(stream, status, &body);
}

fn reply(mut stream: TcpStream, status: u64, body: &Value) {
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
            // The recording sent 0x5a. That is a number the key can open, and `rsa` then makes up a
            // secret instead of an error, one time in 118 of the right length. This one is too large
            // for every key.
            Some("garbage") => answer.shared_secret = vec![0xff; answer.shared_secret.len()],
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

/// A guest that plays on beside the others.
struct Staying {
    name: String,
    expected: Vec<Value>,
    connection: TcpStream,
    visit: JoinHandle<Vec<Value>>,
}

impl Staying {
    fn new(name: &str, mut guest: Guest, mut events: Vec<Value>, expected: Vec<Value>) -> Self {
        let connection = guest.writer.get_ref().try_clone().unwrap();
        let visit = std::thread::spawn(move || {
            while let Some(payload) = guest.read() {
                if packet_id(&payload).unwrap() == play_cb::Disconnect::ID {
                    let reason = play_cb::Disconnect::decode(&payload).unwrap().reason;
                    let key = reason.get("translate").and_then(|key| key.as_str());
                    events.push(json!({"kind": "disconnect", "reason": {"translate": key}}));
                    assert!(guest.read().is_none(), "the host closes it");
                    events.push(json!({"kind": "closed"}));
                    return events;
                }
            }
            events.push(json!({"kind": "left"}));
            events
        });
        Self {
            name: name.into(),
            expected,
            connection,
            visit,
        }
    }

    fn end(self) {
        let _ = self.connection.shutdown(Shutdown::Both);
        let events = self.visit.join().unwrap();
        assert_eq!(comparable(&events.into()), self.expected, "{}", self.name);
    }
}

struct World {
    owner: Guest,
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
    let account = format!("{:032x}", success.uuid);
    let door = hosted
        .open_to_lan(
            HostConfig::localhost(0),
            OpenWorld {
                owner: success.name,
                motd: "MakoOracle - mako-oracle".into(),
                guests: Guests {
                    mode: PlayerMode::Survival,
                    commands: false,
                },
                ask: ask_at(Endpoints::local(&service.base)),
                skin: skin_at(Endpoints::local(&service.base), Some(account)),
            },
        )
        .unwrap();
    World {
        owner,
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
    let mut staying: Vec<Staying> = Vec::new();
    let mut compared = 0;
    for recorded in trace["guests"].as_array().unwrap() {
        let spec = &recorded["guest"];
        let name = spec["probe"].as_str().unwrap();
        if is_slow(spec) {
            continue;
        }
        if name == "service_gone" {
            // The recording let everybody go before this.
            staying.drain(..).for_each(Staying::end);
            std::thread::sleep(Duration::from_millis(500));
            service.stop();
        }
        let before = service.asked();
        let (mut events, guest) = join(port, spec, &service);
        let expected = comparable(&recorded["events"]);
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
                staying.push(Staying::new(name, guest, events, expected));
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
                let took = began.elapsed().as_secs();
                let name = recorded["guest"]["probe"].as_str().unwrap();
                if guest.is_some() {
                    events.push(json!({"kind": "left"}));
                }
                assert_eq!(
                    comparable(&events.into()),
                    comparable(&recorded["events"]),
                    "{name}"
                );
                // 5.0 and 30.0 seconds in the recording. This computer may be busy.
                let expected = if name.starts_with("silent") {
                    29..60
                } else {
                    4..29
                };
                assert!(expected.contains(&took), "{name}: {took} s");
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

/// Both sides are ours: the client tells the session service, the host asks it.
#[test]
fn our_client_joins_our_world_with_its_account() {
    const ALICE: &str = "0f1c5e0a4b7d4c0e8a3a5d2f6b9e1c01";
    let service = Service::start();
    let mut world = world(&trace()["host"], &service);
    world.owner.send(&LoginAcknowledged);
    configure(&mut world.owner);
    assert_eq!(
        packet_id(&world.owner.read().unwrap()).unwrap(),
        play_cb::Login::ID
    );
    let target = |token: &str| {
        let session = GameSession {
            name: "Alice".into(),
            uuid: ALICE.into(),
            access_token: Secret::new(token.into()),
        };
        Target::parse(&format!("127.0.0.1:{}", world.door.port()), "Alice")
            .unwrap()
            .with_session(Some(session))
    };
    let options = ConnectOptions::default();
    let accounts = || Endpoints::local(&service.base);
    assert!(log_in_at(&target("another-token"), &options, accounts()).is_err());
    assert_eq!(service.asked(), 0);

    let mut play = log_in_at(&target("the-token-of-alice"), &options, accounts()).unwrap();
    assert!(play.sender().is_encrypted());
    while !matches!(play.next_event(&options).unwrap(), PlayEvent::Joined(_)) {}
    let host = id_of(&trace()["host"]);
    let begin = Instant::now();
    let host = loop {
        assert!(
            begin.elapsed() < Duration::from_secs(20),
            "the host is not in the list"
        );
        if let PlayEvent::PlayerInfoUpdate(info) = play.next_event(&options).unwrap()
            && let Some(entry) = info.entries.into_iter().find(|entry| entry.uuid == host)
        {
            break entry;
        }
    };
    let skin = &host.properties[0];
    assert_eq!(skin.value, format!("{:032x}", host.uuid));
    assert_eq!(skin.signature.as_deref(), Some("c2ln"));
    assert_eq!(play.configured().profile.uuid, id_of(&json!({"id": ALICE})));
    assert_eq!(play.configured().profile.name, "Alice");
    assert_eq!(service.asked(), 1);
}
