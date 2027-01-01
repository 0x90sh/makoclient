//! Two chests side by side that make one, as the real server joins, parts and orders them
//! (`1.21.11-double-chests`, run 52193683194).

use mako_physics_v774::{Direction, is_sturdy};
use mako_protocol::v774::play::BlockPos;
use mako_world_v774::{BlockRegistry, BlockState};

use super::placement::{Horizontal, PlacementClick, PlacementWorld, horizontal_face, state_with};

/// Copper chests by age; a waxed one has `waxed_` before its name.
const COPPER: [&str; 4] = [
    "copper_chest",
    "exposed_copper_chest",
    "weathered_copper_chest",
    "oxidized_copper_chest",
];

/// How old a copper chest is and whether it is waxed.
fn copper(name: &str) -> Option<(usize, bool)> {
    let bare = name.strip_prefix("waxed_");
    let age = COPPER.iter().position(|c| *c == bare.unwrap_or(name))?;
    Some((age, bare.is_some()))
}

/// Chests that can have a second half; an ender chest cannot.
pub fn is_chest(name: &str) -> bool {
    matches!(name, "chest" | "trapped_chest") || copper(name).is_some()
}

/// The block that two chests become: copper takes the younger age, and is waxed only when both are.
fn together(a: &str, b: &str) -> Option<String> {
    if let (Some((age_a, wax_a)), Some((age_b, wax_b))) = (copper(a), copper(b)) {
        let wax = if wax_a && wax_b { "waxed_" } else { "" };
        return Some(format!("{wax}{}", COPPER[age_a.min(age_b)]));
    }
    (a == b).then(|| a.to_string())
}

fn facing(registry: &BlockRegistry, state: BlockState) -> Option<Horizontal> {
    Horizontal::named(registry.property(state, "facing")?)
}

fn at(pos: BlockPos, side: Horizontal) -> BlockPos {
    let (dx, dz) = side.offset();
    BlockPos {
        x: pos.x + dx,
        z: pos.z + dz,
        ..pos
    }
}

/// A half and the side its partner stands on: a left half has it on the right of where it looks.
const HALVES: [&str; 2] = ["left", "right"];

fn partner_side(facing: Horizontal, half: &str) -> Horizontal {
    if half == "left" {
        facing.right()
    } else {
        facing.left()
    }
}

/// The side, by name, on which the other half of the double chest `state` stands.
pub(super) fn partner_of(registry: &BlockRegistry, state: BlockState) -> Option<&'static str> {
    let half = registry.property(state, "type")?;
    let half = HALVES.into_iter().find(|h| *h == half)?;
    Some(partner_side(facing(registry, state)?, half).name())
}

/// The single chest at `pos` that looks to `ahead` and can join `name`.
fn free_half(
    registry: &BlockRegistry,
    world: &mut dyn PlacementWorld,
    pos: BlockPos,
    ahead: Horizontal,
    name: &str,
) -> Option<BlockState> {
    let state = world.block(pos.x, pos.y, pos.z)?;
    let fits = registry.property(state, "type") == Some("single")
        && facing(registry, state) == Some(ahead)
        && together(registry.short_name(state)?, name).is_some();
    fits.then_some(state)
}

/// The cells of a chest placed at `target`; `single` already looks at the player.
///
/// It joins a chest beside it that looks the same way, first as the left half. With sneak it joins
/// only the chest whose side was clicked, and turns like that one.
pub(super) fn place(
    registry: &BlockRegistry,
    world: &mut dyn PlacementWorld,
    single: BlockState,
    click: PlacementClick,
) -> Vec<(BlockPos, BlockState)> {
    let target = click.target;
    joined(registry, world, single, click).unwrap_or_else(|| vec![(target, single)])
}

fn joined(
    registry: &BlockRegistry,
    world: &mut dyn PlacementWorld,
    single: BlockState,
    click: PlacementClick,
) -> Option<Vec<(BlockPos, BlockState)>> {
    let name = registry.short_name(single)?;
    let target = click.target;
    let (ahead, half, there, other) = if click.sneaking {
        let towards = horizontal_face(click.face)?.opposite();
        let there = at(target, towards);
        let ahead = facing(registry, world.block(there.x, there.y, there.z)?)?;
        let half = HALVES
            .into_iter()
            .find(|half| partner_side(ahead, half) == towards)?;
        let other = free_half(registry, world, there, ahead, name)?;
        (ahead, half, there, other)
    } else {
        let ahead = facing(registry, single)?;
        HALVES.into_iter().find_map(|half| {
            let there = at(target, partner_side(ahead, half));
            let other = free_half(registry, world, there, ahead, name)?;
            Some((ahead, half, there, other))
        })?
    };
    let block = format!("minecraft:{}", together(registry.short_name(other)?, name)?);
    let block = registry.default_state(&block)?;
    let half_of = |state: BlockState, half: &str| {
        let wet = registry.property(state, "waterlogged").unwrap_or("false");
        state_with(
            registry,
            block,
            &[
                ("facing", ahead.name()),
                ("type", half),
                ("waterlogged", wet),
            ],
        )
    };
    let far = if half == "left" { "right" } else { "left" };
    Some(vec![
        (target, half_of(single, half)?),
        (there, half_of(other, far)?),
    ])
}

/// Where the other half of the chest `state` at `pos` stands, if it is there.
pub fn partner(
    registry: &BlockRegistry,
    world: &mut dyn PlacementWorld,
    pos: BlockPos,
    state: BlockState,
) -> Option<BlockPos> {
    let half = registry.property(state, "type")?;
    let name = registry.short_name(state)?;
    if !is_chest(name) || !HALVES.contains(&half) {
        return None;
    }
    let there = at(pos, partner_side(facing(registry, state)?, half));
    let other = world.block(there.x, there.y, there.z)?;
    is_other_half(registry, state, other).then_some(there)
}

/// Whether `other` fits to the half chest `state` when it stands on the right side.
fn is_other_half(registry: &BlockRegistry, state: BlockState, other: BlockState) -> bool {
    let half = registry.property(other, "type");
    half.is_some_and(|half| HALVES.contains(&half))
        && half != registry.property(state, "type")
        && registry.short_name(other) == registry.short_name(state)
        && facing(registry, other) == facing(registry, state)
}

/// Whether the chest `state` is half a double one whose other half would stand on `side`, where now `beside` is.
pub(super) fn loses_partner(
    registry: &BlockRegistry,
    state: BlockState,
    side: Direction,
    beside: BlockState,
) -> bool {
    let towards = partner_of(registry, state).and_then(Horizontal::named);
    towards.is_some_and(|towards| {
        let (x, z) = towards.offset();
        (side.offset() == (x, 0, z) || crate::v774::block_ticks::fault(64))
            && !is_other_half(registry, state, beside)
    })
}

/// Where the other half of a door, a bed or a tall plant is, if it is there. One item is both.
pub(super) fn other_half(
    registry: &BlockRegistry,
    world: &mut dyn PlacementWorld,
    pos: BlockPos,
    state: BlockState,
) -> Option<BlockPos> {
    let ahead = || facing(registry, state);
    let above = |up: i32| BlockPos {
        y: pos.y + up,
        ..pos
    };
    // The halves of stairs and trapdoors are called top and bottom.
    let half = registry.property(state, "half");
    let (part, other, there) = match half.or_else(|| registry.property(state, "part"))? {
        "lower" => ("half", "upper", above(1)),
        "upper" => ("half", "lower", above(-1)),
        "foot" => ("part", "head", at(pos, ahead()?)),
        "head" => ("part", "foot", at(pos, ahead()?.opposite())),
        _ => return None,
    };
    let found = world.block(there.x, there.y, there.z)?;
    let fits = registry.short_name(found) == registry.short_name(state)
        && registry.property(found, part) == Some(other)
        && registry.property(found, "facing") == registry.property(state, "facing");
    fits.then_some(there)
}

/// Whether a chest below this block stays shut: full blocks do that, but not all of them
/// (`1.21.11-double-chests`, `covered`; `1.21.11-double-chests-more`, `tops_1` and `tops_2`).
pub fn keeps_shut(registry: &BlockRegistry, above: BlockState) -> bool {
    let Some(name) = registry.short_name(above) else {
        return false;
    };
    // A little lower or softer than a full block, or not to be seen at all.
    if matches!(name, "soul_sand" | "mud" | "barrier" | "slime_block")
        || name.ends_with("shulker_box")
    {
        return true;
    }
    let lets_open = matches!(
        name,
        "beacon"
            | "composter"
            | "frosted_ice"
            | "glowstone"
            | "honey_block"
            | "ice"
            | "moving_piston"
            | "observer"
            | "piston"
            | "redstone_block"
            | "scaffolding"
            | "sea_lantern"
            | "snow"
            | "sticky_piston"
            | "tnt"
    ) || ["glass", "_leaves", "copper_bulb", "copper_grate"]
        .iter()
        .any(|end| name.ends_with(end));
    let sides = [
        Direction::Down,
        Direction::Up,
        Direction::North,
        Direction::South,
        Direction::West,
        Direction::East,
    ];
    !lets_open
        && sides
            .into_iter()
            .all(|side| is_sturdy(registry, above, side))
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, HashMap};

    use mako_protocol::packet::Packet;
    use mako_protocol::v774::entities::serverbound::UseItemOn;
    use serde_json::Value;

    use super::super::placement::{find_target, resolve};
    use super::*;

    type Cells = HashMap<(i32, i32, i32), BlockState>;

    struct Cube(Cells);

    impl PlacementWorld for Cube {
        fn block(&mut self, x: i32, y: i32, z: i32) -> Option<BlockState> {
            let floor = u32::from(y == 3);
            Some(self.0.get(&(x, y, z)).copied().unwrap_or(floor))
        }
    }

    fn trace() -> Value {
        let file = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../mako-difftest/traces/1.21.11-double-chests/chests.json"
        );
        serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap()
    }

    /// `minecraft:chest[facing=north,...]` as its name and properties.
    fn split(state: &str) -> (String, BTreeMap<String, String>) {
        let (name, rest) = state.split_once('[').unwrap_or((state, ""));
        let pairs = rest.trim_end_matches(']').split(',').filter_map(|pair| {
            let (key, value) = pair.split_once('=')?;
            Some((key.to_string(), value.to_string()))
        });
        (name.to_string(), pairs.collect())
    }

    /// A registry with exactly these states, air as 0 and stone as 1.
    fn registry(states: &[String]) -> BlockRegistry {
        let mut blocks: BTreeMap<String, Vec<Value>> = BTreeMap::new();
        let all = ["minecraft:air", "minecraft:stone"].map(String::from);
        for (id, state) in all.iter().chain(states).enumerate() {
            let (name, properties) = split(state);
            let list = blocks.entry(name).or_default();
            list.push(serde_json::json!({
                "id": id, "default": list.is_empty(), "properties": properties
            }));
        }
        let report: BTreeMap<_, _> = blocks
            .into_iter()
            .map(|(name, states)| (name, serde_json::json!({ "states": states })))
            .collect();
        BlockRegistry::from_blocks_report(&serde_json::to_vec(&report).unwrap()).unwrap()
    }

    fn chests() -> BlockRegistry {
        let mut states = Vec::new();
        let wax = ["", "waxed_"].map(|wax| COPPER.map(|name| format!("{wax}{name}")));
        let names = ["chest", "trapped_chest"].map(String::from);
        for name in names.iter().chain(wax.iter().flatten()) {
            for facing in Horizontal::ALL.map(Horizontal::name) {
                for half in ["single", "left", "right"] {
                    states.push(format!(
                        "minecraft:{name}[facing={facing},type={half},waterlogged=false]"
                    ));
                }
            }
        }
        for facing in Horizontal::ALL.map(Horizontal::name) {
            states.push(format!(
                "minecraft:ender_chest[facing={facing},waterlogged=false]"
            ));
        }
        for facing in ["north", "south", "west", "east", "up", "down"] {
            states.push(format!("minecraft:barrel[facing={facing},open=false]"));
        }
        registry(&states)
    }

    fn cells(registry: &BlockRegistry, value: &Value) -> Cells {
        let mut cells = Cells::new();
        for (at, state) in value.as_object().unwrap() {
            let at: Vec<i32> = at.split(' ').map(|v| v.parse().unwrap()).collect();
            let state = registry.state_by_name(state.as_str().unwrap()).unwrap();
            cells.insert((at[0], at[1], at[2]), state);
        }
        cells
    }

    #[test]
    fn chests_join_like_the_real_ones() {
        let registry = chests();
        let trace = trace();
        let placed = trace["placed"].as_array().unwrap();
        assert_eq!(placed.len(), 150);
        for (index, case) in placed.iter().enumerate() {
            let name = format!("{index}, {}", case["scene"]);
            let hex = case["use"].as_str().unwrap();
            let mut payload = vec![UseItemOn::ID as u8];
            payload.extend(
                (0..hex.len())
                    .step_by(2)
                    .map(|at| u8::from_str_radix(&hex[at..at + 2], 16).unwrap()),
            );
            let used = UseItemOn::decode(&payload).unwrap();
            let mut world = Cube(cells(&registry, &case["before"]));
            let mut click = PlacementClick {
                clicked: used.location,
                target: used.location,
                face: used.direction,
                cursor: used.cursor.map(f64::from),
                yaw: case["yaw"].as_f64().unwrap() as f32,
                pitch: case["pitch"].as_f64().unwrap() as f32,
                sneaking: case["sneaking"] == true,
            };
            let held = registry
                .default_state(case["held"].as_str().unwrap())
                .unwrap();
            click.target = find_target(&registry, None, &mut world, held, click)
                .unwrap()
                .at;
            let placement = resolve(&registry, None, &mut world, held, click).unwrap();
            for (at, state) in placement.cells {
                world.0.insert((at.x, at.y, at.z), state);
            }
            assert_eq!(world.0, cells(&registry, &case["after"]), "{name}");
        }
    }

    #[test]
    fn full_blocks_keep_a_chest_shut() {
        let trace = trace();
        let names = |key: &str| -> Vec<String> {
            let list = trace["tops"][key].as_array().unwrap().iter();
            list.map(|name| format!("minecraft:{}", name.as_str().unwrap()))
                .collect()
        };
        for (key, shut) in [("shut", true), ("open", false)] {
            for name in names(key) {
                let registry = registry(std::slice::from_ref(&name));
                let state = registry.default_state(&split(&name).0).unwrap();
                assert_eq!(keeps_shut(&registry, state), shut, "{name}");
            }
        }
    }

    #[test]
    fn half_a_chest_becomes_a_single_one() {
        let registry = chests();
        let half = |facing: Horizontal, half: &str| {
            let name = format!(
                "minecraft:chest[facing={},type={half},waterlogged=false]",
                facing.name()
            );
            registry.state_by_name(&name).unwrap()
        };
        for facing in Horizontal::ALL {
            let right = BlockPos { x: 0, y: 4, z: 0 };
            let left = at(right, facing.left());
            let key = |at: BlockPos| (at.x, at.y, at.z);
            let mut world = Cube(Cells::from([
                (key(right), half(facing, "right")),
                (key(left), half(facing, "left")),
            ]));
            let state = half(facing, "right");
            assert_eq!(partner(&registry, &mut world, right, state), Some(left));
            for side in Horizontal::ALL {
                let (x, z) = side.offset();
                let place = (x, 0, z);
                let mut sides = (0..6).filter_map(Direction::from_id);
                let side = sides.find(|side| side.offset() == place).unwrap();
                let lost = |beside| loses_partner(&registry, state, side, beside);
                let other = half(facing, "left");
                assert!(!lost(other));
                let there = BlockPos { x, y: 4, z };
                assert_eq!(lost(mako_world_v774::AIR), there == left);
                assert_eq!(lost(half(facing, "single")), there == left);
            }
        }
    }
}
