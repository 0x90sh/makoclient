//! What fences, panes and bars reach to, against the real client's answers next to every block state
//! and for every block item placed beside them (`1.21.11-block-place-probe`).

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
const TARGET: BlockPos = BlockPos { x: 0, y: 6, z: 4 };
const NORTH: BlockPos = BlockPos { x: 0, y: 6, z: 3 };

struct Lone {
    air: BlockState,
    north: BlockState,
}

impl PlacementWorld for Lone {
    fn block(&mut self, x: i32, y: i32, z: i32) -> Option<BlockState> {
        Some(if [x, y, z] == [NORTH.x, NORTH.y, NORTH.z] {
            self.north
        } else {
            self.air
        })
    }
}

/// Places `block` beside `north` as the probe did: looking north, onto the side of that block.
fn place(game: &Game, block: &str, north: BlockState) -> Result<Vec<(BlockPos, BlockState)>> {
    let state = |name: &str| game.registry.default_state(&format!("minecraft:{name}"));
    let mut world = Lone {
        air: state("air").ok_or("air")?,
        north,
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

#[test]
fn fences_and_bars_reach_to_the_same_states_as_in_1_21_11() -> Result {
    let game = game()?;
    let mut wrong = Vec::new();
    for kind in ["oak_fence", "nether_brick_fence", "iron_bars"] {
        let mut reached = HashSet::new();
        for range in record(kind, "reaches")?.split(',') {
            let (first, last) = range.split_once('-').unwrap_or((range, range));
            reached.extend(first.parse::<u32>()?..=last.parse::<u32>()?);
        }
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
            let ours = game.registry.property(own, "north") == Some("true");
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
    for kind in ["oak_fence", "nether_brick_fence", "iron_bars"] {
        let joined: HashSet<&str> = record(kind, "reached by")?.split(' ').collect();
        let north = game
            .registry
            .default_state(&format!("minecraft:{kind}"))
            .ok_or("kind")?;
        for (item, block) in &blocks {
            let cells = place(&game, block, north)?;
            let ours = cells.iter().any(|(at, state)| {
                *at == NORTH && game.registry.property(*state, "south") == Some("true")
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
