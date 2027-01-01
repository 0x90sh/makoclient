//! What a furnace and a dead player leave.

use std::time::Duration;

use mako_integrated_server::GameMode;
use mako_integrated_server::v774::{SavedContainerV774, SavedStoveV774, write_containers};
use mako_protocol::v774::play::BlockPos;

use super::client::{Client, World, orbs, points, recording, values};

const FURNACE: [i32; 3] = [3, -60, 2];

/// A world with a furnace whose finished work is worth `amount` points.
fn with_furnace(mode: GameMode, amount: i64) -> World {
    let world = World::new(mode, 0);
    let furnace = SavedStoveV774 {
        lit_left: 0,
        lit_total: 0,
        cook: 0,
        cook_total: 0,
        experience_hundredths: amount * 100,
    };
    let container = SavedContainerV774 {
        position: FURNACE,
        items: Vec::new(),
        furnace: Some(furnace),
    };
    write_containers(&world.dir(), &[container]).unwrap();
    world
}

/// The orbs a broken furnace with `amount` points leaves, and what the player has in the end.
fn broken(mode: GameMode, amount: i64) -> (Vec<i32>, i32) {
    let world = with_furnace(mode, amount);
    let server = world.serve();
    let player = Client::join(&server);
    player.hold("netherite_pickaxe");
    let [x, y, z] = FURNACE;
    let at = BlockPos { x, y, z };
    server.set_block(at, world.state("furnace")).unwrap();
    std::thread::sleep(Duration::from_millis(300));
    player.dig(FURNACE);
    let heard = player.listen();
    assert_eq!(server.block(x, y, z).unwrap(), Some(0));
    server.shutdown().unwrap();
    for (place, ..) in orbs(&heard) {
        assert_eq!(place, [3.5, -59.5, 2.5]);
    }
    (values(&heard), points(&heard).unwrap_or(0))
}

/// The real server made the same orbs of an amount each of two times, for 1,584 amounts. Here those
/// without two orbs of one size: such a pair is one orb from the beginning now and then.
#[test]
fn a_broken_furnace_leaves_its_experience_in_orbs_of_fixed_sizes() {
    let recording = recording();
    let splits: Vec<(i64, Vec<i32>)> = serde_json::from_value(recording["splits"].clone()).unwrap();
    let apart = |orbs: &[i32]| orbs.windows(2).all(|pair| pair[0] > pair[1]);
    let splits: Vec<_> = splits.into_iter().filter(|(_, orbs)| apart(orbs)).collect();
    assert!(splits.len() > 40, "{} amounts", splits.len());
    let step = splits.len() / 16;
    let mut wrong = Vec::new();
    std::thread::scope(|scope| {
        let some = splits.iter().step_by(step);
        let threads: Vec<_> = some
            .map(|(amount, orbs)| {
                let broken = scope.spawn(|| broken(GameMode::Survival, *amount));
                (*amount, orbs, broken)
            })
            .collect();
        for (amount, real, thread) in threads {
            let (ours, total) = thread.join().unwrap();
            if ours != *real || i64::from(total) != amount {
                wrong.push(format!("{amount} points: {ours:?} ({total}), not {real:?}"));
            }
        }
    });
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// Not like an ore.
#[test]
fn a_furnace_broken_in_creative_leaves_its_experience_too() {
    assert_eq!(broken(GameMode::Creative, 10), (vec![7, 3], 10));
}
