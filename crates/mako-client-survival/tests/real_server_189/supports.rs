//! Attached blocks of 1.8.9 against a real server: what holds them, when they break and what they drop.

use std::collections::BTreeMap;

use super::common::{Field, MIDDLE, Pos, add, block, int, pos, record};
use mako_client_survival::survival::{Mode, Survival};
use mako_world::BlockState;
use mako_world::entities::SLOT_HELD;
use serde_json::Value;

const STONE: BlockState = BlockState::new(1, 0);
const WATER: BlockState = BlockState::new(9, 0);
const SIDES: [Pos; 4] = [[0, 0, -1], [0, 0, 1], [-1, 0, 0], [1, 0, 0]];
const SPACING: i32 = 6;

fn upper_half(state: BlockState) -> Option<BlockState> {
    matches!(state.id(), 64 | 175).then(|| BlockState::new(state.id(), 8))
}

#[test]
fn attached_blocks_break_when_what_holds_them_becomes_something_that_does_not() {
    let record = record("holders.json");
    let tried: Vec<BlockState> = record["tried"]
        .as_array()
        .unwrap()
        .iter()
        .map(|text| block(text.as_str().unwrap()))
        .collect();
    let mut wrong = BTreeMap::new();
    let mut checked = 0;
    for (name, row) in record.iter().filter(|(name, _)| *name != "tried") {
        let attached = block(name);
        let offset = pos(&row["offset"]);
        let marks = row["held"].as_str().unwrap().as_bytes();
        let holder = |not: BlockState| {
            let at = marks
                .iter()
                .zip(&tried)
                .position(|(&mark, &state)| mark == b'1' && state != not);
            at.map(|at| tried[at])
        };
        let mut field = Field::new(4);
        let mut plots = Vec::new();
        for (i, (&mark, &other)) in marks.iter().zip(&tried).enumerate() {
            if mark == b'-' {
                continue;
            }
            let i = i as i32;
            let at = [(i % 20 - 10) * SPACING, 70, (i / 20 - 8) * SPACING];
            let under = add(at, offset);
            if offset[1] <= 0 {
                field.set(add(under, [0, -1, 0]), STONE);
            }
            let Some(first) = holder(other) else {
                continue;
            };
            field.set(under, first);
            match attached.id() {
                83 => {
                    for d in [[1, -2, 0], [2, -1, 0], [1, -1, 1], [1, -1, -1]] {
                        field.set(add(at, d), STONE);
                    }
                    field.set(add(at, [1, -1, 0]), WATER);
                }
                111 => {
                    for side in SIDES {
                        field.set(add(under, side), STONE);
                    }
                }
                _ => {}
            }
            field.set(at, attached);
            if let Some(upper) = upper_half(attached) {
                field.set(add(at, [0, 1, 0]), upper);
            }
            plots.push((at, under, other, mark == b'1'));
        }
        field.pass(2);
        for &(at, under, other, _) in &plots {
            assert_eq!(
                field.get(at).id(),
                attached.id(),
                "{name} did not stand before its holder became {other:?}"
            );
            field.set(under, other);
        }
        field.broken();
        field.pass(1);
        let broken = field.broken();
        for (at, _, other, held) in plots {
            checked += 1;
            let stands = field.get(at).id() == attached.id();
            let told = broken.iter().filter(|(spot, _)| *spot == at).count();
            if stands != held || (!held && attached.id() != 51 && told != 1) {
                let list: &mut Vec<String> = wrong.entry(name.clone()).or_default();
                list.push(format!("{}:{}", other.id(), other.meta()));
            }
        }
    }
    let count: usize = wrong.values().map(Vec::len).sum();
    assert_eq!(
        count,
        0,
        "{count} of {checked} differ from the real game: {:#?}",
        wrong
            .iter()
            .map(|(name, list)| format!("{name} on {}", list.join(" ")))
            .collect::<Vec<_>>()
    );
    assert!(checked > 10_000, "{checked}");
}

/// Scenes whose parts are all about support. In the others water flows or sand falls.
const SCENES: &[&str] = &[
    "reeds lose the middle",
    "reeds get stone beside",
    "reeds lose their water",
    "cactus gets stone beside",
    "cactus gets a torch beside",
    "cactus loses its ground",
    "vines hang and lose the wall",
    "vine on two walls loses one",
    "vine below a block loses it",
    "bed loses the foot",
    "bed loses the head",
    "bed loses the ground",
    "door loses the top",
    "door loses the bottom",
    "door loses the ground",
    "sunflower loses the top",
    "sunflower loses the bottom",
    "torch on a block a piston pulls",
    "torch on a block a piston pushes",
    "rail on a slope loses the step",
    "carpet and snow on a carpet",
    "wall sign of a wall sign",
    "lily pad on water that goes",
    "mushroom in the light",
    "mushroom in the dark",
    "wheat in the dark",
    "fire loses its ground",
    "cocoa loses the log",
    "farmland gets covered",
];

/// The kinds of blocks whose end the scenes are about.
const ATTACHED: &[i32] = &[
    26, 39, 50, 51, 59, 64, 66, 68, 81, 83, 106, 111, 127, 171, 175,
];

#[test]
fn builds_fall_apart_as_on_the_real_server() {
    let record = record("support-scenes.json");
    let mut wrong = Vec::new();
    for name in SCENES {
        let scene = &record[*name];
        let mut field = Field::new(2);
        for part in scene["build"].as_array().unwrap() {
            field.lay(part);
            field.pass(8);
        }
        let mut now = BTreeMap::new();
        for (step, parts) in scene["steps"].as_array().unwrap().iter().enumerate() {
            field.lay(parts);
            field.pass(10);
            let changes = scene["changes"].as_array().unwrap();
            for change in changes.iter().filter(|c| int(&c[1]) == step as i32) {
                now.insert(pos(&change[2]), (int(&change[3]), int(&change[4])));
            }
            for (&at, &wanted) in &now {
                let seen = field.get(add(MIDDLE, at));
                let seen = (i32::from(seen.id()), i32::from(seen.meta()));
                let about = |id: i32| ATTACHED.contains(&id) || id == 0 || id == 60 || id == 3;
                if seen != wanted && about(seen.0) && about(wanted.0) {
                    wrong.push(format!(
                        "{name}, step {step}: {at:?} is {seen:?}, in the real game {wanted:?}"
                    ));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn what_an_attached_block_drops_when_its_holder_goes() {
    let mut wrong = Vec::new();
    for (name, tries) in record("support-drops.json") {
        let state = block(&name);
        let wanted = ranges(tries.as_array().unwrap().iter().map(|one| {
            let one = one.as_object().unwrap().iter();
            one.map(|(item, count)| (item.clone(), int(count)))
                .collect()
        }));
        let counted: Vec<Items> = (0..300).map(|_| dropped(state)).collect();
        let seen = ranges(counted.iter().cloned());
        for (item, &(_, most)) in &wanted {
            if most > 0 && !seen.contains_key(item) {
                wrong.push(format!("{name} never drops {item}"));
            }
        }
        for (item, &(least, most)) in &seen {
            let Some(&(low, high)) = wanted.get(item) else {
                let share = counted.iter().filter(|one| one.contains_key(item)).count() as f64
                    / counted.len() as f64;
                let tries = tries.as_array().unwrap().len() as i32;
                if (1.0 - share).powi(tries) < 0.001 {
                    wrong.push(format!(
                        "{name} drops {item}, which the real game never did in {tries} tries"
                    ));
                }
                continue;
            };
            if low == high && (least, most) != (low, high) {
                wrong.push(format!("{name} drops {least} to {most} {item}, not {low}"));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

type Items = BTreeMap<String, i32>;

/// The smallest and the largest count of each item over many tries.
fn ranges(tries: impl Iterator<Item = Items>) -> BTreeMap<String, (i32, i32)> {
    let tries: Vec<Items> = tries.collect();
    let mut out = BTreeMap::new();
    for item in tries.iter().flat_map(Items::keys) {
        let counts = || tries.iter().map(|t| t.get(item).copied().unwrap_or(0));
        out.insert(
            item.clone(),
            (counts().min().unwrap_or(0), counts().max().unwrap_or(0)),
        );
    }
    out
}

fn dropped(state: BlockState) -> Items {
    let mut field = Field::new(0);
    let mut survival = Survival::new(Mode::Survival, [0.0, 70.0, 0.0], None);
    survival.world_broke(&mut field.world, MIDDLE, state);
    let mut out = Items::new();
    for (_, entity) in field.world.entities.iter() {
        if let Some(worn) = entity.equipment[SLOT_HELD].as_ref() {
            let name = format!("{}:{}", worn.item, worn.damage);
            *out.entry(name).or_default() += i32::from(entity.count);
        }
    }
    out
}

/// A closed corridor with a glowstone at its end: the light falls from 14 to 0.
#[test]
fn mushrooms_break_in_the_light_and_crops_in_the_dark() {
    let mut wrong = Vec::new();
    for (name, kept) in record("support-light.json") {
        let Some(plant) = name.strip_prefix("poke ") else {
            continue;
        };
        let plant: u16 = plant.parse().unwrap();
        let ground = match plant {
            39 | 40 => STONE,
            59 | 104 | 105 | 141 | 142 => BlockState::new(60, 7),
            115 => BlockState::new(88, 0),
            32 => BlockState::new(12, 0),
            _ => BlockState::new(3, 0),
        };
        let mut field = Field::new(2);
        for x in -1..=16 {
            for y in 68..=72 {
                for z in -1..=1 {
                    field.set([x, y, z], STONE);
                }
            }
        }
        for x in 1..=15 {
            field.set([x, 70, 0], BlockState::AIR);
            field.set([x, 69, 0], ground);
            if plant == 175 {
                field.set([x, 71, 0], BlockState::AIR);
            }
        }
        field.set([0, 70, 0], BlockState::new(89, 0));
        for x in 1..=15 {
            field.set([x, 70, 0], BlockState::new(plant, 0));
            if plant == 175 {
                field.set([x, 71, 0], BlockState::new(175, 8));
            }
        }
        for x in 1..=15 {
            let light = i32::from(field.world.block_light_at(x, 70, 0));
            assert!(light == 15 - x || (plant == 39 && light == 1), "{light}");
            field.set([x, 70, 1], BlockState::new(4, 0));
        }
        field.pass(1);
        let seen: String = (1..=15)
            .map(|x| {
                if field.get([x, 70, 0]).id() == plant {
                    '1'
                } else {
                    '0'
                }
            })
            .collect();
        if seen != kept.as_str().unwrap() {
            wrong.push(format!("{plant}: {seen}, in the real game {kept}"));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn the_record_is_whole() {
    let scenes = record("support-scenes.json");
    for name in SCENES {
        assert!(scenes.contains_key(*name), "{name}");
    }
    assert!(record("support-drops.json").values().all(|tries| {
        tries
            .as_array()
            .is_some_and(|tries| tries.len() >= 12 && tries.iter().all(Value::is_object))
    }));
}
