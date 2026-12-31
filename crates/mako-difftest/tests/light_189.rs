//! Light levels of probed cells, recorded from the real 1.8.9 client (`light_probe`), against the
//! light the world computes for the same blocks. Scenarios: `scenarios/1.8.9-light`.

use std::error::Error;
use std::fs;
use std::path::Path;

use mako_world::{BlockState, Column, ColumnPos, LightData, Section, World};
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

/// The eyes of a player over its feet; the real client changes the cell at the same height (`e06_heights`).
const EYES: f64 = 1.62;

/// A scenario of `1.8.9-entity-light` (oracle run 52963233050) and the last tick of its trace.
fn entity_light(name: &str) -> Result<(Value, Value)> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let read = |kind: &str| -> Result<Value> {
        let path = root.join(format!("{kind}/1.8.9-entity-light/{name}.json"));
        Ok(serde_json::from_slice(&fs::read(path)?)?)
    };
    let trace = read("traces")?;
    let last = trace["ticks"].as_array().and_then(|ticks| ticks.last());
    Ok((read("scenarios")?, last.ok_or("tick")?.clone()))
}

fn list(v: &Value) -> Result<&Vec<Value>> {
    Ok(v.as_array().ok_or("expected a list")?)
}

fn levels(v: &Value) -> Result<(u8, u8)> {
    Ok((u8::try_from(int(&v[0])?)?, u8::try_from(int(&v[1])?)?))
}

/// The cell with the eyes of a probed player.
fn eye_cell(feet: &Value) -> Result<[i32; 3]> {
    let at = |n: usize| feet[n].as_f64().ok_or("feet");
    Ok([
        at(0)?.floor() as i32,
        (at(1)? + EYES).floor() as i32,
        at(2)?.floor() as i32,
    ])
}

/// Dark air with `block` in the middle of a section, and the light the real client had in the cells around it.
fn lit_cell(block: BlockState, cells: &[([i32; 3], (u8, u8))]) -> Result<World> {
    let mut world = World::new();
    let (mut sky_light, mut block_light) = (LightData::Uniform(0), LightData::Uniform(0));
    for ([x, y, z], (sky, lamp)) in cells {
        let index = Section::index(
            usize::try_from(8 + x)?,
            usize::try_from(8 + y)?,
            usize::try_from(8 + z)?,
        );
        sky_light.set(index, *sky);
        block_light.set(index, *lamp);
    }
    let mut section = Section::empty_lit(0);
    section.set_light(block_light, sky_light);
    section.set(8, 8, 8, block);
    let mut column = Column::empty();
    column.sections[0] = Some(section);
    world.insert_column(ColumnPos { x: 0, z: 0 }, column);
    Ok(world)
}

#[test]
fn a_head_in_the_cell_of_a_slab_or_stairs_is_lit_by_what_is_around_it() -> Result {
    const AROUND: [[i32; 3]; 7] = [
        [0, 0, 0],
        [1, 0, 0],
        [-1, 0, 0],
        [0, 1, 0],
        [0, -1, 0],
        [0, 0, 1],
        [0, 0, -1],
    ];
    for (name, id, meta) in [
        ("e02_slab", 44, 8),
        ("e03_stairs", 53, 4),
        ("e05_stone", 1, 0),
    ] {
        let (_, tick) = entity_light(name)?;
        let (raw, drawn) = (list(&tick["light"])?, list(&tick["entity_light"])?);
        assert_eq!((raw.len(), drawn.len()), (42, 42));
        for (raw, drawn) in raw.chunks(7).zip(drawn.chunks(7)) {
            let raw = raw.iter().map(levels).collect::<Result<Vec<_>>>()?;
            let cells: Vec<_> = AROUND.into_iter().zip(raw).collect();
            let world = lit_cell(BlockState::new(id, meta), &cells)?;
            for ([x, y, z], drawn) in AROUND.into_iter().zip(drawn) {
                let ours = world.drawn_light(8 + x, 8 + y, 8 + z);
                assert_eq!(ours, levels(drawn)?, "{name} {x} {y} {z}: {cells:?}");
            }
        }
    }
    Ok(())
}

/// Every full or half block in the open: the light of the sky shows through to an entity in the same ones.
#[test]
fn the_same_blocks_as_in_the_real_client_are_lit_by_what_is_around_them() -> Result {
    let (scenario, tick) = entity_light("e01_every_block")?;
    let blocks = list(&scenario["blocks"])?;
    let shown: Vec<_> = blocks.iter().filter(|b| b["from"][1] == 100).collect();
    let (raw, drawn) = (list(&tick["light"])?, list(&tick["entity_light"])?);
    assert_eq!((shown.len(), raw.len(), drawn.len()), (123, 123, 123));
    let mut lifted = 0;
    for ((block, raw), drawn) in shown.iter().zip(raw).zip(drawn) {
        let id = u16::try_from(int(&block["id"])?)?;
        let own = levels(raw)?.0;
        let around = |at: [i32; 3]| (at, (if at == [0; 3] { own } else { 15 }, 0));
        let cells = [[0, 0, 0], [1, 0, 0], [-1, 0, 0], [0, 1, 0], [0, 0, 1]].map(around);
        let ours = lit_cell(BlockState::new(id, 0), &cells)?.drawn_light(8, 8, 8);
        assert_eq!(ours.0, levels(drawn)?.0, "block {id}");
        lifted += usize::from(ours.0 > own);
    }
    assert_eq!(lifted, 20);
    Ok(())
}

#[test]
fn a_head_inside_a_wide_ceiling_of_slabs_is_dark_like_in_the_real_client() -> Result {
    let (scenario, tick) = entity_light("e06_heights")?;
    let world = world_of(&scenario)?;
    let mut dark = 0;
    for (feet, drawn) in list(&scenario["entity_light_probe"])?
        .iter()
        .zip(list(&tick["entity_light"])?)
    {
        let [x, y, z] = eye_cell(feet)?;
        if !(62..=63).contains(&y) {
            continue;
        }
        let real = levels(drawn)?;
        assert_eq!(real == (0, 0), y == 63, "{feet}");
        assert_eq!(world.drawn_light(x, y, z) == (0, 0), y == 63, "{feet}");
        dark += usize::from(y == 63);
    }
    assert_eq!(dark, 13);
    Ok(())
}
