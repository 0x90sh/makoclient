//! Holds a world open for the real 1.21.11 client (branch for the recording only).
#![allow(clippy::unwrap_used)]

use std::io::Write;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use mako_auth::{Auth, Endpoints};
use mako_integrated_server::v774::{
    Account, FlatBlocks, Guests, HostConfig, LocalServer, OpenWorld, PlayerMode, ServerConfig,
    TcpHost,
};
use mako_protocol::v774::{ConnectOptions, PlayEvent, log_in};

#[test]
#[ignore = "needs the real client"]
fn a_world_for_the_real_client() {
    let server = LocalServer::spawn(ServerConfig::default(), FlatBlocks::default()).unwrap();
    let host = TcpHost::start(server, HostConfig::localhost(0)).unwrap();
    let auth = Auth::new(Endpoints::local("http://127.0.0.1:25590")).unwrap();
    let out = std::env::var("MAKO_GUEST_LOG").unwrap();
    let log = Arc::new(Mutex::new(std::fs::File::create(out).unwrap()));
    let began = Instant::now();
    let write = move |line: String| {
        let line = format!("{:.1} s: {line}", began.elapsed().as_secs_f32());
        println!("{line}");
        writeln!(log.lock().unwrap(), "{line}").unwrap();
    };
    let asked = write.clone();
    let world = OpenWorld {
        owner: "Owner".into(),
        motd: "Owner - World".into(),
        guests: Guests { mode: PlayerMode::Survival, commands: false },
        ask: Arc::new(move |name, hash| {
            let answer = auth.who_joined(name, hash);
            asked(format!("{name} joins, the session service says {answer:x?}"));
            answer.ok().flatten().map(|player| Account {
                uuid: player.uuid,
                properties: player.properties,
            })
        }),
    };
    let options = ConnectOptions::default();
    let session = log_in("127.0.0.1", host.local_addr().port(), "Owner", 7, None, &options);
    let mut owner = session.unwrap().play_from_login().unwrap();
    let ticks = owner.sender();
    std::thread::spawn(move || {
        while ticks.end_tick().is_ok() {
            std::thread::sleep(Duration::from_millis(50));
        }
    });
    let _door = host.open_to_lan(HostConfig::localhost(25599), world).unwrap();
    write("open".into());
    loop {
        match owner.next_event(&options) {
            Ok(PlayEvent::PlayerInfoUpdate(info)) => {
                for entry in info.entries {
                    write(format!("in the world: {:?} {:032x}, {} properties", entry.name, entry.uuid, entry.properties.len()));
                }
            }
            Ok(PlayEvent::PlayerInfoRemove(info)) => write(format!("gone: {:x?}", info.players)),
            Ok(_) => {}
            Err(error) => {
                write(format!("the owner is out: {error}"));
                return;
            }
        }
    }
}
