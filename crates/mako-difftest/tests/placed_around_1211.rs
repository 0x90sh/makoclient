//! What a placed block takes from the blocks around it and what it changes in them, against the real
//! client's answers next to every block state (`1.21.11-block-place-around`).

use std::collections::{BTreeMap, HashMap};
use std::error::Error;

use mako_integrated_server::v774::{PlacementClick, PlacementWorld, predict_placement};
use mako_protocol::v774::play::BlockPos;
use mako_world_v774::BlockState;

mod game_blocks;
use game_blocks::{Game, game};

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

const ANSWERS: &str = include_str!("../traces/1.21.11-block-place-around/answers.txt");
const TARGET: [i32; 3] = [0, 6, 4];
const FLOOR: i32 = 3;
/// The cells the answers name, in their order.
const CELLS: [(&str, &str, [i32; 3]); 7] = [
    ("t", "", [0, 0, 0]),
    ("d", "down", [0, -1, 0]),
    ("u", "up", [0, 1, 0]),
    ("n", "north", [0, 0, -1]),
    ("s", "south", [0, 0, 1]),
    ("w", "west", [-1, 0, 0]),
    ("e", "east", [1, 0, 0]),
];
/// Blocks whose change as a neighbour the record holds.
const HANDLED: [&str; 7] = [
    "tripwire",
    "pale_moss_carpet",
    "note_block",
    "grass_block",
    "podzol",
    "mycelium",
    "cobblestone_wall",
];

fn handled(name: &str) -> bool {
    HANDLED.contains(&name) || name.ends_with("_wall") || name.ends_with("chest")
}

struct Scene {
    blocks: HashMap<[i32; 3], BlockState>,
    air: BlockState,
    stone: BlockState,
}

impl PlacementWorld for Scene {
    fn block(&mut self, x: i32, y: i32, z: i32) -> Option<BlockState> {
        let empty = if y == FLOOR { self.stone } else { self.air };
        Some(self.blocks.get(&[x, y, z]).copied().unwrap_or(empty))
    }
}

fn offset(side: &str) -> Result<[i32; 3]> {
    CELLS
        .iter()
        .find(|(_, name, _)| *name == side)
        .map(|(_, _, offset)| *offset)
        .ok_or_else(|| side.into())
}

fn at(offsets: &[[i32; 3]]) -> [i32; 3] {
    std::array::from_fn(|i| TARGET[i] + offsets.iter().map(|o| o[i]).sum::<i32>())
}

fn state(game: &Game, name: &str) -> Result<BlockState> {
    let registry = &game.registry;
    if name.contains('[') {
        registry.state_by_name(&format!("minecraft:{name}"))
    } else {
        registry.default_state(&format!("minecraft:{name}"))
    }
    .ok_or_else(|| name.into())
}

/// One sweep: what is placed, how, what stands there and which cell takes every state.
struct Setup {
    block: String,
    click: PlacementClick,
    around: Vec<([i32; 3], BlockState)>,
    vary: [i32; 3],
}

fn setup(game: &Game, name: &str) -> Result<Setup> {
    let stone = state(game, "stone")?;
    let [x, y, z] = TARGET;
    let target = BlockPos { x, y, z };
    let mut click = PlacementClick {
        clicked: target,
        target,
        face: 1,
        cursor: [0.5; 3],
        yaw: 0.0,
        pitch: 20.0,
        sneaking: false,
    };
    let floor = (at(&[offset("down")?]), stone);
    let mut around = Vec::new();
    let (block, vary) = if let Some(arms) = name.strip_prefix("wall_under_") {
        around.push(floor);
        for arm in arms.chars() {
            let side = match arm {
                'n' => "north",
                's' => "south",
                'e' => "east",
                _ => "west",
            };
            around.push((at(&[offset(side)?]), stone));
        }
        ("cobblestone_wall", at(&[offset("up")?]))
    } else if name == "wall_north" {
        around.push(floor);
        ("cobblestone_wall", at(&[offset("north")?]))
    } else if let Some(rest) = name.strip_prefix("chest_") {
        let side = rest.strip_suffix("_sneak").unwrap_or(rest);
        click.sneaking = rest.ends_with("_sneak");
        click.yaw = 180.0;
        click.face = match side {
            "north" => 3,
            "south" => 2,
            "west" => 5,
            _ => 4,
        };
        ("chest", at(&[offset(side)?]))
    } else if let Some(side) = name.strip_prefix("note_block_") {
        if side == "above" {
            around.push(floor);
        }
        let side = if side == "above" { "up" } else { "down" };
        ("note_block", at(&[offset(side)?]))
    } else if name == "grass_block_above" {
        around.push(floor);
        ("grass_block", at(&[offset("up")?]))
    } else if name == "lamp_conductor" {
        let over = at(&[offset("north")?, offset("up")?]);
        let lever = state(game, "lever[face=floor,facing=north,powered=true]")?;
        around.push((over, lever));
        ("redstone_lamp", at(&[offset("north")?]))
    } else if let Some(sides) = name.strip_prefix("lamp_through_") {
        let (side, beyond) = sides.split_once('_').ok_or("sides")?;
        around.push((at(&[offset(side)?]), stone));
        ("redstone_lamp", at(&[offset(side)?, offset(beyond)?]))
    } else if let Some(side) = name.strip_prefix("lamp_") {
        ("redstone_lamp", at(&[offset(side)?]))
    } else if let Some(block) = name.strip_prefix("powered_") {
        around.push(floor);
        (block, at(&[offset("north")?]))
    } else {
        let (block, side) = name.rsplit_once('_').ok_or("sweep")?;
        around.push(floor);
        let block = if block == "string" { "tripwire" } else { block };
        (block, at(&[offset(side)?]))
    };
    Ok(Setup {
        block: block.to_string(),
        click,
        around,
        vary,
    })
}

/// The answer in the words of the record, with the changes the record holds.
fn describe(
    game: &Game,
    block: &str,
    scene: &mut Scene,
    changes: &[(BlockPos, BlockState)],
) -> Result<String> {
    let mut out = String::from("S");
    for (letter, _, offset) in CELLS {
        let cell = at(&[offset]);
        let Some(&(_, new)) = changes
            .iter()
            .find(|(pos, _)| [pos.x, pos.y, pos.z] == cell)
        else {
            continue;
        };
        let old = scene.block(cell[0], cell[1], cell[2]).ok_or("cell")?;
        let was = game.registry.short_name(old).unwrap_or("?");
        if old == new || letter != "t" && !handled(was) {
            continue;
        }
        let name = game.registry.short_name(new).unwrap_or("?");
        out.push_str(&format!(" {letter}:"));
        if was != name {
            out.push_str(if name == block { "*" } else { name });
        }
        let text = game.registry.state_name(new).unwrap_or_default();
        if let Some(from) = text.find('[') {
            out.push_str(&text[from..]);
        }
    }
    Ok(out)
}

fn expand(codes: &[&str], common: &str, rest: &str, count: usize) -> Result<Vec<String>> {
    let answer = |number: &str| -> Result<String> {
        Ok((*codes.get(number.parse::<usize>()?).ok_or("answer")?).to_string())
    };
    let mut out = vec![answer(common)?; count];
    for part in rest.split(';').filter(|part| !part.is_empty()) {
        let (number, ranges) = part.split_once(' ').ok_or("part")?;
        let text = answer(number)?;
        for range in ranges.split(',') {
            let (first, last) = range.split_once('-').unwrap_or((range, range));
            for slot in &mut out[first.parse()?..=last.parse()?] {
                slot.clone_from(&text);
            }
        }
    }
    Ok(out)
}

fn predicted(
    game: &Game,
    base: BlockState,
    scene: &mut Scene,
    click: PlacementClick,
) -> Vec<(BlockPos, BlockState)> {
    predict_placement(&game.registry, None, scene, base, click)
        .map(|placement| placement.cells)
        .unwrap_or_default()
}

#[test]
fn placed_blocks_and_their_neighbours_are_as_in_1_21_11() -> Result {
    let game = game()?;
    let codes: Vec<&str> = ANSWERS
        .lines()
        .filter_map(|line| line.strip_prefix('='))
        .collect();
    let states = u32::try_from(game.registry.state_count())?;
    let empty = Scene {
        blocks: HashMap::new(),
        air: state(&game, "air")?,
        stone: state(&game, "stone")?,
    };
    let mut wrong: BTreeMap<String, (usize, String)> = BTreeMap::new();
    let mut items: Vec<(&str, &str)> = Vec::new();
    let mut checked = 0usize;
    for line in ANSWERS.lines().filter(|line| !line.starts_with('=')) {
        if let Some(list) = line.strip_prefix("items|") {
            items = list.split(';').filter_map(|i| i.split_once(' ')).collect();
            continue;
        }
        let mut fields = line.split('|');
        let (kind, name, common, rest) = (
            fields.next().ok_or("kind")?,
            fields.next().ok_or("name")?,
            fields.next().ok_or("common")?,
            fields.next().ok_or("rest")?,
        );
        let mut note = |what: String| {
            let entry = wrong.entry(name.to_string()).or_insert((0, what));
            entry.0 += 1;
        };
        let mut scene = Scene {
            blocks: HashMap::new(),
            ..empty
        };
        if kind == "sweep" {
            let setup = setup(&game, name)?;
            scene.blocks.extend(setup.around.iter().copied());
            let base = state(&game, &setup.block)?;
            let expected = expand(&codes, common, rest, states as usize)?;
            for (other, theirs) in (0..states).zip(&expected) {
                let mut stands = other;
                // A corner with no stairs around it straightens on the real client as soon as a
                // block is placed beside it, and walls and carpets take the straight one.
                if matches!(
                    setup.block.as_str(),
                    "cobblestone_wall" | "pale_moss_carpet"
                ) && game
                    .registry
                    .short_name(other)
                    .is_some_and(|n| n.ends_with("_stairs"))
                {
                    stands = game
                        .registry
                        .with_property(other, "shape", "straight")
                        .unwrap_or(other);
                }
                scene.blocks.insert(setup.vary, stands);
                let cells = predicted(&game, base, &mut scene, setup.click);
                let ours = describe(&game, &setup.block, &mut scene, &cells)?;
                if ours != *theirs {
                    let next = game.registry.state_name(other).unwrap_or_default();
                    note(format!("beside {next}: ours {ours} vs real {theirs}"));
                }
                checked += 1;
            }
        } else {
            let (letter, block) = match name {
                "wall_beside" => ("north", "cobblestone_wall"),
                "wall_under" => ("down", "cobblestone_wall"),
                "tripwire_beside" => ("north", "tripwire"),
                "pale_moss_carpet_beside" => ("north", "pale_moss_carpet"),
                "note_block_under" => ("down", "note_block"),
                other => ("down", other.strip_suffix("_under").ok_or("kept")?),
            };
            let held = at(&[offset(letter)?]);
            scene.blocks.insert(held, state(&game, block)?);
            let click = setup(&game, "wall_north")?.click;
            let expected = expand(&codes, common, rest, items.len())?;
            for (&(item, placed), theirs) in items.iter().zip(&expected) {
                // Placed by the item use after the click, or by the client itself.
                if matches!(item, "lily_pad" | "frogspawn" | "redstone") || !theirs.starts_with('S')
                {
                    continue;
                }
                let cells = predicted(&game, state(&game, placed)?, &mut scene, click);
                let changed: Vec<_> = cells
                    .into_iter()
                    .filter(|(pos, _)| [pos.x, pos.y, pos.z] == held)
                    .collect();
                let ours = describe(&game, placed, &mut scene, &changed)?;
                let theirs: String = theirs
                    .split(' ')
                    .filter(|part| !part.starts_with("t:"))
                    .collect::<Vec<_>>()
                    .join(" ");
                if ours != theirs {
                    note(format!("{item}: ours {ours} vs real {theirs}"));
                }
                checked += 1;
            }
        }
    }
    let report: Vec<String> = wrong
        .iter()
        .map(|(what, (count, first))| format!("{what}: {count} wrong, {first}"))
        .collect();
    assert!(report.is_empty(), "{}", report.join("\n"));
    assert!(checked > 1_500_000, "{checked}");
    Ok(())
}
