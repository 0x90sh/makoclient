//! A spectator who looks through a cow against the real 1.21.11 client
//! (`scenarios/1.21.11-spectator-camera`, oracle run 52125176221): every teleport answer,
//! movement, key and tick end packet must be the real one's, in its order.

use std::collections::HashMap;
use std::error::Error;
use std::fs;
use std::path::Path;

use mako_client_v774::v774_player::{Key, LocalPlayer, Outgoing};
use mako_client_v774::v774_spectator_view::Watched;
use mako_physics_v774::{
    Aabb, BlockPhysics, CollisionWorld, Input, InteractionPacket, MovePacket, WorldCollider,
};
use mako_protocol::packet::Packet;
use mako_protocol::v774::configuration::{Registry, RegistryEntry};
use mako_protocol::v774::entities::LpVec3;
use mako_protocol::v774::entities::clientbound::{
    ACTION_UPDATE_GAME_MODE, PlayerInfoEntry, PlayerInfoUpdate, SpawnEntity,
};
use mako_protocol::v774::hud::clientbound::SetCamera;
use mako_protocol::v774::play::clientbound::SyncPosition;
use mako_protocol::v774::session::PlayEvent;
use mako_world_v774::{BlockRegistry, Dimension, RegistryLookups, World};
use serde_json::Value;

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

const SPECTATOR: i8 = 3;
const FLYING_SPECTATOR: i8 = 0x07;
const COW: i32 = 3;

/// A world with these entities in a row before the player: number, type and place.
fn world(entities: &[(i32, &str, f64)]) -> Result<World> {
    let types = Registry {
        id: "minecraft:entity_type".into(),
        entries: entities
            .iter()
            .map(|(_, name, _)| RegistryEntry {
                id: (*name).into(),
                data: None,
            })
            .collect(),
    };
    let mut world = World::new(Dimension::OVERWORLD);
    world.registries = RegistryLookups::from_registries(&[types], &[])?;
    for (kind, (entity_id, _, z)) in (0..).zip(entities) {
        world.entities.spawn(&SpawnEntity {
            entity_id: *entity_id,
            uuid: *entity_id as u128,
            kind,
            position: [0.5, 4.0, *z],
            velocity: LpVec3::default(),
            pitch: 0,
            yaw: 0,
            head_yaw: 0,
            data: 0,
        });
    }
    Ok(world)
}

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
    // Into a cow by a click, from the first settled tick on.
    let (packets, moves) = replay("camera", (COW, "minecraft:cow", 3.0), 21, i64::MAX)?;
    assert!(packets > 100 && moves >= 9, "{packets} {moves}");
    // `/spectate` on a creeper, back and in again, until the scene changes the game mode.
    let (packets, moves) = replay("command", (9, "minecraft:creeper", 5.0), 5, 79)?;
    assert!(packets > 75 && moves == 1, "{packets} {moves}");
    Ok(())
}

/// The player's own tab list entry, which the scene does not hold.
fn tab_list(local: &mut LocalPlayer, mode: i32) {
    let update = PlayerInfoUpdate {
        actions: ACTION_UPDATE_GAME_MODE,
        entries: vec![PlayerInfoEntry {
            game_mode: Some(mode),
            ..PlayerInfoEntry::default()
        }],
    };
    local.apply_event(&PlayEvent::PlayerInfoUpdate(update), &mut Vec::new());
}

/// Replays the ticks `first` to `last` of a scene and returns how many packets and plain movement
/// packets were compared.
fn replay(name: &str, entity: (i32, &str, f64), first: i64, last: i64) -> Result<(usize, usize)> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("traces/1.21.11-spectator-camera")
        .join(format!("{name}.json"));
    let trace: Value = serde_json::from_str(&fs::read_to_string(path)?)?;
    let traffic = trace["traffic"].as_array().ok_or("traffic")?;
    let mut local = LocalPlayer::new();
    local.join(1, SPECTATOR, false);
    tab_list(&mut local, SPECTATOR.into());
    local.apply_abilities(FLYING_SPECTATOR, 0.05, 0.1);
    // What stands before the first tick still carries the numbers of the scene before.
    let begin = traffic
        .iter()
        .position(|p| p["tick"] == 1)
        .ok_or("no first tick")?;
    let start = traffic[..begin]
        .iter()
        .rfind(|p| p["name"] == "minecraft:player_position")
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
    let world = world(&[entity])?;
    let mut watched = None;
    let mut arrived = Vec::new();
    let mut real = Vec::new();
    let mut moves = 0;
    for packet in traffic[begin..]
        .iter()
        .filter(|p| (Some(first)..=Some(last)).contains(&p["tick"].as_i64()))
    {
        let name = packet["name"].as_str().ok_or("name")?;
        let name = name.trim_start_matches("minecraft:");
        let serverbound = packet["dir"] == "serverbound";
        match name {
            "player_position" | "set_camera" => arrived.push(packet),
            // The trace notes a packet when it arrives; the client handles it a moment later,
            // where it answers the teleport.
            "accept_teleportation" => {
                for packet in arrived.drain(..) {
                    if packet["name"] == "minecraft:player_position" {
                        local.apply_position(&decode(packet)?, &mut ours);
                        continue;
                    }
                    let camera: SetCamera = decode(packet)?;
                    watched = Watched::after(watched.take(), camera.camera_id, 1, &world);
                    local.set_watched(watched.clone());
                }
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
    Ok((real.len(), moves))
}

/// From inside the cow a spectator clicks the zombie behind it (`aim`, oracle run 52143646812): a
/// use, a pick and an attack must be the recorded packets.
#[test]
fn a_spectator_clicks_from_inside_the_entity() -> Result {
    const ZOMBIE: i32 = 4;
    const CLICKS: [(i64, Key); 3] = [
        (40, Key::Use),
        (50, Key::Pick { data: false }),
        (60, Key::Attack),
    ];
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("traces/1.21.11-spectator-camera/aim.json");
    let trace: Value = serde_json::from_str(&fs::read_to_string(path)?)?;
    let traffic = trace["traffic"].as_array().ok_or("traffic")?;
    let world = world(&[
        (COW, "minecraft:cow", 3.0),
        (ZOMBIE, "minecraft:zombie", 6.0),
    ])?;
    let blocks = BlockRegistry::from_blocks_report(
        br#"{"minecraft:air": {"states": [{"id": 0, "default": true}]}}"#,
    )?;
    let mut local = LocalPlayer::new();
    local.join(1, SPECTATOR, false);
    tab_list(&mut local, SPECTATOR.into());
    local.apply_abilities(FLYING_SPECTATOR, 0.05, 0.1);
    let into_cow = traffic
        .iter()
        .find(|p| p["name"] == "minecraft:player_position" && p["tick"] == 20)
        .ok_or("no teleport")?;
    let mut out = Vec::new();
    local.apply_position(&decode::<SyncPosition>(into_cow)?, &mut out);
    local.set_watched(Watched::after(None, COW, 1, &world));
    for (tick, key) in CLICKS {
        out.clear();
        local.press(key);
        match key {
            Key::Use => local.release_use(),
            Key::Attack => local.release_attack(),
            _ => {}
        }
        local.advance(
            0.05,
            Input::default(),
            &WorldCollider::new(&world, &blocks),
            &mut out,
        );
        let ours: Vec<Vec<u8>> = out
            .iter()
            .filter_map(|p| clicked(p).transpose())
            .collect::<Result<_>>()?;
        let real: Vec<Vec<u8>> = traffic
            .iter()
            .filter(|p| p["dir"] == "serverbound" && p["tick"] == tick)
            .filter(|p| {
                ["minecraft:interact", "minecraft:pick_item_from_entity"]
                    .iter()
                    .any(|name| p["name"] == *name)
            })
            .map(|p| hex_bytes(p["wire"].as_str().ok_or("wire")?))
            .collect::<Result<_>>()?;
        assert!(!real.is_empty(), "tick {tick}");
        assert_eq!(ours, real, "tick {tick}");
    }
    Ok(())
}

fn clicked(packet: &Outgoing) -> Result<Option<Vec<u8>>> {
    let mut out = Vec::new();
    match packet {
        Outgoing::Interact(InteractionPacket::Attack(p)) => p.encode_body(&mut out)?,
        Outgoing::PickEntity(p) => p.encode_body(&mut out)?,
        _ => return Ok(None),
    }
    Ok(Some(out))
}
