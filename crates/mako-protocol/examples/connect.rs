use std::process::ExitCode;
use std::sync::mpsc::RecvTimeoutError;
use std::time::{Duration, Instant};

use mako_protocol::client::{ServerEvent, connect_offline};
use mako_protocol::play::ClientPacket;
use mako_protocol::play::serverbound::PlayerPositionAndLook;
use mako_protocol::status::description_to_plain_text;

fn chat_text(json: &str) -> String {
    match serde_json::from_str::<serde_json::Value>(json) {
        Ok(value) => description_to_plain_text(&value),
        Err(_) => json.to_owned(),
    }
}

fn main() -> ExitCode {
    let mut args = std::env::args().skip(1);
    let Some(host) = args.next() else {
        eprintln!("usage: connect <host> [port] [name] [seconds]");
        return ExitCode::from(2);
    };
    let port = match args.next() {
        Some(p) => match p.parse::<u16>() {
            Ok(p) => p,
            Err(_) => {
                eprintln!("invalid port: {p}");
                return ExitCode::from(2);
            }
        },
        None => 25565,
    };
    let name = args.next().unwrap_or_else(|| "MakoTest".to_owned());
    let seconds = match args.next() {
        Some(s) => match s.parse::<u64>() {
            Ok(s) => s,
            Err(_) => {
                eprintln!("invalid seconds: {s}");
                return ExitCode::from(2);
            }
        },
        None => 20,
    };

    let mut connection = match connect_offline(&host, port, &name) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("connect failed: {e}");
            return ExitCode::FAILURE;
        }
    };
    println!(
        "logged in as {} ({})",
        connection.username(),
        connection.uuid()
    );

    let deadline = Instant::now() + Duration::from_secs(seconds);
    let mut chunks_loaded = 0u64;
    let mut chunks_unloaded = 0u64;
    let mut block_changes = 0u64;
    let mut exit = ExitCode::SUCCESS;

    loop {
        let now = Instant::now();
        if now >= deadline {
            break;
        }
        match connection.events().recv_timeout(deadline - now) {
            Ok(ServerEvent::Joined {
                entity_id,
                gamemode,
                dimension,
                max_players,
                level_type,
                ..
            }) => println!(
                "joined: entity {entity_id}, gamemode {gamemode}, dimension {dimension}, max players {max_players}, level {level_type}"
            ),
            Ok(ServerEvent::PositionAndLook {
                x,
                y,
                z,
                yaw,
                pitch,
                ..
            }) => {
                println!("position: {x:.2} {y:.2} {z:.2} yaw {yaw:.1} pitch {pitch:.1}");
                let confirm = PlayerPositionAndLook {
                    x,
                    y,
                    z,
                    yaw,
                    pitch,
                    on_ground: false,
                };
                if let Err(error) = connection.send(ClientPacket::PositionAndLook(confirm)) {
                    eprintln!("cannot confirm teleport: {error}");
                }
            }
            Ok(ServerEvent::ChunkLoaded(..)) => {
                chunks_loaded += 1;
                if chunks_loaded.is_power_of_two() {
                    println!("chunks loaded: {chunks_loaded}");
                }
            }
            Ok(ServerEvent::ChunksLoaded(columns)) => chunks_loaded += columns.len() as u64,
            Ok(ServerEvent::ChunkUnloaded(_)) => chunks_unloaded += 1,
            Ok(ServerEvent::BlockChanged { .. }) => block_changes += 1,
            Ok(ServerEvent::Chat(json, _)) => println!("chat: {}", chat_text(&json)),
            Ok(ServerEvent::Health { health, food, .. }) => {
                println!("health: {health} food: {food}");
            }
            Ok(ServerEvent::Respawn { dimension, .. }) => {
                println!("respawn: dimension {dimension}")
            }
            Ok(ServerEvent::Disconnected(reason)) => {
                println!("disconnected: {}", chat_text(&reason));
                exit = ExitCode::FAILURE;
                break;
            }
            Ok(_) => {}
            Err(RecvTimeoutError::Timeout) => break,
            Err(RecvTimeoutError::Disconnected) => {
                eprintln!("event channel closed");
                exit = ExitCode::FAILURE;
                break;
            }
        }
    }

    println!(
        "summary: {chunks_loaded} chunks loaded, {chunks_unloaded} unloaded, {block_changes} block changes, {} unknown packets skipped",
        connection.skipped_packets()
    );
    connection.close();
    exit
}
