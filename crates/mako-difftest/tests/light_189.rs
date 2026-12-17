//! Light levels of probed cells, recorded from the real 1.8.9 client (`light_probe`), against the
//! light the world computes for the same blocks. Scenarios: `scenarios/1.8.9-light`.

use std::error::Error;
use std::fs;
use std::path::Path;

use mako_world::{BlockState, Column, ColumnPos, World};
use serde_json::Value;

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

fn int(v: &Value) -> Result<i32> {
    Ok(i32::try_from(v.as_i64().ok_or("expected integer")?)?)
}

fn world_of(scenario: &Value) -> Result<World> {
    let mut world = World::new();
    for cx in -3..=3 {
        for cz in -3..=3 {
            world.insert_column(ColumnPos { x: cx, z: cz }, Column::empty());
        }
    }
    for b in scenario["blocks"].as_array().ok_or("blocks")? {
        let from = b["from"].as_array().ok_or("from")?;
        let to = b["to"].as_array().ok_or("to")?;
        let state = BlockState::new(
            u16::try_from(int(&b["id"])?)?,
            u8::try_from(int(&b["meta"])?)?,
        );
        for x in int(&from[0])?..=int(&to[0])? {
            for y in int(&from[1])?..=int(&to[1])? {
                for z in int(&from[2])?..=int(&to[2])? {
                    world.set_block(x, y, z, state).ok_or("outside")?;
                }
            }
        }
    }
    world.compute_light();
    Ok(world)
}

#[test]
fn light_of_probed_cells_matches_the_real_client() -> Result {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut wrong = Vec::new();
    let mut count = 0;
    for entry in fs::read_dir(root.join("scenarios/1.8.9-light"))? {
        let path = entry?.path();
        let scenario: Value = serde_json::from_slice(&fs::read(&path)?)?;
        let name = path.file_name().ok_or("name")?;
        let trace: Value =
            serde_json::from_slice(&fs::read(root.join("traces/1.8.9-light").join(name))?)?;
        let last = trace["ticks"]
            .as_array()
            .ok_or("ticks")?
            .last()
            .ok_or("tick")?;
        let world = world_of(&scenario)?;
        for (i, at) in scenario["light_probe"]
            .as_array()
            .ok_or("probe")?
            .iter()
            .enumerate()
        {
            let at = at.as_array().ok_or("at")?;
            let (x, y, z) = (int(&at[0])?, int(&at[1])?, int(&at[2])?);
            if world
                .section(mako_world::SectionPos {
                    x: x >> 4,
                    y: y >> 4,
                    z: z >> 4,
                })
                .is_some()
            {
                continue;
            }
            let want = (int(&last["light"][i][0])?, int(&last["light"][i][1])?);
            let got = (
                i32::from(world.sky_light_at(x, y, z)),
                i32::from(world.block_light_at(x, y, z)),
            );
            count += 1;
            if got != want {
                wrong.push(format!(
                    "{name:?} ({x} {y} {z}): ours {got:?}, real {want:?}"
                ));
            }
        }
    }
    assert!(count > 0);
    assert!(
        wrong.is_empty(),
        "{} of {count} differ:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
    Ok(())
}
