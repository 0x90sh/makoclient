//! What a placed redstone wire reaches to and where a chorus plant may be placed, against the real
//! client's own answers (`1.21.11-placement-wire`, run 52174022542).

use std::error::Error;

use mako_physics_v774::{Direction, Spot, wire_state};
use mako_world_v774::BlockState;

mod game_blocks;
use game_blocks::game;

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

const WIRE: &str = include_str!("../traces/1.21.11-placement-wire/wire.txt");
const CHORUS: &str = include_str!("../traces/1.21.11-placement-wire/chorus.txt");

#[test]
fn a_wire_reaches_to_the_same_states_as_in_1_21_11() -> Result {
    let game = game()?;
    let registry = &game.registry;
    let air = registry.default_state("minecraft:air").ok_or("air")?;
    let stone = registry.default_state("minecraft:stone").ok_or("stone")?;
    let mut wrong = Vec::new();
    for line in WIRE.lines() {
        let (side, ids) = line.split_once(' ').ok_or("line")?;
        let (at, across) = match side {
            "north" => ([0, 0, -1], ["east", "west"]),
            "south" => ([0, 0, 1], ["east", "west"]),
            "east" => ([1, 0, 0], ["north", "south"]),
            "west" => ([-1, 0, 0], ["north", "south"]),
            _ => return Err("an unknown side".into()),
        };
        let mut reached = vec![false; registry.state_count()];
        for range in ids.split(',') {
            let (first, last) = range.split_once('-').unwrap_or((range, range));
            reached[first.parse::<usize>()?..=last.parse::<usize>()?].fill(true);
        }
        for (other, &expected) in (0u32..).zip(&reached) {
            let other: BlockState = other;
            let block_at = |x, y, z| {
                Some(if [x, y, z] == at {
                    other
                } else if [x, y, z] == [0, -1, 0] {
                    stone
                } else {
                    air
                })
            };
            let wire = wire_state(registry, block_at, [0; 3], "0").ok_or("wire")?;
            let joined = across
                .iter()
                .all(|key| registry.property(wire, key) == Some("none"));
            if joined != expected {
                wrong.push(format!(
                    "{side} of {:?}, real {expected}",
                    registry.state_name(other)
                ));
            }
        }
    }
    let first = wrong.iter().take(12).cloned().collect::<Vec<_>>();
    assert!(wrong.is_empty(), "{}: {}", wrong.len(), first.join("; "));
    Ok(())
}

#[test]
fn a_chorus_plant_is_placed_where_1_21_11_places_it() -> Result {
    let game = game()?;
    let registry = &game.registry;
    let default = |name: &str| registry.default_state(&format!("minecraft:{name}"));
    let air = default("air").ok_or("air")?;
    let plant = default("chorus_plant").ok_or("chorus plant")?;
    let mut wrong = Vec::new();
    for line in CHORUS.lines() {
        let fields = line.split(' ').collect::<Vec<_>>();
        let [below, above, north, below_north, east, accepted] = fields[..] else {
            return Err("line".into());
        };
        let around = [
            ([0, -1, 0], below),
            ([0, 1, 0], above),
            ([0, 0, -1], north),
            ([0, -1, -1], below_north),
            ([1, 0, 0], east),
        ];
        let held = Spot {
            registry,
            tags: None,
            block_at: |x, y, z| {
                around
                    .iter()
                    .find(|(at, _)| *at == [x, y, z])
                    .map_or(Some(air), |(_, name)| default(name))
            },
            at: [0; 3],
            light: 15..=15,
            face: Direction::Up,
        }
        .holds(plant);
        if held != (accepted == "1") {
            wrong.push(line);
        }
    }
    assert_eq!(CHORUS.lines().count(), 432);
    assert!(wrong.is_empty(), "{}: {wrong:?}", wrong.len());
    Ok(())
}
