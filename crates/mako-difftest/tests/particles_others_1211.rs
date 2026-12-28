//! Where the real 1.21.11 client's dust of other players is born, next to where ours shows their
//! bodies (`traces/1.21.11-particles-others`). A particle at the server's newest place would tell more
//! about an invisible player than the real client does.

use std::error::Error;
use std::fs;
use std::path::Path;

use mako_protocol::Packet;
use mako_protocol::v774::entities::clientbound::{MoveEntityPos, SpawnEntity, SyncEntityPosition};
use mako_world_v774::{EntityStore, Motions, TICK_SECONDS, motion_rules};
use serde_json::Value;

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

fn bytes(wire: &str) -> Result<Vec<u8>> {
    Ok((0..wire.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&wire[i..i + 2], 16))
        .collect::<std::result::Result<Vec<u8>, _>>()?)
}

#[test]
fn dust_is_born_under_the_body_that_is_shown() -> Result {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("traces/1.21.11-particles-others/sprint_players.json");
    let trace: Value = serde_json::from_slice(&fs::read(path)?)?;
    let mut store = EntityStore::new();
    let mut motions = Motions::default();
    let (mut pieces, mut held, mut behind) = (0, 0, 0.0);
    for tick in trace["ticks"].as_array().ok_or("ticks")? {
        for packet in tick["packets"].as_array().ok_or("packets")? {
            let body = bytes(packet["wire"].as_str().ok_or("wire")?)?;
            let mut r = body.as_slice();
            match (packet["type"].as_str(), packet["class"].as_str()) {
                (Some("recv_add_entity"), _) => store.spawn(&SpawnEntity::decode_body(&mut r)?),
                (Some("recv_move_entity"), Some("Pos")) => {
                    store.move_rel(&MoveEntityPos::decode_body(&mut r)?);
                }
                (Some("recv_entity_position_sync"), _) => {
                    store.sync_position(&SyncEntityPosition::decode_body(&mut r)?);
                }
                _ => {}
            }
        }
        motions.track_rules(&store, |_| motion_rules("minecraft:player"));
        motions.advance(TICK_SECONDS as f32, &store);
        for piece in tick["dust"].as_array().ok_or("dust")? {
            let [x, z] = [0, 2].map(|axis| piece[axis].as_f64().unwrap_or(f64::NAN));
            let under = store.iter().find_map(|entity| {
                let shown = motions.sample(entity.id)?.position;
                (shown[2] - z).abs().lt(&0.301).then_some((entity, shown))
            });
            let Some((entity, shown)) = under else {
                return Err(format!("nobody at {x} {z}").into());
            };
            // Half the body's width to each side, but not out of the block of the last move packet.
            let edge = motions.dust_edge(entity.id);
            assert_eq!(edge[1], None);
            let [low, high] = [-0.3, 0.3].map(|side| {
                let at = shown[0] + side;
                edge[0].map_or(at, |block| at.clamp(block, block + 1.0))
            });
            assert!(
                (low - 0.001..=high + 0.001).contains(&x),
                "{}: {low} to {high}, shown {}, dust {x}, server {}",
                tick["tick"],
                shown[0],
                entity.position[0]
            );
            pieces += 1;
            held += u32::from(edge[0].is_some() && high - low < 0.001);
            behind += entity.position[0] - shown[0];
        }
    }
    println!(
        "{pieces} pieces, on average {:.2} behind, {held} on the edge of a block",
        behind / f64::from(pieces)
    );
    assert!(pieces > 600 && held > 100);
    Ok(())
}
