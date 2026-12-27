//! Which blocks the client lets stand where, against the real client's own answers for every block
//! item next to every block and every block state (`1.21.11-block-place-probe`).

use std::collections::{BTreeMap, HashMap};
use std::error::Error;

use mako_physics_v774::{Direction, Spot};
use mako_world_v774::{BlockRegistry, BlockState};
use serde_json::{Map, Value, json};

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

const BLOCKS: &str = include_str!("../traces/1.21.11-block-place-probe/blocks.txt");
const STATES: &str = include_str!("../traces/1.21.11-block-place-probe/states.txt");
const ITEMS: &str = include_str!("../traces/1.21.11-block-place-probe/items.txt");
const DEFAULTS: &str = include_str!("../traces/1.21.11-block-place-probe/defaults.txt");

/// Every block of the game with its real state ids.
struct Game {
    registry: BlockRegistry,
    /// The default states, in block order.
    defaults: Vec<BlockState>,
    states: u32,
}

fn game() -> Result<Game> {
    let mut report = Map::new();
    let mut defaults = Vec::new();
    let mut next = 0;
    for line in BLOCKS.lines() {
        let fields: Vec<&str> = line.split('|').collect();
        let [name, properties, first, default] = fields[..] else {
            return Err(line.into());
        };
        let properties: Vec<(&str, Vec<&str>)> = properties
            .split(';')
            .filter_map(|p| p.split_once(':'))
            .map(|(key, values)| (key, values.split(',').collect()))
            .collect();
        let default: u32 = default.parse()?;
        defaults.push(default);
        next = first.parse()?;
        let count: usize = properties.iter().map(|(_, values)| values.len()).product();
        let states: Vec<Value> = (0..count)
            .map(|index| {
                let mut rest = index;
                let mut given = Map::new();
                for (key, values) in properties.iter().rev() {
                    given.insert((*key).into(), values[rest % values.len()].into());
                    rest /= values.len();
                }
                let id = next;
                next += 1;
                json!({"id": id, "default": id == default, "properties": given})
            })
            .collect();
        report.insert(format!("minecraft:{name}"), json!({ "states": states }));
    }
    let registry = BlockRegistry::from_blocks_report(Value::Object(report).to_string().as_bytes())?;
    Ok(Game {
        registry,
        defaults,
        states: next,
    })
}

/// The scenes of the probe: where the tested block stands from the target, the clicked face and
/// what else stands around.
type Scene = ([i32; 3], Direction, &'static [([i32; 3], &'static str)]);

const BELOW: [i32; 3] = [0, -1, 0];
const ABOVE: [i32; 3] = [0, 1, 0];
const NORTH: [i32; 3] = [0, 0, -1];
const SOUTH: [i32; 3] = [0, 0, 1];
const BELOW_NORTH: [i32; 3] = [0, -1, -1];

fn scene(name: &str) -> Option<Scene> {
    Some(match name {
        "below" => (BELOW, Direction::Up, &[]),
        "above" | "above_sneak" => (ABOVE, Direction::Down, &[]),
        "north" | "north_sneak" => (NORTH, Direction::South, &[]),
        "north_floor" => (NORTH, Direction::Up, &[(BELOW, "stone")]),
        "above_grass" => (ABOVE, Direction::Up, &[(BELOW, "grass_block")]),
        "north_sand" => (NORTH, Direction::Up, &[(BELOW, "sand")]),
        "beside_sand" => (BELOW_NORTH, Direction::Up, &[(BELOW, "sand")]),
        "above_sand" => (ABOVE, Direction::Up, &[(BELOW, "sand")]),
        "below_beside_water" => (BELOW, Direction::Up, &[(BELOW_NORTH, "water")]),
        "beside_plant" => (BELOW_NORTH, Direction::Up, &[(NORTH, "chorus_plant")]),
        "below_beside_plant" => (BELOW, Direction::Up, &[(NORTH, "chorus_plant")]),
        "south_of_plant" => (SOUTH, Direction::Up, &[(NORTH, "chorus_plant")]),
        "below_in_water" => (BELOW, Direction::Up, &[([0; 3], "water")]),
        _ => return None,
    })
}

fn stays(game: &Game, setup: &str, block: &str, other: BlockState) -> Result<bool> {
    let name = setup.strip_suffix("_dark");
    let light = if name.is_some() { 0 } else { 15 };
    let (tested, face, around) = scene(name.unwrap_or(setup)).ok_or("an unknown scene")?;
    let default = |name: &str| game.registry.default_state(&format!("minecraft:{name}"));
    let placed = default(block).ok_or("unknown block")?;
    let air = default("air");
    Ok(Spot {
        registry: &game.registry,
        tags: None,
        block_at: |x, y, z| {
            if [x, y, z] == tested {
                return Some(other);
            }
            around
                .iter()
                .find(|(at, _)| *at == [x, y, z])
                .map_or(air, |(_, name)| default(name))
        },
        at: [0; 3],
        light: light..=light,
        face,
    }
    .holds(placed))
}

fn numbers(ranges: &str) -> Result<Vec<u32>> {
    let mut list = Vec::new();
    for range in ranges.split(',').filter(|range| *range != "-") {
        let (first, last) = range.split_once('-').unwrap_or((range, range));
        list.extend(first.parse::<u32>()?..=last.parse::<u32>()?);
    }
    Ok(list)
}

/// Placed by the item use after the click, which the probe does not make.
fn is_placed_later(item: &str) -> bool {
    matches!(item, "lily_pad" | "frogspawn")
}

fn report(wrong: &BTreeMap<String, Vec<String>>) -> String {
    wrong
        .iter()
        .map(|(what, states)| {
            let first = states.iter().take(12).cloned().collect::<Vec<_>>();
            format!("{what}: {} states, {}", states.len(), first.join(" "))
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn every_kind_of_block_stays_next_to_the_same_states_as_in_1_21_11() -> Result {
    let game = game()?;
    assert_eq!(game.states, 29_671);
    let blocks = item_blocks();
    let mut wrong: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut checked = 0usize;
    for line in STATES.lines() {
        let (places, ids) = line.split_once('|').ok_or("line")?;
        let mut accepted = vec![false; game.states as usize];
        for id in numbers(ids)? {
            accepted[id as usize] = true;
        }
        for place in places.split(' ') {
            let (setup, item) = place.split_once(':').ok_or("place")?;
            // A bed asks for room beside it, which depends on the way the player looks.
            if item.ends_with("_bed") {
                continue;
            }
            let block = blocks.get(item).ok_or("item")?.0;
            for (state, &expected) in (0u32..).zip(&accepted) {
                if stays(&game, setup, block, state)? != expected {
                    wrong
                        .entry(format!("{setup} {item}, real {expected}"))
                        .or_default()
                        .push(game.registry.state_name(state).unwrap_or_default());
                }
                checked += 1;
            }
        }
    }
    assert!(wrong.is_empty(), "{}", report(&wrong));
    assert!(checked > 2_000_000, "{checked}");
    Ok(())
}

/// The block each item places and the number of its kind.
fn item_blocks() -> HashMap<&'static str, (&'static str, &'static str)> {
    ITEMS
        .lines()
        .filter_map(|line| {
            let mut fields = line.split('|');
            Some((fields.next()?, (fields.next()?, fields.next()?)))
        })
        .collect()
}

#[test]
fn every_block_item_stays_next_to_the_same_blocks_as_in_1_21_11() -> Result {
    let game = game()?;
    let blocks = item_blocks();
    let mut kinds: HashMap<&str, Vec<&str>> = HashMap::new();
    for (item, (_, kind)) in &blocks {
        if !item.ends_with("_bed") && !is_placed_later(item) {
            kinds.entry(kind).or_default().push(item);
        }
    }
    let mut wrong: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut checked = 0usize;
    for line in DEFAULTS.lines() {
        let (places, ids) = line.split_once('|').ok_or("line")?;
        let mut accepted = vec![ids == "*"; game.defaults.len()];
        if ids != "*" {
            for id in numbers(ids)? {
                accepted[id as usize] = true;
            }
        }
        for place in places.split(' ') {
            let (setup, kind) = place.split_once(':').ok_or("place")?;
            let items = kinds.get(kind).map_or(&[][..], Vec::as_slice);
            let step = items.len().clamp(1, 7);
            for (nth, item) in items.iter().enumerate() {
                let block = blocks.get(item).ok_or("item")?.0;
                // Every block for one item of the kind or another.
                for index in (nth % step..game.defaults.len()).step_by(step) {
                    if stays(&game, setup, block, game.defaults[index])? != accepted[index] {
                        wrong
                            .entry(format!("{setup} {item}, real {}", accepted[index]))
                            .or_default()
                            .push(
                                game.registry
                                    .state_name(game.defaults[index])
                                    .unwrap_or_default(),
                            );
                    }
                    checked += 1;
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{}", report(&wrong));
    assert!(checked > 1_000_000, "{checked}");
    Ok(())
}
