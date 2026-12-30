//! Holds a world of ours open for the real 1.21.11 client (branch for the recording only).
#![allow(clippy::unwrap_used)]

use std::io::Write;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use mako_auth::Endpoints;
use mako_client_v774::v774_host;
use mako_integrated_server::GameMode;
use mako_integrated_server::v774::{Distances, Guests, HostConfig, PlayerMode, WorldTypeV774};
use mako_protocol::v774::play::serverbound::{MovePlayerRot, PlayerInput, SwingArm};
use mako_protocol::v774::slot::Slot;
use mako_protocol::v774::slot::serverbound::SetCreativeModeSlot;
use mako_protocol::v774::{ConnectOptions, PlaySender, log_in};
use mako_world_v774::{BlockRegistry, ItemRegistry};

const GUEST: &str = "MakoOracle";

/// Puts `item` into a slot of the owner's window.
fn wear(owner: &PlaySender, slot: i16, item_id: i32) {
    let mut item = Slot::empty();
    (item.item_id, item.count) = (item_id, 1);
    owner.send(&SetCreativeModeSlot { slot, item }).unwrap();
}

fn act(owner: &PlaySender, asked: &str) {
    let run = |command: &str| owner.send_command(command).unwrap();
    let look = |yaw: f32| {
        let (pitch, flags) = (0.0, 1);
        owner.send(&MovePlayerRot { yaw, pitch, flags }).unwrap();
    };
    let keys = |inputs: u8| owner.send(&PlayerInput { inputs }).unwrap();
    if asked.contains("ready") {
        run("time set 1000");
        run("weather clear");
        run("difficulty peaceful");
        run("gamemode creative Carol");
        run("tp Owner 2.5 -60 5.5 180 0");
        run("tp Carol -1.5 -60 5.5 180 0");
        run(&format!("tp {GUEST} 0.5 -60 0.5 0 15"));
        owner.send_chat("your turn").unwrap();
    } else if asked.contains("dressed") {
        for (slot, item) in [(5, 357), (6, 862), (36, 322), (45, 1)] {
            wear(owner, slot, item);
        }
    } else if asked.contains("turned") {
        look(0.0);
        keys(0x20);
    } else if asked.contains("swinging") {
        look(180.0);
        keys(0);
        let owner = owner.clone();
        std::thread::spawn(move || {
            for _ in 0..12 {
                owner.send(&SwingArm { hand: 1 }).unwrap();
                std::thread::sleep(Duration::from_millis(200));
            }
        });
    } else if asked.contains("crawling") {
        run("setblock -2 -59 5 stone");
    } else if asked.contains("gliding") {
        run("setblock -2 -59 5 air");
        run("tp Carol -1.5 -57.5 5.5 180 0");
    } else if asked.contains("asleep") {
        run("tp Carol -1.5 -60 5.5 180 0");
        run("time set midnight");
    } else if asked.contains("burning") {
        run("time set 1000");
        run("gamemode survival Carol");
        run("tp Carol -1.5 -60 5.5 180 0");
        run("setblock -2 -60 5 fire");
    } else if asked.contains("dying") {
        run("setblock -2 -60 5 air");
        run("kill Carol");
    } else if asked.contains("back") {
        run("tp Carol -1.5 -60 5.5 180 0");
        run(&format!("give {GUEST} iron_sword"));
        run(&format!("give {GUEST} torch"));
    }
}

#[test]
#[ignore = "needs the real client"]
fn a_world_for_the_real_client() {
    env_logger::builder().is_test(false).try_init().ok();
    let dir = mako_assets::MinecraftDir::locate().unwrap();
    let report = dir.blocks_report_path("1.21.11").unwrap();
    let blocks = BlockRegistry::from_file(&report).unwrap();
    let items = ItemRegistry::from_file(&report.with_file_name("items.json")).unwrap();
    let flat = WorldTypeV774::Flat;
    let made = v774_host::saves().create("Real guest", 0, GameMode::Creative, flat, 1);
    let (folder, _) = made.unwrap();
    v774_host::saves().set_commands(&folder, true).unwrap();
    // Our own client has no account here: it takes the door of the owner.
    let port = std::env::var("MAKO_GUEST_PORT").map_or(0, |port| port.parse().unwrap());
    let config = HostConfig::localhost(port);
    let distances = Distances::new(8, 8);
    let mut host =
        v774_host::open_world(&folder, config, None, &blocks, &items, distances).unwrap();
    let out = std::env::var("MAKO_GUEST_LOG").unwrap();
    let log = Arc::new(Mutex::new(std::fs::File::create(out).unwrap()));
    let began = Instant::now();
    let write = move |line: String| {
        let line = format!("{:.2} s: {line}", began.elapsed().as_secs_f32());
        println!("{line}");
        writeln!(log.lock().unwrap(), "{line}").unwrap();
    };
    let options = ConnectOptions::default();
    let session = log_in(
        "127.0.0.1",
        host.address().port(),
        "Owner",
        7,
        None,
        &options,
    );
    let mut owner = session.unwrap().play_from_login().unwrap();
    let ticks = owner.sender();
    std::thread::spawn(move || {
        while ticks.end_tick().is_ok() {
            std::thread::sleep(Duration::from_millis(50));
        }
    });
    let guests = Guests {
        mode: PlayerMode::Survival,
        commands: false,
    };
    let accounts = Endpoints::local("http://127.0.0.1:25590");
    host.open_with("Owner", None, guests, 25599, accounts).unwrap();
    write("open".into());
    if std::env::var_os("MAKO_GUEST_DRY").is_some() {
        let talk = owner.sender();
        std::thread::spawn(move || {
            for word in ["ready", "dressed", "turned", "swinging", "crawling", "gliding", "asleep", "burning", "dying", "back"] {
                std::thread::sleep(Duration::from_secs(2));
                talk.send_command(&format!("me {GUEST} {word}")).unwrap();
            }
            std::thread::sleep(Duration::from_secs(2));
            talk.close();
        });
    }
    loop {
        match owner.next_event(&options) {
            Ok(event) => {
                let text = format!("{event:?}");
                let quiet = [
                    "Chunk",
                    "Time",
                    "Light",
                    "MoveEntity",
                    "RotateHead",
                    "EntityMotion",
                    "Other",
                ];
                if !quiet.iter().any(|name| text.starts_with(name)) {
                    write(text.chars().take(400).collect());
                }
                if text.contains("Chat") && text.contains(GUEST) {
                    act(&owner.sender(), &text);
                }
            }
            Err(error) => {
                write(format!("the owner is out: {error}"));
                return;
            }
        }
    }
}
