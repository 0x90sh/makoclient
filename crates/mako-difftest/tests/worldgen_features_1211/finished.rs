//! The game asks for finished chunks one by one, in any order.

use mako_integrated_server::v774::worldgen::decorate::finish::turn;
use mako_integrated_server::v774::worldgen::decorate::level::RegionChunk;

use super::order::decorated_chunks;
use super::{Chunk, Golden, World, misses, report_same};

/// How far the blocks of a chunk depend on other chunks.
const REACH: i32 = 7;

/// Chunks that are finished in any order, and with almost nothing kept in between, are the same
/// as when all chunks are decorated one after the other by their turn.
pub fn any_order_gives_the_same(world: &World, golden: &Golden, changed: usize) {
    let mut turns = decorated_chunks(world);
    turns.sort_by_key(|&at| turn(at));
    let in_turn = world.decorate(&turns);
    let others = misses(world, golden, &in_turn).len();
    report_same("our own order", golden, others, changed);
    let terrain = |at: Chunk| {
        let (states, biomes) = world.base(at);
        RegionChunk {
            states: states.clone(),
            biomes: biomes.clone(),
        }
    };
    let mut inner: Vec<Chunk> = (0..world.side.0 * world.side.1)
        .map(|i| (i % world.side.0, i / world.side.0))
        .filter(|at| {
            (REACH..world.side.0 - REACH).contains(&at.0)
                && (REACH..world.side.1 - REACH).contains(&at.1)
        })
        .map(|(x, z)| (world.low.0 + x, world.low.1 + z))
        .collect();
    assert!(!inner.is_empty(), "the area is too small");
    let check = |at: Chunk| {
        let ours = world.finisher.finish(&terrain, at);
        assert!(in_turn.chunk(at.0, at.1) == Some(&ours[..]), "{at:?}");
    };
    inner.iter().for_each(|&at| check(at));
    world.finisher.forget_far(&|_| false);
    inner.sort_by_key(|at| (at.0.wrapping_mul(7919) ^ at.1.wrapping_mul(104_729)) % 101);
    inner.iter().for_each(|&at| check(at));
    world.finisher.forget_far(&|_| false);
    check(inner[0]);
}
