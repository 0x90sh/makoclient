//! Guests of a world that is open to the network: who they are to the host and what they cannot do
//! to it before they are in.

#![allow(clippy::unwrap_used)]

use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use mako_integrated_server::v774::{
    Account, AskAccount, FlatBlocks, Guests, HostConfig, LanDoor, LocalServer, OpenWorld,
    PlayerMode, ServerConfig, TcpHost,
};
use mako_protocol::v774::address::offline_uuid;
use mako_protocol::v774::entities::clientbound::PlayerInfoUpdate;
use mako_protocol::v774::login::ProfileProperty;
use mako_protocol::v774::{ConnectOptions, GameProfile, PlayEvent, PlaySession, log_in};

const WAIT: Duration = Duration::from_secs(10);
const FRIEND: u128 = 0x0f1c_5e0a_4b7d_4c0e_8a3a_5d2f_6b9e_1c01;

fn skin() -> Vec<ProfileProperty> {
    vec![ProfileProperty {
        name: "textures".into(),
        value: "e30=".into(),
        signature: Some("c2ln".into()),
    }]
}

fn host_skin() -> Vec<ProfileProperty> {
    let mut skin = skin();
    skin[0].value = "e31=".into();
    skin
}

struct World {
    _owner: PlaySession,
    door: LanDoor,
    host: TcpHost,
}

fn world(ask: Arc<AskAccount>) -> World {
    let server = LocalServer::spawn(ServerConfig::default(), FlatBlocks::default()).unwrap();
    let host = TcpHost::start(server, HostConfig::localhost(0)).unwrap();
    let address = host.local_addr();
    let owner = join_at(address.port(), "Owner", 7, None).unwrap().1;
    let world = OpenWorld {
        owner: "Owner".into(),
        motd: "Owner - World".into(),
        guests: Guests {
            mode: PlayerMode::Survival,
            commands: false,
        },
        ask,
        skin: Arc::new(host_skin),
    };
    let door = host.open_to_lan(HostConfig::localhost(0), world).unwrap();
    World {
        _owner: owner,
        door,
        host,
    }
}

type Join<'a> = &'a dyn Fn(&str) -> Result<(), String>;

/// Our own client joins, up to its first packet of the game.
fn join_at(
    port: u16,
    name: &str,
    uuid: u128,
    tell: Option<Join<'_>>,
) -> mako_protocol::Result<(GameProfile, PlaySession)> {
    let options = ConnectOptions::default();
    let session = log_in("127.0.0.1", port, name, uuid, tell, &options)?;
    let profile = session.profile.clone();
    let mut play = session.play_from_login()?;
    while !matches!(play.next_event(&options)?, PlayEvent::Joined(_)) {}
    Ok((profile, play))
}

/// Joins without a word to the session service.
fn join(world: &World, name: &str) -> mako_protocol::Result<(GameProfile, PlaySession)> {
    join_at(world.door.port(), name, 7, Some(&|_| Ok(())))
}

fn answers(world: &World) {
    let block = world.host.server().unwrap().block(0, -61, 0).unwrap();
    assert!(block.is_some(), "the world goes on");
}

#[test]
fn a_guest_gets_the_id_and_the_skin_of_its_account() {
    // What the clients told the session service, like Mojang's remembers it.
    let told: Arc<Mutex<Vec<String>>> = Arc::default();
    let known = told.clone();
    let world = world(Arc::new(move |name, hash| {
        let joined = known.lock().unwrap().iter().any(|told| told == hash);
        (name == "Friend" && joined).then(|| Account {
            uuid: FRIEND,
            properties: skin(),
        })
    }));
    let (_, mut watcher) = join(&world, "Watcher").unwrap();

    let tell = |hash: &str| {
        told.lock().unwrap().push(hash.to_owned());
        Ok(())
    };
    // Its own idea of its id does not count.
    let port = world.door.port();
    let (friend, mut playing) = join_at(port, "Friend", 7, Some(&tell)).unwrap();
    assert_eq!((friend.uuid, friend.name.as_str()), (FRIEND, "Friend"));
    assert_eq!(friend.properties, skin());
    let options = ConnectOptions::default();
    let end = Instant::now() + WAIT;
    let seen: PlayerInfoUpdate = loop {
        assert!(Instant::now() < end, "nobody sees the friend");
        if let PlayEvent::PlayerInfoUpdate(info) = watcher.next_event(&options).unwrap()
            && info.entries.iter().any(|entry| entry.uuid == FRIEND)
        {
            break info;
        }
    };
    assert_eq!(seen.entries[0].properties, skin());

    let owner = loop {
        assert!(Instant::now() < end, "the friend does not see the owner");
        if let PlayEvent::PlayerInfoUpdate(info) = playing.next_event(&options).unwrap()
            && let Some(owner) = info.entries.into_iter().find(|entry| entry.uuid == 7)
        {
            break owner;
        }
    };
    assert_eq!(owner.properties, host_skin());

    // Somebody else under the same name, without the account.
    let (other, _playing) = join(&world, "Friend").unwrap();
    assert_eq!(other.uuid, offline_uuid("Friend"));
    assert_eq!(other.properties, []);
}

/// The host waits for the session service only with the guest it asks for.
#[test]
fn a_session_service_that_hangs_holds_up_nobody_else() {
    let world = world(Arc::new(|name, _| {
        if name == "Slow" {
            std::thread::sleep(Duration::from_secs(4));
        }
        None
    }));
    let port = world.door.port();
    let slow = std::thread::spawn(move || join_at(port, "Slow", 7, Some(&|_| Ok(()))).is_ok());
    std::thread::sleep(Duration::from_millis(500));
    let began = Instant::now();
    answers(&world);
    join(&world, "Quick").unwrap();
    answers(&world);
    assert!(began.elapsed() < Duration::from_secs(3));
    assert!(!slow.is_finished());
    assert!(slow.join().unwrap(), "and in the end it gets in");
}

#[test]
fn many_connections_neither_fill_the_world_nor_stop_it() {
    let asked = Arc::new(AtomicUsize::new(0));
    let count = asked.clone();
    let world = world(Arc::new(move |_, _| {
        count.fetch_add(1, Ordering::Relaxed);
        None
    }));
    let address = ("127.0.0.1", world.door.port());
    // They say nothing, more of them than the world has places.
    let mut silent: Vec<TcpStream> = (0..64)
        .map(|_| TcpStream::connect(address).unwrap())
        .collect();
    std::thread::sleep(Duration::from_millis(500));
    answers(&world);
    let closed = |stream: &mut TcpStream| {
        stream
            .set_read_timeout(Some(Duration::from_millis(20)))
            .unwrap();
        match stream.read(&mut [0; 1]) {
            Ok(read) => read == 0,
            Err(error) => error.kind() == std::io::ErrorKind::ConnectionReset,
        }
    };
    let open = silent
        .iter_mut()
        .filter_map(|stream| (!closed(stream)).then_some(()));
    assert_eq!(open.count(), 8, "one address has no more logins than this");
    assert_eq!(asked.load(Ordering::Relaxed), 0);
    // Room again as soon as they go.
    drop(silent);
    std::thread::sleep(Duration::from_millis(500));
    join(&world, "Friend").unwrap();
}

/// Whatever comes before a login, the world goes on and the next guest gets in.
#[test]
fn garbage_at_the_door_does_nothing() {
    let world = world(Arc::new(|_, _| None));
    let handshake = [
        15, 0, 0x86, 6, 9, b'1', b'2', b'7', b'.', b'0', b'.', b'0', b'.', b'1', 0, 0, 2,
    ];
    let frames: [&[u8]; 9] = [
        &[],
        &[0],
        &[0xff; 64],
        &[0xfe, 1],
        b"GET / HTTP/1.1\r\n\r\n",
        &[0x80, 0x80, 0x80, 0x01, 0],
        &handshake[..9],
        &handshake,
        &[1, 1],
    ];
    for first in frames {
        for second in frames {
            let mut stream = TcpStream::connect(("127.0.0.1", world.door.port())).unwrap();
            let _ = stream.write_all(first);
            let _ = stream.write_all(second);
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    answers(&world);
    std::thread::sleep(Duration::from_millis(500));
    join(&world, "Friend").unwrap();
}

#[test]
fn a_login_that_still_runs_does_not_keep_the_world_open() {
    let world = world(Arc::new(|_, _| {
        std::thread::sleep(Duration::from_secs(2));
        None
    }));
    let port = world.door.port();
    let guest = std::thread::spawn(move || join_at(port, "Late", 7, Some(&|_| Ok(()))).is_err());
    let _silent = TcpStream::connect(("127.0.0.1", port)).unwrap();
    std::thread::sleep(Duration::from_millis(500));
    let began = Instant::now();
    drop(world.door);
    world.host.stop().unwrap();
    assert!(began.elapsed() < Duration::from_secs(1));
    assert!(guest.join().unwrap(), "nobody gets into a closed world");
}
