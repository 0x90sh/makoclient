//! A spectator who looks through a cow against the real 1.21.11 client
//! (`scenarios/1.21.11-spectator-camera`, oracle run 52125176221): every teleport answer,
//! movement, key and tick end packet must be the real one's, in its order.

use std::collections::HashMap;
use std::error::Error;
use std::fs;
use std::path::Path;

use mako_client_v774::v774_player::{LocalPlayer, Outgoing};
use mako_client_v774::v774_spectator_view::measured_eye;
use mako_physics_v774::{Aabb, BlockPhysics, CollisionWorld, Input, MovePacket};
use mako_protocol::packet::Packet;
use mako_protocol::v774::hud::clientbound::SetCamera;
use mako_protocol::v774::play::clientbound::SyncPosition;
use serde_json::Value;

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

const SPECTATOR: i8 = 3;
const FLYING_SPECTATOR: i8 = 0x07;
/// The first tick after the join has settled; the player stands still before it.
const FIRST_TICK: i64 = 21;
const WATCHED: &str = "minecraft:cow";

struct Air;

impl CollisionWorld for Air {
    fn block_physics(&self, _: i32, _: i32, _: i32) -> BlockPhysics {
        BlockPhysics::AIR
    }

    fn block_boxes(&self, _: i32, _: i32, _: i32, _: &mut Vec<Aabb>) {}

    fn is_loaded(&self, _: i32, _: i32) -> bool {
        true
    }
}

fn hex_bytes(hex: &str) -> Result<Vec<u8>> {
    (0..hex.len())
        .step_by(2)
        .map(|i| Ok(u8::from_str_radix(&hex[i..i + 2], 16)?))
        .collect()
}

fn decode<P: Packet>(packet: &Value) -> Result<P> {
    let raw = hex_bytes(packet["wire"].as_str().ok_or("wire")?)?;
    Ok(P::decode_body(&mut raw.as_slice())?)
}

fn sent(packet: &Outgoing) -> Result<Option<(&'static str, Vec<u8>)>> {
    fn body<P: Packet>(packet: &P) -> Result<Vec<u8>> {
        let mut out = Vec::new();
        packet.encode_body(&mut out)?;
        Ok(out)
    }
    Ok(Some(match packet {
        Outgoing::ConfirmTeleport(p) => ("accept_teleportation", body(p)?),
        Outgoing::Move(MovePacket::Pos(p)) => ("move_player_pos", body(p)?),
        Outgoing::Move(MovePacket::PosRot(p)) => ("move_player_pos_rot", body(p)?),
        Outgoing::Move(MovePacket::Rot(p)) => ("move_player_rot", body(p)?),
        Outgoing::Move(MovePacket::StatusOnly(p)) => ("move_player_status_only", body(p)?),
        Outgoing::Input(p) => ("player_input", body(p)?),
        Outgoing::TickEnd(p) => ("client_tick_end", body(p)?),
        _ => return Ok(None),
    }))
}

const COMPARED: [&str; 7] = [
    "accept_teleportation",
    "move_player_pos",
    "move_player_pos_rot",
    "move_player_rot",
    "move_player_status_only",
    "player_input",
    "client_tick_end",
];

#[test]
fn looking_through_an_entity_sends_what_the_real_client_sends() -> Result {
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("traces/1.21.11-spectator-camera/camera.json");
    let trace: Value = serde_json::from_str(&fs::read_to_string(path)?)?;
    let traffic = trace["traffic"].as_array().ok_or("traffic")?;
    let mut local = LocalPlayer::new();
    local.join(1, SPECTATOR, false);
    local.apply_abilities(FLYING_SPECTATOR, 0.05, 0.1);
    let start = traffic
        .iter()
        .rfind(|p| p["name"] == "minecraft:player_position" && p["tick"].as_i64() < Some(1))
        .ok_or("no start")?;
    let mut ours = Vec::new();
    local.apply_position(&decode::<SyncPosition>(start)?, &mut ours);
    local.advance(0.05, Input::default(), &Air, &mut ours);
    ours.clear();
    let looks: HashMap<i64, (f32, f32)> = trace["ticks"]
        .as_array()
        .ok_or("ticks")?
        .iter()
        .filter_map(|tick| {
            let look = |key: &str| {
                let bits = u32::from_str_radix(tick[key].as_str()?, 16).ok()?;
                Some(f32::from_bits(bits))
            };
            Some((tick["tick"].as_i64()?, (look("yaw")?, look("pitch")?)))
        })
        .collect();
    let mut keys = Input::default();
    let mut real = Vec::new();
    let mut moves = 0;
    for packet in traffic
        .iter()
        .filter(|p| p["tick"].as_i64() >= Some(FIRST_TICK))
    {
        let name = packet["name"].as_str().ok_or("name")?;
        let name = name.trim_start_matches("minecraft:");
        let serverbound = packet["dir"] == "serverbound";
        match name {
            "player_position" => local.apply_position(&decode(packet)?, &mut ours),
            "set_camera" => {
                let camera: SetCamera = decode(packet)?;
                let eye = measured_eye(WATCHED).filter(|_| camera.camera_id != 1);
                local.set_watched_eye(eye);
            }
            "player_input" => {
                let bits = hex_bytes(packet["wire"].as_str().ok_or("wire")?)?[0];
                keys.forward = bits & 0x01 != 0;
                keys.shift = bits & 0x20 != 0;
            }
            "client_tick_end" if serverbound => {
                // The scene holds the look like a mouse would.
                let look = looks.get(&packet["tick"].as_i64().ok_or("tick")?);
                if let Some(&(yaw, pitch)) = look {
                    local.turn(yaw - local.yaw(), pitch - local.pitch());
                }
                local.advance(0.05, keys, &Air, &mut ours);
            }
            _ => {}
        }
        if serverbound && COMPARED.contains(&name) {
            real.push((
                packet["tick"].as_i64().ok_or("tick")?,
                name,
                hex_bytes(packet["wire"].as_str().unwrap_or(""))?,
            ));
        }
    }
    let ours: Vec<_> = ours
        .iter()
        .filter_map(|p| sent(p).transpose())
        .collect::<Result<_>>()?;
    for (at, ((tick, name, body), ours)) in real.iter().zip(&ours).enumerate() {
        assert_eq!((*name, body), (ours.0, &ours.1), "packet {at}, tick {tick}");
        moves += usize::from(*name == "move_player_pos");
    }
    assert_eq!(real.len(), ours.len());
    assert!(real.len() > 100 && moves >= 9, "{} {moves}", real.len());
    Ok(())
}
