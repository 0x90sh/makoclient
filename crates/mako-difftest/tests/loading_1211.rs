//! What the 1.21.11 client sends while the loading terrain screen is up, replayed against
//! `LocalPlayer`: after Join Game and after every Respawn (a dimension change and a death in the
//! same dimension) it answers the teleport, then sends only Client Tick End every tick, and when
//! the screen closes it sends Player Loaded, a position packet and, one tick later, a status packet.
//!
//! The real streams are the serverbound packets of the oracle runs `1.21.11-dimension` (traces
//! `to_end`, `to_nether`, `death`; Oracle traces runs on GitHub, real 1.21.11 client under Xvfb)
//! and the join capture `1.21.11-sound/join.json`. The test feeds our player the same events in
//! the same order (a Position packet at each teleport confirmation, one tick per Client Tick End,
//! the screen closing where Player Loaded stands) and compares every packet it sends, bytes
//! included.

use std::error::Error;
use std::fs;
use std::path::Path;

use mako_client_v774::v774_player::{LocalPlayer, Outgoing};
use mako_physics_v774::{Aabb, BlockPhysics, CollisionWorld, Input, MovePacket, Pose};
use mako_protocol::packet::Packet;
use mako_protocol::v774::play::{clientbound as play_cb, serverbound as play_sb};
use serde_json::Value;

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

fn read_json(set: &str, name: &str) -> Result<Value> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("traces")
        .join(set)
        .join(name);
    Ok(serde_json::from_str(&fs::read_to_string(path)?)?)
}

fn hex_bytes(hex: &str) -> Result<Vec<u8>> {
    if !hex.len().is_multiple_of(2) {
        return Err("odd hex length".into());
    }
    (0..hex.len())
        .step_by(2)
        .map(|i| Ok(u8::from_str_radix(&hex[i..i + 2], 16)?))
        .collect()
}

fn body<P: Packet>(packet: &P) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    packet.encode_body(&mut out)?;
    Ok(out)
}

fn decode<P: Packet>(raw: &[u8]) -> Result<P> {
    let mut reader = raw;
    let packet = P::decode_body(&mut reader)?;
    assert!(reader.is_empty(), "bytes left over");
    Ok(packet)
}

/// Ground whose top face is at `top`: everything below is solid.
struct Ground {
    top: i32,
}

impl CollisionWorld for Ground {
    fn block_physics(&self, _x: i32, y: i32, _z: i32) -> BlockPhysics {
        if y < self.top {
            BlockPhysics::SOLID
        } else {
            BlockPhysics::AIR
        }
    }

    fn block_boxes(&self, x: i32, y: i32, z: i32, out: &mut Vec<Aabb>) {
        if y < self.top {
            let (x, y, z) = (f64::from(x), f64::from(y), f64::from(z));
            out.push(Aabb::new(x, y, z, x + 1.0, y + 1.0, z + 1.0));
        }
    }

    fn is_loaded(&self, _chunk_x: i32, _chunk_z: i32) -> bool {
        true
    }
}

/// The wire name and body of what our player sends.
fn wire(packet: &Outgoing) -> Result<(&'static str, Vec<u8>)> {
    Ok(match packet {
        Outgoing::ConfirmTeleport(p) => ("accept_teleportation", body(p)?),
        Outgoing::Move(MovePacket::Pos(p)) => ("move_player_pos", body(p)?),
        Outgoing::Move(MovePacket::PosRot(p)) => ("move_player_pos_rot", body(p)?),
        Outgoing::Move(MovePacket::Rot(p)) => ("move_player_rot", body(p)?),
        Outgoing::Move(MovePacket::StatusOnly(p)) => ("move_player_status_only", body(p)?),
        Outgoing::TickEnd(p) => ("client_tick_end", body(p)?),
        Outgoing::PlayerLoaded(p) => ("player_loaded", body(p)?),
        Outgoing::Input(_) => ("player_input", Vec::new()),
        _ => ("other", Vec::new()),
    })
}

/// One loading period of the real stream: the packets we compare and the events that drive us.
struct Period {
    /// Serverbound packets from the first teleport confirmation to the tick after the screen
    /// closed (name, body), without chunk batch acknowledgements and the death screen's and the
    /// inventory's own packets.
    sent: Vec<(String, Vec<u8>)>,
    /// The Position packets the server sent in the period, in order.
    positions: Vec<play_cb::SyncPosition>,
    /// The Respawn packet that opened it (none for a join).
    respawn: Option<play_cb::Respawn>,
}

fn period(trace: &Value, nth_respawn: Option<usize>) -> Result<Period> {
    let traffic = trace["traffic"].as_array().ok_or("traffic")?;
    let name = |p: &Value| {
        p["name"]
            .as_str()
            .map(|n| n.strip_prefix("minecraft:").unwrap_or(n).to_owned())
            .unwrap_or_default()
    };
    let is = |p: &Value, dir: &str, n: &str| p["dir"] == dir && name(p) == n;
    // Where the period starts: the Respawn, or the end of configuration for a join.
    let start = match nth_respawn {
        Some(nth) => traffic
            .iter()
            .enumerate()
            .filter(|(_, p)| is(p, "clientbound", "respawn"))
            .nth(nth)
            .map(|(i, _)| i)
            .ok_or("no such respawn")?,
        None => traffic
            .iter()
            .position(|p| is(p, "serverbound", "finish_configuration"))
            .ok_or("no finish_configuration")?,
    };
    let mut respawn = None;
    let mut positions = Vec::new();
    let mut sent = Vec::new();
    let mut loaded = false;
    let mut status = false;
    for p in &traffic[start..] {
        let n = name(p);
        let wire = p["wire"].as_str().unwrap_or("");
        if p["dir"] == "clientbound" {
            match n.as_str() {
                "respawn" if respawn.is_none() && nth_respawn.is_some() => {
                    respawn = Some(decode::<play_cb::Respawn>(&hex_bytes(wire)?)?);
                }
                "player_position" if !loaded => {
                    positions.push(decode::<play_cb::SyncPosition>(&hex_bytes(wire)?)?);
                }
                _ => {}
            }
            continue;
        }
        if matches!(
            n.as_str(),
            "chunk_batch_received" | "client_command" | "container_close"
        ) {
            continue;
        }
        if sent.is_empty() && n != "accept_teleportation" {
            continue;
        }
        if n == "player_loaded" {
            loaded = true;
        }
        sent.push((n.clone(), hex_bytes(wire)?));
        if loaded && n == "move_player_status_only" {
            status = true;
        } else if status && n == "client_tick_end" {
            break;
        }
    }
    assert!(
        loaded && status,
        "the stream never reached the status packet"
    );
    Ok(Period {
        sent,
        positions,
        respawn,
    })
}

/// Feeds our player what the real stream shows it was fed and returns what it sends.
fn replay(period: &Period) -> Result<Vec<(String, Vec<u8>)>> {
    let mut local = LocalPlayer::new();
    local.join(1, 0, false);
    if let Some(respawn) = &period.respawn {
        local.respawn(1, 0, false, respawn.copy_metadata);
    }
    local.begin_loading();
    let mut positions = period.positions.iter();
    let mut ground = Ground { top: 0 };
    let mut ours: Vec<Outgoing> = Vec::new();
    for (name, _) in &period.sent {
        match name.as_str() {
            "accept_teleportation" => {
                let sync = positions
                    .next()
                    .ok_or("more confirmations than positions")?;
                ground.top = sync.position[1].floor() as i32;
                local.apply_position(sync, &mut ours);
            }
            "client_tick_end" => local.advance(0.05, Input::default(), &ground, &mut ours),
            "player_loaded" => local.finish_loading(&mut ours),
            _ => {}
        }
    }
    ours.iter()
        .map(|packet| wire(packet).map(|(n, b)| (n.to_owned(), b)))
        .collect()
}

fn check(label: &str, period: &Period) -> Result {
    let ours = replay(period)?;
    let show = |list: &[(String, Vec<u8>)]| {
        list.iter()
            .map(|(n, b)| format!("{n}:{}", b.len()))
            .collect::<Vec<_>>()
            .join(" ")
    };
    assert_eq!(
        ours.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>(),
        period
            .sent
            .iter()
            .map(|(n, _)| n.as_str())
            .collect::<Vec<_>>(),
        "{label}: packet order\n ours: {}\n real: {}",
        show(&ours),
        show(&period.sent)
    );
    for (i, (ours, real)) in ours.iter().zip(&period.sent).enumerate() {
        assert_eq!(ours.1, real.1, "{label}: packet {i} ({}) body", real.0);
    }
    // While the screen is up the only packets are the teleport answers and Client Tick End.
    let closed = period
        .sent
        .iter()
        .position(|(n, _)| n == "player_loaded")
        .ok_or("no player_loaded")?;
    let mut answering = false;
    for (n, _) in &period.sent[..closed] {
        match n.as_str() {
            "accept_teleportation" => answering = true,
            "move_player_pos_rot" if answering => answering = false,
            "client_tick_end" if !answering => {}
            other => panic!("{label}: {other} while loading"),
        }
    }
    Ok(())
}

#[test]
fn join_loading_sends_the_real_packets() -> Result {
    let trace = read_json("1.21.11-sound", "join.json")?;
    check("join", &period(&trace, None)?)
}

#[test]
fn dimension_change_loading_sends_the_real_packets() -> Result {
    let end = read_json("1.21.11-dimension", "to_end.json")?;
    let nether = read_json("1.21.11-dimension", "to_nether.json")?;
    // Overworld to End, End to overworld, overworld to Nether, Nether to overworld.
    check("to the End", &period(&end, Some(0))?)?;
    check("End to overworld", &period(&end, Some(1))?)?;
    check("to the Nether", &period(&nether, Some(0))?)?;
    check("Nether to overworld", &period(&nether, Some(1))?)
}

#[test]
fn death_respawn_loading_sends_the_real_packets() -> Result {
    let death = read_json("1.21.11-dimension", "death.json")?;
    let period = period(&death, Some(0))?;
    assert_eq!(period.respawn.as_ref().map(|r| r.copy_metadata), Some(0));
    check("death", &period)
}

/// Before the server has placed the player only Client Tick End goes out: the real client sent 82
/// of them and nothing else in 4 s (`join_never_positioned` in `traces/1.21.11-network/limbo.json`).
#[test]
fn an_unpositioned_loading_player_sends_only_tick_ends() -> Result {
    let mut local = LocalPlayer::new();
    local.join(1, 0, false);
    local.begin_loading();
    let mut out = Vec::new();
    local.advance(0.05, Input::default(), &Ground { top: 0 }, &mut out);
    assert!(
        matches!(out.as_slice(), [Outgoing::TickEnd(_)]),
        "an unpositioned player sends only the tick end: {out:?}"
    );
    assert_eq!(body(&play_sb::ClientTickEnd)?, Vec::<u8>::new());
    Ok(())
}

/// The crawl tunnel of `tools/anticheat-1211/world.route`: one block wide and high, in stone from
/// x 203 to 230.
struct Tunnel;

impl CollisionWorld for Tunnel {
    fn block_physics(&self, x: i32, y: i32, z: i32) -> BlockPhysics {
        let stone = (203..=230).contains(&x)
            && match z {
                99 | 101 => (67..=68).contains(&y),
                100 => y == 68,
                _ => false,
            };
        if y < 67 || stone {
            BlockPhysics::SOLID
        } else {
            BlockPhysics::AIR
        }
    }

    fn block_boxes(&self, x: i32, y: i32, z: i32, out: &mut Vec<Aabb>) {
        if self.block_physics(x, y, z) == BlockPhysics::SOLID {
            let (x, y, z) = (f64::from(x), f64::from(y), f64::from(z));
            out.push(Aabb::new(x, y, z, x + 1.0, y + 1.0, z + 1.0));
        }
    }

    fn is_loaded(&self, _chunk_x: i32, _chunk_z: i32) -> bool {
        true
    }
}

fn doubles(bits: &Value) -> Result<[f64; 3]> {
    let mut out = [0.0; 3];
    for (value, bits) in out.iter_mut().zip(bits.as_array().ok_or("no numbers")?) {
        *value = f64::from_bits(u64::from_str_radix(bits.as_str().ok_or("no bits")?, 16)?);
    }
    Ok(out)
}

/// Whoever joins under a low roof stands up in it for one tick, and lies down after it. That tick
/// pushes them out at the mouth of the tunnel, and nowhere where the roof goes on on every side
/// (oracle run 52744569105, 6 joins at each place).
#[test]
fn joining_in_a_low_tunnel_moves_like_the_real_client() -> Result {
    let trace = read_json("1.21.11-tunnel-joins", "joins.json")?;
    let joins = trace["joins"].as_array().ok_or("joins")?;
    let mut pushed = 0;
    for join in joins {
        let name = join["name"].as_str().ok_or("name")?;
        let rows = join["rows"].as_array().ok_or("rows")?;
        let start = doubles(&rows[0]["pos"])?;
        let mut local = LocalPlayer::new();
        let mut out = Vec::new();
        local.join(1, 0, false);
        local.begin_loading();
        local.apply_position(
            &play_cb::SyncPosition {
                teleport_id: 1,
                position: start,
                motion: [0.0; 3],
                yaw: -90.0,
                pitch: 0.0,
                relative: 0,
            },
            &mut out,
        );
        let mut tick = 0;
        for row in rows {
            if row["loading"] == false {
                local.finish_loading(&mut out);
            }
            for _ in 0..row["ticks"].as_u64().ok_or("ticks")? {
                tick += 1;
                local.advance(0.05, Input::default(), &Tunnel, &mut out);
                let player = local.physics();
                let pose = match player.pose {
                    Pose::Standing => "STANDING",
                    Pose::Swimming => "SWIMMING",
                    _ => "another",
                };
                assert_eq!(
                    (player.position, player.velocity, player.on_ground, pose),
                    (
                        doubles(&row["pos"])?,
                        doubles(&row["motion"])?,
                        row["on_ground"] == true,
                        row["pose"].as_str().ok_or("pose")?
                    ),
                    "{name}: tick {tick}"
                );
            }
        }
        assert_eq!(tick, 60, "{name}");
        pushed += u32::from(local.position()[0] != start[0]);
    }
    assert_eq!((joins.len(), pushed), (12, 6));
    Ok(())
}
