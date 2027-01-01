//! Opens whole worlds of older versions of Mako: everything in them has to be there when the world
//! is open, after it is saved, and when it is opened again.
//!
//! **A new version is out?** Check out its tag and run
//! `MAKO_WRITE_OLD_WORLDS=v0.3.0 cargo test -p mako-integrated-server --test v774_old_worlds --
//! worlds_of_this`.
//! That puts its worlds into `worlds/v0.3.0-<kind>`. Copy them here and commit them: every folder
//! in `worlds` is tested. Never change or remove one that is there. When the format learned
//! something new, give it a place in `write.rs` first, so that it is in the folders.
//!
//! The folders hold what the version itself wrote, and `seen.json`, what it showed a player. Those
//! of v0.1.28 and v0.1.35 come from a copy of `write.rs` without what these versions did not know.
//! From v0.1.28 to v0.1.34 the code for saving and for the land is the same.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod game;
mod land;
mod player;
mod write;

use std::fs;
use std::path::{Path, PathBuf};

use mako_integrated_server::v774::{
    FlatBlocks, LocalServer, SavesV774, ServerConfig, TerrainBlocks, TerrainWorld, read_chunks,
};
use mako_world_v774::Dimension;
use serde_json::Value;

use player::{
    Client, HASH_START, Pos, VIEW, block_pos, hash, key, look, name_hashes, read_command,
};

const PLAYER: u128 = 0x5e77_1e12;
const KINDS: [&str; 4] = ["flat", "hardcore", "generated", "vanilla"];
/// How long the world may have gone on while the test had it open.
const MOST_TICKS: i64 = 2400;
const SEEN: &str = "seen.json";
const ELSEWHERE: Pos = [3000, 200, -3000];
/// v0.1.35 gave lakes, plants and snow to the first generator and left its number as it was. So the
/// land nobody had changed in these worlds is another since then. What was built is still there.
const OTHER_LAND: &str = "v0.1.28-generated";

fn open(root: &Path, folder: &str) -> LocalServer {
    let (blocks, items) = (game::blocks(), game::items());
    let config = ServerConfig {
        view_distance: VIEW,
        one_player: true,
        recipes: game::recipes(&items).into(),
        ..ServerConfig::default()
    };
    let flat = FlatBlocks::from_registry(&blocks);
    let saves = SavesV774::new(Some(root.to_path_buf()));
    let mut target = saves.open_locked(folder, blocks, items).unwrap();
    target.vanilla = Some(land::files(root.parent().unwrap()));
    LocalServer::spawn_saved(config, flat, target).unwrap()
}

fn files_of(dir: &Path) -> Vec<PathBuf> {
    let (mut files, mut dirs) = (Vec::new(), vec![dir.to_path_buf()]);
    while let Some(next) = dirs.pop() {
        for entry in fs::read_dir(next).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                dirs.push(path);
            } else {
                files.push(path.strip_prefix(dir).unwrap().to_path_buf());
            }
        }
    }
    files.sort();
    files
}

fn copy(from: &Path, to: &Path) {
    for file in files_of(from) {
        let to = to.join(&file);
        fs::create_dir_all(to.parent().unwrap()).unwrap();
        fs::copy(from.join(&file), to).unwrap();
    }
}

fn read_json(path: &Path) -> Value {
    serde_json::from_slice(&fs::read(path).unwrap()).unwrap()
}

/// What tells an entry of a list from the others.
fn mark(entry: &Value) -> Option<&Value> {
    let marks = if entry.get("items").is_some() {
        ["position"; 3]
    } else {
        ["slot", "item", "kind"]
    };
    marks.iter().find_map(|mark| entry.get(mark))
}

/// Writes down where `new` lacks something of `old`. It may have more, and what goes on while the
/// world is open may have gone on.
fn compare(at: &str, old: &Value, new: &Value, lost: &mut Vec<String>) {
    let name = at.rsplit('/').next().unwrap();
    let within = |from: i64, to: i64| {
        let (old, new) = (old.as_i64().unwrap(), new.as_i64().unwrap_or(i64::MIN));
        (old + from..=old + to).contains(&new)
    };
    let fine = match (name, old, new) {
        ("last_played", ..) => within(0, i64::MAX / 2),
        ("time_of_day" | "age", ..) => within(0, MOST_TICKS),
        ("lit_left" | "rain_ticks" | "thunder_ticks" | "breed_wait" | "growth", ..) => {
            within(-MOST_TICKS, 0)
        }
        ("velocity" | "exhaustion" | "food_timer", ..) => true,
        ("yaw", ..) if at.contains("/mobs/") => true,
        ("position", Value::Array(from), Value::Array(to)) if from[0].is_f64() => {
            let far = |(a, b): (&Value, &Value)| a.as_f64().unwrap() - b.as_f64().unwrap();
            from.iter().zip(to).all(|pair| far(pair).abs() < 8.0)
        }
        (_, Value::Object(entries), Value::Object(_)) => {
            for (key, value) in entries {
                let found = new.get(key).unwrap_or(&Value::Null);
                compare(&format!("{at}/{key}"), value, found, lost);
            }
            true
        }
        (_, Value::Array(entries), Value::Array(found)) if entries.iter().any(Value::is_object) => {
            for entry in entries {
                let mark = mark(entry).unwrap();
                let at = format!("{at}/{mark}");
                let same = found.iter().filter(|new| self::mark(new) == Some(mark));
                let tries = same.map(|new| {
                    let mut lost = Vec::new();
                    compare(&at, entry, new, &mut lost);
                    lost
                });
                let nearest = tries.min_by_key(Vec::len);
                lost.extend(nearest.unwrap_or_else(|| vec![format!("{at} is gone")]));
            }
            // New animals may have come.
            entries.len() == found.len() || (name == "mobs" && entries.len() < found.len())
        }
        _ => old == new,
    };
    if !fine {
        lost.push(format!("{at}: {old} became {new}"));
    }
}

/// Everything of the files of the old world has to be in those of the world that was open.
fn compare_files(old: &Path, new: &Path, lost: &mut Vec<String>) {
    for file in files_of(old) {
        let (name, now) = (file.to_str().unwrap().replace('\\', "/"), new.join(&file));
        if name == SEEN {
            continue;
        }
        if !now.is_file() {
            lost.push(format!("{name} is gone"));
        } else if name == "chunks.bin" {
            let [old, new] = [old, new].map(|dir| read_chunks(dir, &game::blocks()).unwrap());
            let other = |&(x, z): &(i32, i32)| old.get(x, z) != new.get(x, z);
            let others = old.positions().filter(other);
            lost.extend(others.map(|at| format!("other blocks were changed in chunk {at:?}")));
        } else if name.ends_with(".json") {
            compare(&name, &read_json(&old.join(&file)), &read_json(&now), lost);
        }
    }
    let damaged = files_of(new).into_iter().filter(|file| {
        let name = file.to_str().unwrap();
        name.ends_with(".damaged")
    });
    lost.extend(damaged.map(|file| format!("{} was put aside", file.display())));
}

fn places(seen: &Value) -> Vec<Pos> {
    let keys = seen.as_object().into_iter().flat_map(|seen| seen.keys());
    keys.map(|key| {
        let numbers: Vec<i32> = key.split(' ').map(|n| n.parse().unwrap()).collect();
        numbers.try_into().unwrap()
    })
    .collect()
}

/// Opens a copy of the world twice. Returns what is not as it was.
fn lost_in(world: &Path) -> Vec<String> {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("saves");
    copy(world, &root.join("world"));
    let seen = read_json(&world.join(SEEN));
    let [blocks, windows, commands] =
        ["blocks", "windows", "commands"].map(|what| places(&seen[what]));
    let (registry, items) = (game::blocks(), game::items());
    let mut lost = Vec::new();
    for time in ["first", "second"] {
        let server = open(&root, "world");
        let mut now = look(&server, PLAYER, &blocks, &windows, (&registry, &items));
        for &at in &commands {
            now["commands"][key(at)] = read_command(&server, PLAYER, at);
        }
        // Without a change the chunks are not written again.
        let stone = registry.default_state("minecraft:stone").unwrap();
        server.set_block(block_pos(ELSEWHERE), stone).unwrap();
        server.shutdown().unwrap();
        let mut found = Vec::new();
        compare("seen", &seen, &now, &mut found);
        compare_files(world, &root.join("world"), &mut found);
        lost.extend(found.iter().map(|what| format!("{time} time open: {what}")));
    }
    lost
}

fn worlds() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/v774_old_worlds/worlds")
}

#[test]
fn worlds_of_older_versions_stay_as_they_are() {
    let mut lost = Vec::new();
    let mut kinds = Vec::new();
    for entry in fs::read_dir(worlds()).unwrap() {
        let world = entry.unwrap().path();
        let name = world.file_name().unwrap().to_str().unwrap().to_string();
        let mut found = lost_in(&world);
        if name == OTHER_LAND {
            let all = found.len();
            found.retain(|what| !what.contains("seen/land: "));
            assert_eq!(found.len() + 2, all, "{name} has its own land again");
        }
        lost.extend(found.iter().map(|what| format!("{name}, {what}")));
        let meta = read_json(&world.join("world.json"));
        kinds.push((
            meta["world_type"].as_str().unwrap().to_string(),
            meta["format"].as_i64().unwrap(),
            meta["generator"].as_i64(),
        ));
    }
    assert!(lost.is_empty(), "{}", lost.join("\n"));
    for (kind, format, generator) in [
        ("flat", 1, None),
        ("flat", 1, Some(2)),
        ("flat", 2, Some(2)),
        ("generated", 1, None),
        ("generated", 1, Some(1)),
        ("generated", 1, Some(2)),
        ("generated", 3, Some(3)),
    ] {
        let kind = (kind.to_string(), format, generator);
        assert!(kinds.contains(&kind), "no world of {kind:?}");
    }
}

/// An old world has no file for ender chests. Its player finds an empty one, and v0.2.0, which knows
/// nothing of the file, loses nothing of what is in it.
#[test]
fn an_old_world_gets_ender_chests_that_outlive_playing_in_the_old_version() {
    const AT: Pos = [3, -60, 0];
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("saves");
    let (old, world) = (worlds().join("v0.2.0-flat"), root.join("world"));
    copy(&old, &world);
    let (registry, items) = (game::blocks(), game::items());
    let window = |server: &LocalServer| {
        let seen = look(server, PLAYER, &[], &[AT], (&registry, &items));
        seen["windows"][key(AT)].clone()
    };
    let chest = registry.default_state("minecraft:ender_chest").unwrap();

    let server = open(&root, "world");
    server.set_block(block_pos(AT), chest).unwrap();
    assert_eq!(window(&server), serde_json::json!([]));
    server.shutdown().unwrap();
    assert!(!world.join("ender").exists(), "nothing was put in");

    let server = open(&root, "world");
    // The bread of the last place of the hotbar.
    Client::join(&server, PLAYER).put_in(AT, 27 + 35);
    server.shutdown().unwrap();
    let server = open(&root, "world");
    assert_eq!(window(&server), serde_json::json!(["0 minecraft:bread 9"]));
    server.shutdown().unwrap();

    // v0.2.0 writes all files it knows, and leaves the others where they are.
    copy(&old, &world);
    let server = open(&root, "world");
    server.set_block(block_pos(AT), chest).unwrap();
    assert_eq!(window(&server), serde_json::json!(["0 minecraft:bread 9"]));
    server.shutdown().unwrap();
}

/// The same for the version of today, with all it can save. See above for the variable.
#[test]
fn worlds_of_this_version_stay_as_they_are() {
    let temp = tempfile::tempdir().unwrap();
    let version = std::env::var("MAKO_WRITE_OLD_WORLDS").ok();
    for kind in KINDS {
        let world = match &version {
            Some(version) => worlds().join(format!("{version}-{kind}")),
            None => temp.path().join(kind),
        };
        write::write(kind, &world);
        let lost = lost_in(&world);
        assert!(lost.is_empty(), "{kind}: {}", lost.join("\n"));
    }
}

/// Only changed blocks are in a saved world. The rest of its land is made again every time, so the
/// generators may never change: new land needs a new number in `world.json`. The land of generator
/// 3 is in the worlds named `vanilla`.
#[test]
fn a_generator_makes_the_land_it_always_made() {
    let blocks = game::blocks();
    let names = name_hashes(&blocks);
    let first = TerrainBlocks::from_registry(&blocks);
    let first = TerrainWorld::new(Dimension::OVERWORLD, first, 774);
    let second = TerrainWorld::current(Dimension::OVERWORLD, &blocks, 774);
    let land = [first, second].map(|mut world| {
        let (x, y, z) = world.spawn_block();
        let mut land = hash(HASH_START, format!("{x} {y} {z}").as_bytes());
        for spot in 0..16 {
            let (cx, cz) = (spot % 4 * 61 - 90, spot / 4 * 53 - 80);
            for cell in 0..384 * 256 {
                let (x, y, z) = (cx * 16 + (cell & 15), cell >> 8, cz * 16 + (cell >> 4 & 15));
                let state = world.block(x, y - 64, z).unwrap();
                land = hash(land, &names[state as usize].to_le_bytes());
            }
            land = hash(land, &[world.biome_at(cx * 16, cz * 16)]);
        }
        format!("{land:016x}")
    });
    assert_eq!(land, ["2e9f5011cbe4854f", "b61ee55f894d1388"]);
}
