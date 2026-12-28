//! What fences, panes, bars and walls reach to, against the real client's answers next to every block
//! state and for every block item placed beside them, and the shape of a wall under every block state
//! (`1.21.11-block-place-probe`, `1.21.11-block-place-mixes`).

use std::collections::{HashMap, HashSet};
use std::error::Error;

use mako_integrated_server::v774::{PlacementClick, PlacementWorld, predict_placement};
use mako_protocol::v774::play::BlockPos;
use mako_world_v774::BlockState;

mod game_blocks;
use game_blocks::{Game, game};

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

const JOINS: &str = include_str!("../traces/1.21.11-block-place-probe/joins.txt");
const ITEMS: &str = include_str!("../traces/1.21.11-block-place-probe/items.txt");
const WALLS: &str = include_str!("../traces/1.21.11-block-place-probe/walls.txt");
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
    let state = |name: &str| game.registry.default_state(&format!("minecraft:{name}"));
    let mut world = Few {
        air: state("air").ok_or("air")?,
        blocks,
    };
    let click = PlacementClick {
        clicked: TARGET,
        target: TARGET,
        face: 3,
        cursor: [0.5; 3],
        yaw: 180.0,
        pitch: 10.0,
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
    assert!(
        wrong.is_empty(),
        "{} wrong, {:?}",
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
