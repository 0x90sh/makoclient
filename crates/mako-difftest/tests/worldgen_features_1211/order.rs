//! Finds the order in which the real server decorated the chunks of a recorded area. It depends on
//! the threads of the server and is another one each time.

use std::collections::{HashMap, HashSet};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use mako_integrated_server::v774::worldgen::decorate::blocks::State;

use super::{Chunk, Golden, Miss, World, flowed, misses};

/// Every chunk whose own neighbours are all in the world.
pub fn decorated_chunks(world: &World) -> Vec<Chunk> {
    (world.low.1 + 1..world.low.1 + world.side.1 - 1)
        .flat_map(|z| (world.low.0 + 1..world.low.0 + world.side.0 - 1).map(move |x| (x, z)))
        .collect()
}

struct Before {
    first: Chunk,
    then: Chunk,
    votes: u32,
    against: u32,
    touched_by_others: bool,
}

/// For every block of the golden chunks, which of the nine chunks around it change it when they
/// are decorated alone.
fn writers(world: &World, index: &HashMap<Chunk, usize>, decorated: &[Chunk]) -> Vec<Vec<u16>> {
    let column = world.bounds.1 as usize * 256;
    let mut found = vec![vec![0u16; column]; index.len()];
    for &(cx, cz) in decorated {
        let alone = world.decorate_part((cx - 1, cz - 1), (3, 3), &[(cx, cz)]);
        for z in cz - 1..=cz + 1 {
            for x in cx - 1..=cx + 1 {
                let Some(&i) = index.get(&(x, z)) else {
                    continue;
                };
                let bit = writer_bit((x, z), (cx, cz));
                let after = alone.chunk(x, z).expect("chunk");
                for ((cell, after), before) in
                    found[i].iter_mut().zip(after).zip(&world.base((x, z)).0)
                {
                    if after != before {
                        *cell |= bit;
                    }
                }
            }
        }
    }
    found
}

fn writer_bit(at: Chunk, writer: Chunk) -> u16 {
    let (dx, dz) = (writer.0 - at.0 + 1, writer.1 - at.1 + 1);
    if (0..3).contains(&dx) && (0..3).contains(&dz) {
        1 << (dz * 3 + dx)
    } else {
        0
    }
}

/// Which of two chunks the real server decorated first, for every pair that can touch the same
/// blocks: both orders are played on the bare terrain and compared with its blocks. Blocks that
/// a third chunk changes as well count only when there are no others.
fn who_came_first(world: &World, golden: &Golden) -> Vec<Before> {
    let index: HashMap<Chunk, usize> = golden
        .chunks
        .iter()
        .enumerate()
        .map(|(i, &at)| (at, i))
        .collect();
    let wanted: Vec<Option<State>> = golden
        .palette
        .iter()
        .map(|entry| world.blocks.find(entry))
        .collect();
    let column = world.bounds.1 as usize * 256;
    let decorated = decorated_chunks(world);
    let inside: HashSet<Chunk> = decorated.iter().copied().collect();
    let writers = writers(world, &index, &decorated);
    let mut pairs = Vec::new();
    for &a in &decorated {
        for dz in 0..=2 {
            for dx in -2..=2 {
                let b = (a.0 + dx, a.1 + dz);
                if (dz > 0 || dx > 0) && inside.contains(&b) {
                    pairs.push((a, b));
                }
            }
        }
    }
    let next = AtomicUsize::new(0);
    let found = Mutex::new(Vec::new());
    std::thread::scope(|scope| {
        for _ in 0..std::thread::available_parallelism().map_or(1, usize::from) {
            scope.spawn(|| {
                while let Some(&(a, b)) = pairs.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let low = (a.0.min(b.0) - 1, a.1.min(b.1) - 1);
                    let side = (a.0.max(b.0) + 2 - low.0, a.1.max(b.1) + 2 - low.1);
                    let ab = world.decorate_part(low, side, &[a, b]);
                    let ba = world.decorate_part(low, side, &[b, a]);
                    let mut votes = [[0u32; 2]; 2];
                    for z in low.1..low.1 + side.1 {
                        for x in low.0..low.0 + side.0 {
                            let Some(&i) = index.get(&(x, z)) else {
                                continue;
                            };
                            let theirs = &golden.blocks[i * column..(i + 1) * column];
                            let (ab, ba) = (ab.chunk(x, z), ba.chunk(x, z));
                            let (ab, ba) = (ab.expect("chunk"), ba.expect("chunk"));
                            let own = writer_bit((x, z), a) | writer_bit((x, z), b);
                            for k in 0..column {
                                if ab[k] != ba[k] {
                                    let want = wanted[usize::from(theirs[k])];
                                    let votes = &mut votes[usize::from(writers[i][k] & !own != 0)];
                                    votes[0] += u32::from(want == Some(ab[k]));
                                    votes[1] += u32::from(want == Some(ba[k]));
                                }
                            }
                        }
                    }
                    let touched_by_others = votes[0][0] == votes[0][1];
                    let votes = votes[usize::from(touched_by_others)];
                    let (first, then, votes, against) = if votes[0] >= votes[1] {
                        (a, b, votes[0], votes[1])
                    } else {
                        (b, a, votes[1], votes[0])
                    };
                    if votes > against {
                        found.lock().expect("pairs").push(Before {
                            first,
                            then,
                            votes,
                            against,
                            touched_by_others,
                        });
                    }
                }
            });
        }
    });
    let mut found = found.into_inner().expect("pairs");
    found.sort_by_key(|p| {
        (
            p.touched_by_others,
            p.against,
            std::cmp::Reverse(p.votes),
            p.first,
            p.then,
        )
    });
    found
}

fn reaches(after: &Links, from: Chunk, to: Chunk) -> bool {
    let mut open = vec![from];
    let mut seen = HashSet::new();
    while let Some(at) = open.pop() {
        if at == to {
            return true;
        }
        if seen.insert(at) {
            open.extend(after.get(&at).into_iter().flatten());
        }
    }
    false
}

/// The chunks in an order that keeps as many of the pairs as possible, the surest ones first,
/// and the pairs it keeps.
fn order_of(world: &World, pairs: &[Before]) -> (Vec<Chunk>, Links) {
    let mut after = Links::new();
    let mut waits: HashMap<Chunk, usize> = HashMap::new();
    for pair in pairs {
        if !reaches(&after, pair.then, pair.first) {
            after.entry(pair.first).or_default().push(pair.then);
            *waits.entry(pair.then).or_default() += 1;
        }
    }
    let all = decorated_chunks(world);
    let mut ready: Vec<Chunk> = all
        .iter()
        .copied()
        .filter(|at| !waits.contains_key(at))
        .collect();
    let mut order = Vec::with_capacity(all.len());
    while let Some(at) = ready.pop() {
        order.push(at);
        for &then in after.get(&at).into_iter().flatten() {
            let left = waits.entry(then).or_default();
            *left -= 1;
            if *left == 0 {
                ready.push(then);
            }
        }
    }
    assert_eq!(order.len(), all.len());
    (order, after)
}

/// `order` with the chunk at `late` right before the one at `early`, and nothing else changed.
/// With `after`, chunks in between that have to come before it move along.
fn pulled_forward(
    order: &[Chunk],
    early: usize,
    late: usize,
    after: Option<&Links>,
) -> Option<Vec<Chunk>> {
    let mut moving = vec![order[late]];
    let mut staying = Vec::new();
    for &at in order[early..late].iter().rev() {
        let needed = after
            .and_then(|after| after.get(&at))
            .is_some_and(|then| then.iter().any(|then| moving.contains(then)));
        if needed {
            moving.push(at);
        } else {
            staying.push(at);
        }
    }
    if moving.contains(&order[early]) {
        return None;
    }
    let mut new = order[..early].to_vec();
    new.extend(moving.iter().rev());
    new.extend(staying.iter().rev());
    new.extend(&order[late + 1..]);
    Some(new)
}

const MOST_MOVES: usize = 40;

/// The order in which the server decorated its chunks. Votes can mislead where several chunks
/// meet, and two chunks can touch the same blocks without leaving a trace of who was first. So
/// while blocks are wrong, chunks around them are moved within the order one at a time, and a
/// move that leaves fewer wrong blocks stays.
pub fn recovered(world: &World, golden: &Golden) -> Vec<Chunk> {
    let pairs = who_came_first(world, golden);
    let (mut order, after) = order_of(world, &pairs);
    let mut wrong = misses(world, golden, &world.decorate(&order));
    println!(
        "    {} chunk pairs, {} of them only from blocks of three chunks, {} kept, {} wrong blocks at first",
        pairs.len(),
        pairs.iter().filter(|p| p.touched_by_others).count(),
        after.values().map(Vec::len).sum::<usize>(),
        wrong.len(),
    );
    for _ in 0..MOST_MOVES {
        let mut places: Vec<Chunk> = wrong
            .iter()
            .filter(|miss| !flowed(world, golden, miss))
            .map(|m| (m.x >> 4, m.z >> 4))
            .collect();
        places.sort_unstable();
        places.dedup();
        let better = [1, 3].into_iter().find_map(|reach| {
            places
                .iter()
                .find_map(|&at| better_order(world, golden, &order, &after, at, wrong.len(), reach))
        });
        let Some((moved, left)) = better else {
            break;
        };
        (order, wrong) = (moved, left);
        println!("    a chunk moved: {} wrong blocks left", wrong.len());
    }
    order
}

type Links = HashMap<Chunk, Vec<Chunk>>;

/// The orders that differ from `order` by moving one of two chunks past the other.
fn moves(order: &[Chunk], after: &Links, before: &Links, pair: (usize, usize)) -> Vec<Vec<Chunk>> {
    let (early, late) = pair;
    let last = order.len() - 1;
    let backwards: Vec<Chunk> = order.iter().rev().copied().collect();
    let mut found = Vec::new();
    for free in [false, true] {
        found.extend(pulled_forward(order, early, late, (!free).then_some(after)));
        let links = (!free).then_some(before);
        let pushed = pulled_forward(&backwards, last - late, last - early, links);
        found.extend(pushed.map(|order| order.into_iter().rev().collect::<Vec<_>>()));
    }
    found.sort_unstable();
    found.dedup();
    found
}

fn better_order(
    world: &World,
    golden: &Golden,
    order: &[Chunk],
    after: &Links,
    (cx, cz): Chunk,
    wrong: usize,
    reach: i32,
) -> Option<(Vec<Chunk>, Vec<Miss>)> {
    let mut before = Links::new();
    for (&first, then) in after {
        for &then in then {
            before.entry(then).or_default().push(first);
        }
    }
    let apart = |a: Chunk, b: Chunk| (a.0 - b.0).abs().max((a.1 - b.1).abs());
    let near = |at: Chunk, reach: i32| apart(at, (cx, cz)) <= reach;
    let mut tries = Vec::new();
    for late in 0..order.len() {
        for early in 0..late {
            let (a, b) = (order[early], order[late]);
            let wanted = near(a, reach) && near(b, reach) && (near(a, 1) || near(b, 1));
            if wanted && apart(a, b) <= 2 {
                tries.extend(moves(order, after, &before, (early, late)));
            }
        }
    }
    let next = AtomicUsize::new(0);
    let best: Mutex<Option<(Vec<Chunk>, Vec<Miss>)>> = Mutex::new(None);
    std::thread::scope(|scope| {
        for _ in 0..std::thread::available_parallelism().map_or(1, usize::from) {
            scope.spawn(|| {
                while let Some(moved) = tries.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let left = misses(world, golden, &world.decorate(moved));
                    let mut best = best.lock().expect("best order");
                    if left.len() < best.as_ref().map_or(wrong, |(_, left)| left.len()) {
                        *best = Some((moved.clone(), left));
                    }
                }
            });
        }
    });
    best.into_inner().expect("best order")
}
