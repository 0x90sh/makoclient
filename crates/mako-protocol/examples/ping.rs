use std::process::ExitCode;
use std::time::Duration;

fn main() -> ExitCode {
    let mut args = std::env::args().skip(1);
    let Some(host) = args.next() else {
        eprintln!("usage: ping <host> [port] [game version, default 1.8.9]");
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

    let version = match args.next() {
        Some(id) => match mako_protocol::ProtocolVersion::from_game_version(&id) {
            Some(version) => version,
            None => {
                eprintln!("unsupported game version: {id}");
                return ExitCode::from(2);
            }
        },
        None => mako_protocol::ProtocolVersion::V1_8_9,
    };

    match mako_protocol::status::ping_version(&host, port, Duration::from_secs(5), version) {
        Ok(status) => {
            match &status.version {
                Some(version) => {
                    println!("version: {} (protocol {})", version.name, version.protocol)
                }
                None => println!("version: unknown"),
            }
            match &status.players {
                Some(players) => println!("players: {}/{}", players.online, players.max),
                None => println!("players: unknown"),
            }
            println!("motd: {}", status.motd());
            match status.latency {
                Some(latency) => println!("latency: {} ms", latency.as_millis()),
                None => println!("latency: unknown"),
            }
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("ping failed: {e}");
            ExitCode::FAILURE
        }
    }
}
