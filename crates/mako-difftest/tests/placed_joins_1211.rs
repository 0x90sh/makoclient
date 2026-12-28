//! What fences, panes, bars and walls reach to, against the real client's answers next to every block
//! state and for every block item placed beside them, the shape of a wall under every block state, and
//! chests and string beside their own kind
//! (`1.21.11-block-place-probe`, `1.21.11-block-place-mixes`).

use std::collections::{HashMap, HashSet};
use std::error::Error;

use mako_integrated_server::v774::{PlacementClick, PlacementWorld, predict_placement};
use mako_physics_v774::collision::{classify_block, push_block_boxes};
use mako_protocol::v774::play::BlockPos;
use mako_world_v774::BlockState;

mod game_blocks;
use game_blocks::{Game, game};

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

const JOINS: &str = include_str!("../traces/1.21.11-block-place-probe/joins.txt");
const ITEMS: &str = include_str!("../traces/1.21.11-block-place-probe/items.txt");
const SIDES: &str = include_str!("../traces/1.21.11-block-place-probe/sides.txt");
const INSTRUMENTS: &str = include_str!("../traces/1.21.11-block-place-probe/instruments.txt");
const WALLS: &str = include_str!("../traces/1.21.11-block-place-probe/walls.txt");
const CASES: &str = include_str!("../scenarios/1.21.11-block-place-cases/cases.json");
const CASE_ANSWERS: &str = include_str!("../traces/1.21.11-block-place-cases/answers.txt");
const KINDS: [&str; 4] = [
    "oak_fence",
    "nether_brick_fence",
    "iron_bars",
    "cobblestone_wall",
];
const TARGET: BlockPos = BlockPos { x: 0, y: 6, z: 4 };
const NORTH: BlockPos = BlockPos { x: 0, y: 6, z: 3 };
const EAST: BlockPos = BlockPos { x: 1, y: 6, z: 4 };
const SOUTH: BlockPos = BlockPos { x: 0, y: 6, z: 5 };
const WEST: BlockPos = BlockPos { x: -1, y: 6, z: 4 };
const ABOVE: BlockPos = BlockPos { x: 0, y: 7, z: 4 };
const BELOW: BlockPos = BlockPos { x: 0, y: 5, z: 4 };

struct Few<'a> {
    air: BlockState,
    blocks: &'a [(BlockPos, BlockState)],
}

impl PlacementWorld for Few<'_> {
    fn block(&mut self, x: i32, y: i32, z: i32) -> Option<BlockState> {
        let at = BlockPos { x, y, z };
        let found = self.blocks.iter().find(|(cell, _)| *cell == at);
        Some(found.map_or(self.air, |(_, state)| *state))
    }
}

/// Places `block` beside `north` as the probe did: looking north, onto the side of that block.
fn place(game: &Game, block: &str, north: BlockState) -> Result<Vec<(BlockPos, BlockState)>> {
    place_among(game, block, &[(NORTH, north)])
}

fn place_among(
    game: &Game,
    block: &str,
    blocks: &[(BlockPos, BlockState)],
) -> Result<Vec<(BlockPos, BlockState)>> {
    place_turned(game, block, blocks, 3, 180.0, 10.0)
}

fn place_turned(
    game: &Game,
    block: &str,
    blocks: &[(BlockPos, BlockState)],
    face: i32,
    yaw: f32,
    pitch: f32,
) -> Result<Vec<(BlockPos, BlockState)>> {
    let state = |name: &str| game.registry.default_state(&format!("minecraft:{name}"));
    let mut world = Few {
        air: state("air").ok_or("air")?,
        blocks,
    };
    let click = PlacementClick {
        clicked: TARGET,
        target: TARGET,
        face,
        cursor: [0.5; 3],
        yaw,
        pitch,
        sneaking: false,
    };
    let base = state(block).ok_or("block")?;
    Ok(
        predict_placement(&game.registry, None, &mut world, base, click)
            .map(|placement| placement.cells)
            .unwrap_or_default(),
    )
}

fn record(kind: &str, what: &str) -> Result<&'static str> {
    JOINS
        .lines()
        .find_map(|line| {
            let (found, rest) = line.split_once('|')?;
            let (which, list) = rest.split_once('|')?;
            (found == kind && which == what).then_some(list)
        })
        .ok_or_else(|| kind.into())
}

/// The states of a list like `3,7-9`.
fn states(list: &str) -> Result<Vec<BlockState>> {
    let mut found = Vec::new();
    for range in list.split(',') {
        let (first, last) = range.split_once('-').unwrap_or((range, range));
        found.extend(first.parse::<BlockState>()?..=last.parse::<BlockState>()?);
    }
    Ok(found)
}

#[test]
fn fences_and_bars_reach_to_the_same_states_as_in_1_21_11() -> Result {
    let game = game()?;
    let mut wrong = Vec::new();
    for kind in KINDS {
        let reached: HashSet<BlockState> = states(record(kind, "reaches")?)?.into_iter().collect();
        for state in 0..u32::try_from(game.registry.state_count())? {
            // The corner of a lone stair turns straight before the fence looks at it.
            if game
                .registry
                .property(state, "shape")
                .is_some_and(|shape| shape != "straight")
            {
                continue;
            }
            let cells = place(&game, kind, state)?;
            let own = cells.iter().find(|(at, _)| *at == TARGET).ok_or("cell")?.1;
            let ours = matches!(
                game.registry.property(own, "north"),
                Some("true" | "low" | "tall")
            );
            if ours != reached.contains(&state) {
                wrong.push(format!(
                    "{kind} beside {}: ours {ours}",
                    game.registry.state_name(state).unwrap_or_default()
                ));
            }
        }
    }
    assert!(
        wrong.is_empty(),
        "{} wrong, {:?}",
        wrong.len(),
        &wrong[..wrong.len().min(20)]
    );
    Ok(())
}

#[test]
fn fences_and_bars_join_what_is_placed_beside_them_as_in_1_21_11() -> Result {
    let game = game()?;
    let blocks: HashMap<&str, &str> = ITEMS
        .lines()
        .filter_map(|line| {
            let mut fields = line.split('|');
            Some((fields.next()?, fields.next()?))
        })
        .collect();
    let mut wrong = Vec::new();
    for kind in KINDS {
        let joined: HashSet<&str> = record(kind, "reached by")?.split(' ').collect();
        let north = game
            .registry
            .default_state(&format!("minecraft:{kind}"))
            .ok_or("kind")?;
        for (item, block) in &blocks {
            let cells = place(&game, block, north)?;
            let ours = cells.iter().any(|(at, state)| {
                *at == NORTH
                    && matches!(
                        game.registry.property(*state, "south"),
                        Some("true" | "low" | "tall")
                    )
            });
            if ours != joined.contains(item) {
                wrong.push(format!("{item} beside {kind}: ours {ours}"));
            }
        }
    }
    assert!(
        wrong.is_empty(),
        "{} wrong, {:?}",
        wrong.len(),
        &wrong[..wrong.len().min(20)]
    );
    Ok(())
}

/// Each line `above|sides|posts|states`: the sides that are tall under these states, and for every
/// mix of stone around the wall (north 1, east 2, south 4, west 8) whether it has a post.
#[test]
fn a_wall_under_every_state_has_the_shape_of_1_21_11() -> Result {
    let game = game()?;
    let stone = game
        .registry
        .default_state("minecraft:stone")
        .ok_or("stone")?;
    let (mut wrong, mut seen) = (Vec::new(), 0);
    for line in WALLS.lines().filter_map(|line| line.strip_prefix("above|")) {
        let fields: Vec<&str> = line.split('|').collect();
        let [tall, posts, list] = fields[..] else {
            return Err(line.into());
        };
        for above in states(list)? {
            for (mix, post) in posts.chars().enumerate() {
                let sides = [
                    (NORTH, "north", 'n'),
                    (EAST, "east", 'e'),
                    (SOUTH, "south", 's'),
                    (WEST, "west", 'w'),
                ];
                let mut blocks = vec![(ABOVE, above)];
                let mut real = vec![("up", if post == 'U' { "true" } else { "false" })];
                for (index, (at, key, letter)) in sides.into_iter().enumerate() {
                    let joined = mix & (1 << index) != 0;
                    if joined {
                        blocks.push((at, stone));
                    }
                    real.push((
                        key,
                        match (joined, tall.contains(letter)) {
                            (false, _) => "none",
                            (true, false) => "low",
                            (true, true) => "tall",
                        },
                    ));
                }
                let cells = place_among(&game, "cobblestone_wall", &blocks)?;
                let own = cells.iter().find(|(at, _)| *at == TARGET).ok_or("cell")?.1;
                seen += 1;
                if real
                    .iter()
                    .any(|(key, value)| game.registry.property(own, key) != Some(value))
                {
                    wrong.push(format!(
                        "under {}: ours {}, real {real:?}",
                        game.registry.state_name(above).unwrap_or_default(),
                        game.registry.state_name(own).unwrap_or_default()
                    ));
                }
            }
        }
    }
    assert_eq!(seen, game.registry.state_count() * 16);
    let above: HashSet<&str> = wrong
        .iter()
        .filter_map(|line| line.split(['[', ':']).nth(1))
        .collect();
    assert!(
        wrong.is_empty(),
        "{} wrong under {above:?}, {:?}",
        wrong.len(),
        &wrong[..wrong.len().min(20)]
    );
    Ok(())
}

/// Each line `changes|wall|under stone|beside stone`: what a wall turns to when stone is placed on
/// it or on its south side.
#[test]
fn a_wall_changes_with_the_stone_placed_at_it_as_in_1_21_11() -> Result {
    let game = game()?;
    let mut wrong = Vec::new();
    for line in WALLS
        .lines()
        .filter_map(|line| line.strip_prefix("changes|"))
    {
        let fields: Vec<BlockState> = line
            .split('|')
            .map(str::parse)
            .collect::<std::result::Result<_, _>>()?;
        let [before, under, beside] = fields[..] else {
            return Err(line.into());
        };
        for (at, real) in [(BELOW, under), (NORTH, beside)] {
            let cells = place_among(&game, "stone", &[(at, before)])?;
            let ours = cells
                .iter()
                .find(|(cell, _)| *cell == at)
                .map_or(before, |(_, state)| *state);
            if ours != real {
                wrong.push(format!(
                    "{at:?}: ours {}, real {}",
                    game.registry.state_name(ours).unwrap_or_default(),
                    game.registry.state_name(real).unwrap_or_default()
                ));
            }
        }
    }
    assert!(
        wrong.is_empty(),
        "{} wrong, {:?}",
        wrong.len(),
        &wrong[..wrong.len().min(20)]
    );
    Ok(())
}

/// Each line `block|clicks|answers`: a click is the side of the other block, the way the player
/// looks, the clicked face and sneak; an answer is the state placed, how far the state of the other
/// block moves, and the other blocks it holds for. Halves of chests are left out: without their
/// other half, as the probe set them, they never stand in a world.
#[test]
fn chests_and_string_join_their_own_kind_as_in_1_21_11() -> Result {
    let game = game()?;
    let mut wrong = Vec::new();
    let air = game.registry.default_state("minecraft:air").ok_or("air")?;
    for line in SIDES.lines() {
        let fields: Vec<&str> = line.split('|').collect();
        let [block, clicks, answers] = fields[..] else {
            return Err(line.into());
        };
        let base = game
            .registry
            .default_state(&format!("minecraft:{block}"))
            .ok_or("block")?;
        for click in clicks.split(',') {
            let fields: Vec<&str> = click.split(' ').collect();
            let [side, turn, face, sneak] = fields[..] else {
                return Err(click.into());
            };
            let at = match side {
                "north" => NORTH,
                "east" => EAST,
                "south" => SOUTH,
                _ => WEST,
            };
            let faces = ["down", "up", "north", "south", "west", "east"];
            let face = faces.iter().position(|name| *name == face).ok_or("face")?;
            let place = PlacementClick {
                clicked: TARGET,
                target: TARGET,
                face: i32::try_from(face)?,
                cursor: [0.5; 3],
                yaw: turn.parse::<f32>()? + 5.0,
                pitch: 40.0,
                sneaking: sneak == "1",
            };
            for answer in answers.split(';') {
                let fields: Vec<&str> = answer.split(' ').collect();
                let [placed, moved, others] = fields[..] else {
                    return Err(answer.into());
                };
                let (placed, moved) = (placed.parse::<BlockState>()?, moved.parse::<i64>()?);
                for other in states(others)? {
                    let blocks = [(at, other)];
                    let mut world = Few {
                        air,
                        blocks: &blocks,
                    };
                    let cells = predict_placement(&game.registry, None, &mut world, base, place)
                        .map(|placement| placement.cells)
                        .unwrap_or_default();
                    let now = |cell: BlockPos, before: BlockState| {
                        cells
                            .iter()
                            .find(|(found, _)| *found == cell)
                            .map_or(before, |(_, state)| *state)
                    };
                    let real = BlockState::try_from(i64::from(other) + moved)?;
                    if now(TARGET, air) != placed || now(at, other) != real {
                        wrong.push(format!(
                            "{block} {click} beside {}: ours {:?} and {:?}, real {:?} and {:?}",
                            game.registry.state_name(other).unwrap_or_default(),
                            game.registry.state_name(now(TARGET, air)),
                            game.registry.state_name(now(at, other)),
                            game.registry.state_name(placed),
                            game.registry.state_name(real),
                        ));
                    }
                }
            }
        }
    }
    assert!(
        wrong.is_empty(),
        "{} wrong, {:?}",
        wrong.len(),
        &wrong[..wrong.len().min(20)]
    );
    Ok(())
}

/// The recorded answers for all three kinds of grass: white with snow of any height, a block of it
/// or powder snow above, and green with every other state.
#[test]
fn grass_is_white_under_snow_at_once_as_in_1_21_11() -> Result {
    let game = game()?;
    let state = |name: &str| game.registry.state_by_name(&format!("minecraft:{name}"));
    for grass in ["grass_block", "podzol", "mycelium"] {
        for above in 0..u32::try_from(game.registry.state_count())? {
            let white = matches!(
                game.registry.short_name(above),
                Some("snow" | "snow_block" | "powder_snow")
            );
            let cells = place_among(&game, grass, &[(ABOVE, above)])?;
            let real = state(&format!("{grass}[snowy={white}]"));
            assert_eq!(cells.first().map(|cell| cell.1), real, "{grass}, {above}");
        }
        for (placed, white) in [
            ("stone", false),
            ("oak_fence", false),
            ("snow", true),
            ("snow_block", true),
            ("powder_snow", true),
        ] {
            for before in [true, false] {
                let below = state(&format!("{grass}[snowy={before}]")).ok_or("grass")?;
                let cells = place_among(&game, placed, &[(BELOW, below)])?;
                let ours = cells
                    .iter()
                    .find(|(cell, _)| *cell == BELOW)
                    .map_or(below, |(_, state)| *state);
                let real = state(&format!("{grass}[snowy={white}]"));
                assert_eq!(Some(ours), real, "{placed} on {grass}, white {before}");
            }
        }
    }
    Ok(())
}

/// Each line `where|instrument|what`: a note block placed on or under the listed states, one that
/// stands there already (whatever it played) when stone is placed below or above it, and one when the
/// listed items are placed there. Stone beside it changes nothing.
#[test]
fn a_note_block_takes_its_instrument_at_once_as_in_1_21_11() -> Result {
    let game = game()?;
    let blocks: HashMap<&str, &str> = ITEMS
        .lines()
        .filter_map(|line| {
            let mut fields = line.split('|');
            Some((fields.next()?, fields.next()?))
        })
        .collect();
    let registry = &game.registry;
    let harp = registry
        .state_by_name("minecraft:note_block[instrument=harp,note=0,powered=false]")
        .ok_or("note block")?;
    let all: Vec<BlockState> = (0..u32::try_from(registry.state_count())?)
        .filter(|state| registry.short_name(*state) == Some("note_block"))
        .collect();
    let air = registry.default_state("minecraft:air").ok_or("air")?;
    let after = |block: &str, at: BlockPos, before: BlockState, face: i32| -> Result<_> {
        let blocks = [(at, before)];
        let mut world = Few {
            air,
            blocks: &blocks,
        };
        let click = PlacementClick {
            clicked: at,
            target: TARGET,
            face,
            cursor: [0.5; 3],
            yaw: 0.0,
            pitch: if face == 1 { 60.0 } else { -60.0 },
            sneaking: false,
        };
        let base = registry
            .default_state(&format!("minecraft:{block}"))
            .ok_or_else(|| block.to_owned())?;
        let cells = predict_placement(registry, None, &mut world, base, click)
            .map(|placement| placement.cells)
            .unwrap_or_default();
        let now = |cell: BlockPos| cells.iter().find(|(found, _)| *found == cell);
        Ok((
            now(TARGET).map_or(air, |(_, state)| *state),
            now(at).map_or(before, |(_, state)| *state),
        ))
    };
    let (mut wrong, mut seen) = (Vec::new(), 0);
    let mut check = |ours: BlockState, before: BlockState, real: &str, what: String| {
        seen += 1;
        let expected = registry.with_property(before, "instrument", real);
        if Some(ours) != expected {
            let ours = registry.state_name(ours).unwrap_or_default();
            wrong.push(format!("{what}: ours {ours}, real {real}"));
        }
    };
    for line in INSTRUMENTS.lines() {
        let fields: Vec<&str> = line.split('|').collect();
        let [place, real, list] = fields[..] else {
            return Err(line.into());
        };
        let (at, face) = match place {
            "on" | "stone above" | "item above" => (BELOW, 1),
            _ => (ABOVE, 0),
        };
        match place {
            "on" | "under" => {
                for other in states(list)? {
                    let (own, _) = after("note_block", at, other, face)?;
                    check(own, harp, real, format!("{place} {other}"));
                }
            }
            "stone above" | "stone below" => {
                for before in &all {
                    let (_, now) = after("stone", at, *before, face)?;
                    check(now, *before, real, format!("{place} {before}"));
                }
            }
            _ => {
                for item in list.split(' ') {
                    let block = blocks.get(item).copied().unwrap_or(item);
                    let (_, now) = after(block, at, harp, face)?;
                    check(now, harp, real, format!("{place} {item}"));
                }
            }
        }
    }
    for before in all {
        let cells = place(&game, "stone", before)?;
        let now = cells.iter().find(|(at, _)| *at == NORTH);
        assert!(now.is_none_or(|(_, state)| *state == before));
    }
    assert_eq!(seen, 2 * registry.state_count() + 2 * 1150 + 813 + 933);
    assert!(
        wrong.is_empty(),
        "{} wrong, {:?}",
        wrong.len(),
        &wrong[..wrong.len().min(20)]
    );
    Ok(())
}

/// Single placings where the rules for walls, carpets, chests, power, note blocks and dripstones
/// meet, up to two blocks away (`1.21.11-block-place-cases`).
#[test]
fn what_is_placed_among_several_blocks_is_as_in_1_21_11() -> Result {
    let game = game()?;
    let registry = &game.registry;
    let named = |text: &str| registry.state_by_name(&format!("minecraft:{text}"));
    let scene: serde_json::Value = serde_json::from_str(CASES)?;
    let cases = scene["block_place_cases"].as_array().ok_or("cases")?;
    let answers: Vec<&str> = CASE_ANSWERS.lines().collect();
    assert_eq!(cases.len(), answers.len());
    let mut wrong = Vec::new();
    for (index, (case, answer)) in cases.iter().zip(answers).enumerate() {
        let mut blocks = Vec::new();
        for (cell, state) in case["blocks"].as_object().ok_or("blocks")? {
            let text = state.as_str().ok_or("state")?;
            blocks.push((case_cell(cell)?, named(text).ok_or(text)?));
        }
        let item = case["item"].as_str().ok_or("item")?;
        let block = if item == "string" { "tripwire" } else { item };
        let yaw = case["yaw"].as_f64().ok_or("yaw")? as f32;
        let ours = place_turned(&game, block, &blocks, 1, yaw, 20.0)?;
        let mut ours: Vec<String> = ours
            .iter()
            .filter(|cell| !blocks.contains(cell))
            .map(|(at, state)| {
                let at = [at.x - TARGET.x, at.y - TARGET.y, at.z - TARGET.z];
                let name = registry.state_name(*state).unwrap_or_default();
                let name = name.trim_start_matches("minecraft:");
                format!("{} {} {} {name}", at[0], at[1], at[2])
            })
            .collect();
        let mut real: Vec<&str> = answer.split('|').skip(1).collect();
        ours.sort();
        real.sort_unstable();
        if ours != real {
            wrong.push(format!(
                "case {index}, {case}:\nours {ours:?}\nreal {real:?}"
            ));
        }
    }
    assert!(
        wrong.is_empty(),
        "{} wrong\n{}",
        wrong.len(),
        wrong.join("\n")
    );
    Ok(())
}

fn case_cell(cell: &str) -> Result<BlockPos> {
    let mut at = cell.split(' ').map(str::parse::<i32>);
    let mut next = || at.next().ok_or("cell");
    let (x, y, z) = (next()??, next()??, next()??);
    Ok(BlockPos {
        x: TARGET.x + x,
        y: TARGET.y + y,
        z: TARGET.z + z,
    })
}

/// Blocks of which the real client says that no state has anything to stand on at the top of its cell
/// (`ground.txt`, without the bit 2) are not solid up to there in ours either.
#[test]
fn nothing_is_a_whole_cube_that_has_no_top_in_1_21_11() -> Result {
    const GROUND: &str = include_str!("../../mako-physics-v774/data/ground.txt");
    let game = game()?;
    let open: HashSet<&str> = GROUND
        .lines()
        .filter_map(|line| line.split_once("||"))
        .filter(|(_, kinds)| kinds.parse::<u32>().is_ok_and(|kinds| kinds & 2 == 0))
        .map(|(name, _)| name)
        .collect();
    let (mut wrong, mut boxes) = (HashSet::new(), Vec::new());
    for state in 0..game.registry.state_count() as BlockState {
        let Some(name) = game.registry.short_name(state) else {
            continue;
        };
        boxes.clear();
        push_block_boxes(classify_block(&game.registry, state), 0, 0, 0, &mut boxes);
        // A moving piston has the box of the block it carries.
        if name != "moving_piston" && open.contains(name) && boxes.iter().any(|b| b.max_y == 1.0) {
            wrong.insert(name);
        }
    }
    assert!(open.contains("pitcher_plant") && open.len() > 100);
    assert!(wrong.is_empty(), "{wrong:?}");
    Ok(())
}
