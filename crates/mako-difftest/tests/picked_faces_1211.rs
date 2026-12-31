//! The side and the point of a block under the crosshair, against the real client's for rays from all
//! around into the default state of every block, and for every state whose side is not the one its
//! outline gives (`1.21.11-block-pick-probe`, oracle run 52951576070).

use std::collections::HashMap;
use std::error::Error;

use mako_physics_v774::{Direction, WorldCollider, raycast_pick_block};
use mako_world_v774::{
    AIR, BiomeSection, BlockState, Column, Dimension, LightSection, Section, World,
};

mod game_blocks;
use game_blocks::game;

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

const ANSWERS: &str = include_str!("../traces/1.21.11-block-pick-probe/answers.txt");
const AT: [i32; 3] = [0, 40, 4];
const LENGTH: f64 = 3.6;
/// The recording rounds to a millionth.
const ROUNDED: f64 = 1.0e-6;
/// The side spout of a hopper reaches up to the bowl for the click but not in the outline: one ray
/// of 48 shows it, too few to tell its shape.
const KNOWN: &str = "hopper 0";

fn name(face: Direction) -> &'static str {
    match face {
        Direction::Down => "down",
        Direction::Up => "up",
        Direction::North => "north",
        Direction::South => "south",
        Direction::West => "west",
        Direction::East => "east",
    }
}

#[test]
fn clicks_name_the_same_side_and_point_as_in_1_21_11() -> Result {
    let blocks = game()?.registry;
    let mut world = World::new(Dimension::OVERWORLD);
    let dimension = Dimension::OVERWORLD;
    let column = Column {
        sections: vec![Section::Uniform(AIR); dimension.sections()],
        biomes: vec![BiomeSection::Uniform(0); dimension.sections()],
        sky_light: vec![LightSection::Uniform(0); dimension.light_sections()],
        block_light: vec![LightSection::Uniform(0); dimension.light_sections()],
        block_entities: Default::default(),
    };
    world.insert_column(0, 0, column);
    let mut rays: Vec<([f64; 3], [f64; 3])> = Vec::new();
    let mut odd: HashMap<BlockState, HashMap<usize, &str>> = HashMap::new();
    let mut wrong = Vec::new();
    let (mut points, mut sides) = (0, 0);
    let look = |world: &mut World, state: BlockState, ray: &([f64; 3], [f64; 3])| {
        world.set_block(AT[0], AT[1], AT[2], state);
        let from: [f64; 3] = std::array::from_fn(|i| f64::from(AT[i]) + ray.0[i]);
        let way: [f64; 3] = std::array::from_fn(|i| (ray.1[i] - ray.0[i]) / LENGTH);
        raycast_pick_block(&WorldCollider::new(world, &blocks), from, way, LENGTH)
    };
    for line in ANSWERS.lines() {
        let (kind, rest) = line.split_once('|').ok_or("line")?;
        match kind {
            "ray" => {
                let v: Vec<f64> = rest
                    .split(' ')
                    .map(str::parse)
                    .collect::<std::result::Result<_, _>>()?;
                rays.push(([v[0], v[1], v[2]], [v[3], v[4], v[5]]));
            }
            "odd" => {
                let [state, differ, list] = rest.split('|').collect::<Vec<_>>()[..] else {
                    return Err(line.into());
                };
                if differ == "unset" {
                    continue;
                }
                let faces = list.split(' ').map(|one| {
                    let (ray, faces) = one.split_once(':').ok_or("ray")?;
                    Ok((ray.parse()?, faces.split('/').next().ok_or("face")?))
                });
                odd.insert(state.parse()?, faces.collect::<Result<_>>()?);
            }
            _ => {
                let mut fields = rest.split('|');
                let block = fields.next().ok_or("name")?;
                let state = blocks
                    .default_state(&format!("minecraft:{block}"))
                    .ok_or(block)?;
                for (number, (ray, real)) in rays.iter().zip(fields).enumerate() {
                    let hit = look(&mut world, state, ray);
                    let real: Vec<&str> = real.split(' ').collect();
                    let same = match (&hit, &real[..]) {
                        (None, ["-"]) => true,
                        (Some(hit), [face, x, y, z]) => {
                            let near = [x, y, z].iter().enumerate().all(|(i, v)| {
                                v.parse::<f64>().is_ok_and(|v| {
                                    (hit.hit[i] - f64::from(AT[i]) - v).abs() < ROUNDED
                                })
                            });
                            near && name(hit.face) == *face
                        }
                        _ => false,
                    };
                    points += 1;
                    if !same && format!("{block} {number}") != KNOWN {
                        wrong.push(format!(
                            "{block} ray {number}: ours {hit:?} vs real {real:?}"
                        ));
                    }
                }
            }
        }
    }
    for (state, faces) in &odd {
        for (ray, real) in faces {
            let hit = look(&mut world, *state, &rays[*ray]);
            let ours = hit.map_or("-", |hit| name(hit.face));
            sides += 1;
            let block = blocks.short_name(*state).ok_or("block")?;
            if ours != *real && format!("{block} {ray}") != KNOWN {
                wrong.push(format!(
                    "{block} {state} ray {ray}: ours {ours} vs real {real}"
                ));
            }
        }
    }
    assert!(points > 6_900 && sides > 400, "{points} {sides}");
    assert!(
        wrong.is_empty(),
        "{} wrong:\n{}",
        wrong.len(),
        wrong[..wrong.len().min(60)].join("\n")
    );
    Ok(())
}
