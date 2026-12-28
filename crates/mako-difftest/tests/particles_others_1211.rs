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
    let (mut pieces, mut behind) = (0, 0.0);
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
                (shown[2] - z).abs().lt(&0.31).then_some((entity, shown))
            });
            let Some((entity, shown)) = under else {
                return Err(format!("nobody at {x} {z}").into());
            };
            assert!(
                (shown[0] - x).abs() < 0.31,
                "{}: shown {}, dust {x}, server {}",
                tick["tick"],
                shown[0],
                entity.position[0]
            );
            pieces += 1;
            behind += entity.position[0] - shown[0];
        }
    }
    println!(
        "{pieces} pieces, on average {:.2} behind",
        behind / f64::from(pieces)
    );
    assert!(pieces > 600);
    Ok(())
}
