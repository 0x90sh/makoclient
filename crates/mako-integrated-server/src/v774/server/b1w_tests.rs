//! Review of B1a; only on a review branch.
use std::fmt::Write as _;
use std::time::Instant;

use mako_protocol::v774::entities::serverbound::{PlayerAction, UseItemOn};
use mako_protocol::v774::slot::serverbound::SetCreativeModeSlot;
use mako_world_v774::{AIR, Dimension};

use super::block_tests::{config, state_of};
use super::hostile_tests::{OWNER, command, joining};
use super::tests::state_with;
use super::*;
use crate::save::GameMode;

struct Play {
    state: State,
    rx: Receiver<Vec<u8>>,
}

impl Play {
    fn new(mode: GameMode) -> Self {
        let config = ServerConfig {
            game_mode: mode,
            ..config()
        };
        let blocks = config.blocks.clone();
        let mut world = ServerWorld::flat(Dimension::OVERWORLD, FlatBlocks::from_registry(&blocks));
        world.set_registry(blocks);
        let mut state = state_with(config, world);
        let (tx, rx) = crossbeam_channel::unbounded();
        state.handle(Inbound::Open(OWNER, Outlet::new(tx, None), None));
        for payload in joining("Owner", 7) {
            state.handle(Inbound::Packet(OWNER, payload));
        }
        let mut play = Self { state, rx };
        play.run("difficulty peaceful");
        play.run("tp 0.5 -60 0.5 0 0");
        for _ in 0..5 {
            play.state.tick();
        }
        play
    }

    fn run(&mut self, typed: &str) {
        let payload = command(typed).encode().unwrap();
        self.state.handle(Inbound::Packet(OWNER, payload));
    }

    fn put(&mut self, (x, y, z): (i32, i32, i32), name: &str) {
        let state = state_of(&self.state.config.blocks, name);
        self.state.world.set_block(x, y, z, state);
    }

    fn name(&mut self, (x, y, z): (i32, i32, i32)) -> String {
        let state = self.state.world.block(x, y, z).unwrap();
        self.state.config.blocks.state_name(state).unwrap()
    }

    fn dig(&mut self, (x, y, z): (i32, i32, i32)) {
        let dig = PlayerAction {
            status: 0,
            location: BlockPos { x, y, z },
            face: 1,
            sequence: 1,
        };
        self.state
            .handle(Inbound::Packet(OWNER, dig.encode().unwrap()));
    }

    fn lying(&self, item: &str) -> i32 {
        let id = self.state.config.items.index(&format!("minecraft:{item}"));
        let id = i32::from(id.unwrap());
        let stacks = self.state.items.stacks();
        stacks.iter().filter(|s| s.0 == id).map(|s| s.1).sum()
    }

    fn blast(&mut self, at: [f64; 3]) {
        let mut out = MobOutput::default();
        let mut ctx = MobWorld {
            world: &mut self.state.world,
            blocks: &self.state.config.blocks,
            items: &self.state.config.items,
            physics: &self.state.physics,
        };
        self.state.mobs.blast_for_test(at, &mut ctx, &mut out);
        self.state.apply_mob_output(out);
    }
}

/// One torch on one block of dirt: a blast can leave one torch, never two.
#[test]
fn b1w_a_blast_does_not_double_a_torch() {
    let mut play = Play::new(GameMode::Creative);
    let cells = |y0: i32| {
        (y0..-54).flat_map(|y| (-8..10).flat_map(move |x| (-8..10).map(move |z| (x, y, z))))
    };
    let before: Vec<_> = cells(-64)
        .map(|(x, y, z)| ((x, y, z), play.state.world.block(x, y, z).unwrap()))
        .collect();
    let mut left = std::collections::BTreeMap::new();
    for _ in 0..200 {
        for &((x, y, z), state) in &before {
            play.state.world.set_block(x, y, z, state);
        }
        play.put((3, -60, 0), "dirt");
        play.put((3, -59, 0), "torch");
        play.state.items = super::super::items::ItemEntities::new();
        play.blast([1.5, -60.0, 0.5]);
        let there = i32::from(play.name((3, -59, 0)).contains("torch"));
        *left.entry(there + play.lying("torch")).or_insert(0) += 1;
    }
    assert!(
        !left.contains_key(&2),
        "torches after the blast and how often: {left:?}"
    );
}

/// A plain copper chest beside a full waxed one: both become one chest, and what was in it stays in.
#[test]
fn b1w_a_joined_copper_chest_keeps_what_it_held() {
    let mut play = Play::new(GameMode::Creative);
    play.put((1, -60, 3), "waxed_copper_chest[facing=north,type=single]");
    let stone = i32::from(play.state.config.items.index("minecraft:stone").unwrap());
    let stack = Slot {
        count: 5,
        item_id: stone,
        ..Slot::empty()
    };
    let chests = play.state.config.chests.clone();
    chests.lock().unwrap().set((1, -60, 3), &[stack]);
    let item = play
        .state
        .config
        .items
        .index("minecraft:copper_chest")
        .unwrap();
    let hold = SetCreativeModeSlot {
        slot: 36,
        item: Slot {
            count: 1,
            item_id: i32::from(item),
            ..Slot::empty()
        },
    };
    play.state
        .handle(Inbound::Packet(OWNER, hold.encode().unwrap()));
    let click = UseItemOn {
        hand: 0,
        location: BlockPos { x: 2, y: -61, z: 3 },
        direction: 1,
        cursor: [0.5, 1.0, 0.5],
        inside_block: false,
        world_border_hit: false,
        sequence: 1,
    };
    play.state
        .handle(Inbound::Packet(OWNER, click.encode().unwrap()));
    let names = [play.name((1, -60, 3)), play.name((2, -60, 3))];
    let inside: i32 = chests
        .lock()
        .unwrap()
        .slots((1, -60, 3))
        .iter()
        .map(|s| s.count)
        .sum();
    let text = format!(
        "{names:?}: {inside} inside, {} on the ground",
        play.lying("stone")
    );
    assert!(
        names[0].contains(":copper_chest[") && !names[0].contains("single"),
        "{text}"
    );
    assert_eq!((inside, play.lying("stone")), (5, 0), "{text}");
}

#[test]
fn b1w_fill_with_destroy_takes_water_away() {
    let mut play = Play::new(GameMode::Creative);
    let mut text = String::new();
    let mut good = true;
    for (x, name) in [
        (2, "water"),
        (4, "water[level=3]"),
        (6, "kelp"),
        (8, "oak_slab[waterlogged=true]"),
    ] {
        play.put((x, -60, 3), name);
        play.run(&format!("fill {x} -60 3 {x} -60 3 air destroy"));
        let now = play.name((x, -60, 3));
        good &= now == "minecraft:air";
        let _ = write!(text, "{name} -> {now}; ");
    }
    assert!(good, "{text}");
}

/// Always fails: it prints times.
#[test]
fn b1w_times() {
    let mut text = String::new();
    let mut play = Play::new(GameMode::Creative);
    for round in 0..2 {
        let (stone, lamp, lit) = {
            let b = &play.state.config.blocks;
            (
                state_of(b, "stone"),
                state_of(b, "redstone_lamp"),
                state_of(b, "redstone_lamp[lit=true]"),
            )
        };
        play.state.world.set_block(2, -60, 2, stone);
        let begun = Instant::now();
        for _ in 0..500 {
            play.dig((2, -60, 2));
            play.state.world.set_block(2, -60, 2, stone);
        }
        let _ = write!(text, "\n{round} dig {:?} each", begun.elapsed() / 500);
        let begun = Instant::now();
        for i in 0..20_000 {
            let _ = play.state.set_block(
                BlockPos { x: 3, y: -58, z: 3 },
                if i % 2 == 0 { lit } else { lamp },
            );
        }
        let _ = write!(
            text,
            "\n{round} a block that changes its state {:?} each",
            begun.elapsed() / 20_000
        );
        let mut took = std::time::Duration::ZERO;
        for i in 0..40 {
            for y in -64..-54 {
                for cell in 0..256 {
                    play.state.world.set_block(
                        cell & 15,
                        y,
                        cell >> 4,
                        if y < -60 { stone } else { AIR },
                    );
                }
            }
            let _ = i;
            let begun = Instant::now();
            play.blast([8.5, -60.0, 8.5]);
            took += begun.elapsed();
        }
        let _ = write!(text, "\n{round} blast {:?} each", took / 40);
        for (what, typed) in [
            ("fill 32768 torches", "fill 0 -59 0 31 -28 31 torch"),
            (
                "fill the lowest 1024 with air",
                "fill 0 -59 0 31 -59 31 air",
            ),
            ("fill the rest with air", "fill 0 -59 0 31 -28 31 air"),
        ] {
            play.state.items = super::super::items::ItemEntities::new();
            while play.rx.try_recv().is_ok() {}
            let begun = Instant::now();
            play.run(typed);
            let took = begun.elapsed();
            let (mut packets, mut bytes) = (0, 0);
            while let Ok(payload) = play.rx.try_recv() {
                packets += 1;
                bytes += payload.len();
            }
            let items = play.state.items.stacks().len();
            let begun = Instant::now();
            play.state.tick();
            let _ = write!(
                text,
                "\n{round} {what}: {took:?}, {packets} packets, {bytes} bytes, {items} items, {} torches; next tick {:?}",
                play.lying("torch"),
                begun.elapsed()
            );
        }
    }
    panic!("{text}");
}
