//! Opens whole worlds of older versions of Mako: everything in them has to be there when the world
//! is open, after it is saved, and when it is opened again.
//!
//! **A new version is out?** Check out its tag and run
//! `MAKO_WRITE_OLD_WORLDS=v0.3.0 cargo test -p mako-integrated-server --test v774_old_worlds --
//! worlds_of_this`.
//! That puts its worlds into `worlds/v0.3.0-<kind>`. Copy them here and commit them: every folder
//! in `worlds` is tested. Never change or remove one that is there.
//!
//! **The format changes on purpose?** The old folders stay as they are. A name that is another now
//! goes into `RENAMED`, a value that old files do not have into `old_file`. What is new gets a place
//! in `write.rs`, so that the next folders have it. A new format or generator also goes into the
//! list at the end of `worlds_of_older_versions_stay_as_they_are`, together with its first folder.
//!
//! The folders hold what the version itself wrote, and `seen.json`, what it showed a player. Those
//! of v0.1.28 and v0.1.35 come from a copy of `write.rs` without what these versions did not know.
//! From v0.1.28 to v0.1.34 the code for saving and for the land is the same.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod game;
mod land;
mod player;
mod write;

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use mako_integrated_server::GameMode;
use mako_integrated_server::v774::{
    FlatBlocks, GENERATORS, LocalServer, Makes, SavesV774, ServerConfig, Stages, TerrainWorld,
    WorldTypeV774, read_chunks,
};
use mako_world_v774::Dimension;
use serde_json::{Value, json};

use player::{HASH_START, Pos, VIEW, block_pos, hash, key, look, name_hashes, read_command};

const PLAYER: u128 = 0x5e77_1e12;
const KINDS: [&str; 4] = ["flat", "hardcore", "generated", "vanilla"];
/// How long the world may have gone on while the test had it open.
const MOST_TICKS: i64 = 2400;
const SEEN: &str = "seen.json";
const ELSEWHERE: Pos = [3000, 200, -3000];
/// v0.1.35 gave lakes, plants and snow to the first generator and left its number as it was. So the
/// land nobody had changed in the first of these worlds has been that of the second since then, which
/// is the same world after v0.1.35 had saved it. What was built is still there.
const OTHER_LAND: (&str, &str) = ("v0.1.28-generated", "v0.1.35-older");
/// Names in the JSON files that are others today: the old one and the new one.
const RENAMED: [(&str, &str); 0] = [];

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

/// Many numbers are `f32`, and a file has them with fewer digits than an `f64` shows.
fn same_f32(old: &Value, new: &Value) -> bool {
    let (Some(old), Some(new)) = (old.as_f64(), new.as_f64()) else {
        return false;
    };
    f64::from(new as f32) == new && old as f32 == new as f32
}

/// Writes down where `new` lacks something of `old`. It may have more, and the world may have gone on
/// for this many `ticks`.
fn compare(at: &str, old: &Value, new: &Value, ticks: i64, lost: &mut Vec<String>) {
    let name = at.rsplit('/').next().unwrap();
    let within = |from: i64, to: i64| {
        let (old, new) = (old.as_i64().unwrap(), new.as_i64().unwrap_or(i64::MIN));
        (old + from..=old + to).contains(&new)
    };
    let fine = match (name, old, new) {
        (_, Value::Object(entries), Value::Object(_)) => {
            for (key, value) in entries {
                let renamed = RENAMED.iter().find(|(old, _)| old == key);
                let found = new.get(renamed.map_or(key.as_str(), |(_, new)| new));
                let found = found.unwrap_or(&Value::Null);
                compare(&format!("{at}/{key}"), value, found, ticks, lost);
            }
            true
        }
        // The list may be empty, and then animals or monsters come.
        (_, Value::Array(entries), Value::Array(found))
            if name == "mobs" || entries.iter().any(Value::is_object) =>
        {
            for entry in entries {
                let mark = mark(entry).unwrap();
                let at = format!("{at}/{mark}");
                let same = found.iter().filter(|new| self::mark(new) == Some(mark));
                let tries = same.map(|new| {
                    let mut lost = Vec::new();
                    compare(&at, entry, new, ticks, &mut lost);
                    lost
                });
                let nearest = tries.min_by_key(Vec::len);
                lost.extend(nearest.unwrap_or_else(|| vec![format!("{at} is gone")]));
            }
            let more = name == "mobs" && ticks > 0;
            entries.len() == found.len() || (more && entries.len() < found.len())
        }
        _ if ticks == 0 => old == new || same_f32(old, new),
        // In creative v0.1.35 saved none, and the player starts anew.
        ("vitals", Value::Null, _) => true,
        ("populated", Value::Array(chunks), Value::Array(found)) => {
            chunks.iter().all(|chunk| found.contains(chunk))
        }
        ("last_played", ..) => new.as_i64().is_some_and(|time| time > 0),
        ("time_of_day" | "age", ..) => within(0, ticks),
        ("lit_left" | "rain_ticks" | "thunder_ticks" | "breed_wait" | "growth" | "fire", ..) => {
            within(-ticks, 0)
        }
        ("air", ..) => within(0, ticks),
        // The player stands on the ground.
        ("fall_distance", ..) => new.as_f64() <= old.as_f64() && new.is_number(),
        ("velocity" | "food_timer", ..) => true,
        ("yaw", ..) if at.contains("/mobs/") => true,
        ("position", Value::Array(from), Value::Array(to)) => {
            let far = |(a, b): (&Value, &Value)| a.as_f64().unwrap() - b.as_f64().unwrap();
            from.iter().zip(to).all(|pair| far(pair).abs() < 8.0)
        }
        _ => old == new,
    };
    if !fine {
        lost.push(format!("{at}: {old} became {new}"));
    }
}

/// A file of the old world, with what it means when it does not say it.
fn old_file(world: &Path, name: &str) -> Value {
    let mut old = read_json(&world.join(name));
    if name == "world.json" {
        let creative = old["game_mode"] == "creative";
        let unsaid = json!({
            "difficulty": 2, "generator": 1, "hardcore": false, "over": false,
            "weather": {"raining": false, "thundering": false},
            "commands": creative,
        });
        for (key, value) in unsaid.as_object().unwrap() {
            let known = old.as_object_mut().unwrap();
            known.entry(key).or_insert_with(|| value.clone());
        }
    }
    old
}

/// What is read of each file, before the world goes on.
fn compare_read(old: &Path, root: &Path, lost: &mut Vec<String>) {
    let saves = SavesV774::new(Some(root.to_path_buf()));
    let target = saves.open_locked("world", game::blocks(), game::items());
    let target = target.unwrap();
    let player = target.load_player(PLAYER).unwrap();
    for (name, read) in [
        ("world.json", json!(target.meta)),
        ("containers.json", json!({"containers": target.containers})),
        ("entities.json", json!({"items": target.item_entities})),
        ("mobs.json", json!(target.mobs)),
        (player_file().as_str(), json!(player)),
    ] {
        if old.join(name).is_file() {
            let mut old = old_file(old, name);
            // The lists come without it, and who may use commands is decided when the world opens.
            let known = old.as_object_mut().unwrap();
            known.retain(|name, _| {
                let later = name == "commands" && target.meta.commands.is_none();
                !later && (name != "format" || read.get("format").is_some())
            });
            compare(name, &old, &read, 0, lost);
        }
    }
}

fn player_file() -> String {
    format!("players/{PLAYER:032x}.json")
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
            compare(
                &name,
                &old_file(old, &name),
                &read_json(&now),
                MOST_TICKS,
                lost,
            );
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
    let mut seen = read_json(&world.join(SEEN));
    if world.ends_with(OTHER_LAND.0) {
        seen["land"] = read_json(&worlds().join(OTHER_LAND.1).join(SEEN))["land"].clone();
    }
    let [blocks, windows, commands] =
        ["blocks", "windows", "commands"].map(|what| places(&seen[what]));
    let (registry, items) = (game::blocks(), game::items());
    let mut lost = Vec::new();
    compare_read(world, &root, &mut lost);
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
        compare("seen", &seen, &now, MOST_TICKS, &mut found);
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
        let found = lost_in(&world);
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
/// generators may never change: new land needs a new number (`generators.rs` says when). Two chunks
/// of each biome within 8 km are made here: 4 biomes of the first generator, all 25 of the second and
/// the 2 that `land.rs` gives the third.
#[test]
fn a_generator_makes_the_land_it_always_made() {
    let blocks = game::blocks();
    let names = name_hashes(&blocks);
    let temp = tempfile::tempdir().unwrap();
    let files = land::files(temp.path());
    let made = [774, -7_489_375_462_958_107_353].map(|seed| {
        let out = GENERATORS.iter().filter(|generator| generator.out);
        let lands = out.map(|generator| {
            let (makes, place) = (generator.makes, Dimension::OVERWORLD);
            let mut world =
                TerrainWorld::made_by(makes, place, &blocks, Some(&files), seed).unwrap();
            let mut biomes: BTreeMap<u8, Vec<(i32, i32)>> = BTreeMap::new();
            for at in 0..200 * 200 {
                let (cx, cz) = (at % 200 * 5 - 500, at / 200 * 5 - 500);
                let chunks = biomes.entry(world.biome_at(cx * 16, cz * 16)).or_default();
                if chunks.len() < 2 {
                    chunks.push((cx, cz));
                }
            }
            let (x, y, z) = world.spawn_block();
            let mut land = hash(HASH_START, format!("{x} {y} {z} {biomes:?}").as_bytes());
            for &(cx, cz) in biomes.values().flatten() {
                for cell in 0..384 * 256 {
                    let (x, z) = (cx * 16 + (cell & 15), cz * 16 + (cell >> 4 & 15));
                    let state = world.block(x, (cell >> 8) - 64, z).unwrap();
                    land = hash(land, &names[state as usize].to_le_bytes());
                }
            }
            (generator.number, biomes.len(), format!("{land:016x}"))
        });
        lands.collect::<Vec<_>>()
    });
    let made = made.concat();
    assert_eq!(
        made,
        [
            (1, 4, "017e9bed5f88d373"),
            (2, 25, "adecbf74a05512d1"),
            (3, 2, "4be7e8a2f83fe21d"),
            (1, 4, "94c4bf9d8f28cbfd"),
            (2, 25, "0834b91a58dea146"),
            (3, 2, "0f329eeb68edc59d"),
        ]
        .map(|(number, biomes, land)| (number, biomes, land.to_string()))
    );
}

/// Each stage has to show in the land of `land.rs`. If it does not, the test above cannot tell that
/// it reached a generator that is out. A chunk is the same whichever chunks were made before it.
#[test]
fn a_stage_changes_the_land_and_each_chunk_stays_the_same() {
    let blocks = game::blocks();
    let temp = tempfile::tempdir().unwrap();
    let files = land::files(temp.path());
    let land = |stages: Stages, chunks: &mut dyn Iterator<Item = (i32, i32)>| {
        let (makes, place) = (Makes::Vanilla(stages), Dimension::OVERWORLD);
        let mut world = TerrainWorld::made_by(makes, place, &blocks, Some(&files), 774).unwrap();
        let mut found = BTreeMap::new();
        for (cx, cz) in chunks {
            let mut made = HASH_START;
            for cell in 0..384 * 256 {
                let (x, z) = (cx * 16 + (cell & 15), cz * 16 + (cell >> 4 & 15));
                let state = world.block(x, (cell >> 8) - 64, z).unwrap();
                made = hash(made, &state.to_le_bytes());
            }
            found.insert((cx, cz), made);
        }
        found
    };
    let chunks: Vec<(i32, i32)> = (0..64).map(|i| (i % 8 * 3 - 12, i / 8 * 3 - 12)).collect();
    let none = land(Stages::default(), &mut chunks.iter().copied());
    let surface = Stages {
        surface: 1,
        ..Stages::default()
    };
    let made = land(surface, &mut chunks.iter().copied());
    assert!(chunks.iter().all(|chunk| made[chunk] != none[chunk]));
    assert_eq!(made, land(surface, &mut chunks.iter().rev().copied()));
}

/// Pillars of eroded badlands stand on the ground that the search for the spawn point finds.
#[test]
fn a_player_does_not_start_inside_a_pillar() {
    let blocks = game::blocks();
    let temp = tempfile::tempdir().unwrap();
    let files = land::files_with(temp.path(), &[("eroded_badlands", [-1.0, 1.0])]);
    let surface = Stages {
        surface: 1,
        ..Stages::default()
    };
    let mut raised = 0;
    for seed in 0..20 {
        let world = |stages| {
            let (makes, place) = (Makes::Vanilla(stages), Dimension::OVERWORLD);
            TerrainWorld::made_by(makes, place, &blocks, Some(&files), seed).unwrap()
        };
        let mut made = world(surface);
        let (x, y, z) = made.spawn_block();
        assert_eq!(made.block(x, y, z), Some(0), "seed {seed}");
        assert_ne!(made.block(x, y - 1, z), Some(0), "seed {seed}");
        raised += i32::from(y > world(Stages::default()).spawn_block().1);
    }
    assert!(raised > 0);
}

/// A copy of the world with another generator in `world.json`, in the folder `world` of `root`.
fn with_generator(root: &Path, world: &str, format: u32, generator: Option<&str>) -> PathBuf {
    let dir = root.join("world");
    copy(&worlds().join(world), &dir);
    let path = dir.join("world.json");
    let mut meta = read_json(&path);
    meta["format"] = json!(format);
    let meta_map = meta.as_object_mut().unwrap();
    meta_map.remove("generator");
    if let Some(number) = generator {
        meta_map.insert("generator".into(), serde_json::from_str(number).unwrap());
    }
    fs::write(path, meta.to_string()).unwrap();
    dir
}

/// Everything in the folder but the lock file, which every opening writes.
fn contents(dir: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let files = files_of(dir).into_iter();
    let files = files.filter(|file| !file.ends_with("session.lock"));
    files
        .map(|file| (file.clone(), fs::read(dir.join(file)).unwrap()))
        .collect()
}

#[test]
fn each_known_generator_makes_its_own_land() {
    const FLAT: &str = "57616e38f3231bb4";
    const FIRST: &str = "4c39cd843ecb9f75";
    const SECOND: &str = "cf9b8fde5a2104ea";
    const VANILLA: &str = "f1ad4bcd4d9da60f";
    for (world, format, number, wanted, kept) in [
        ("v0.2.0-generated", 1, None, FIRST, 1),
        ("v0.2.0-generated", 1, Some("1"), FIRST, 1),
        ("v0.2.0-generated", 1, Some("2"), SECOND, 2),
        ("v0.2.0-generated", 2, Some("2"), SECOND, 2),
        ("v0.2.0-generated", 1, Some("3"), VANILLA, 3),
        ("v0.2.0-generated", 3, Some("3"), VANILLA, 3),
        ("v0.2.0-flat", 1, None, FLAT, 1),
        ("v0.2.0-flat", 1, Some("1"), FLAT, 1),
        ("v0.2.0-flat", 1, Some("2"), FLAT, 2),
    ] {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("saves");
        let dir = with_generator(&root, world, format, number);
        let server = open(&root, "world");
        let seen = look(&server, PLAYER, &[], &[], (&game::blocks(), &game::items()));
        server.shutdown().unwrap();
        let land = hash(HASH_START, seen["land"].to_string().as_bytes());
        let meta = read_json(&dir.join("world.json"));
        assert_eq!(
            (
                format!("{land:016x}").as_str(),
                &meta["generator"],
                &meta["format"]
            ),
            (wanted, &json!(kept), &json!(format)),
            "{world} with {number:?}"
        );
    }
}

/// What everything that reads the world `world` answers, `None` when it does what it should.
fn uses(saves: &SavesV774) -> [(&'static str, Option<String>); 7] {
    fn error<T, E: ToString>(result: Result<T, E>) -> Option<String> {
        result.err().map(|error| error.to_string())
    }
    let blocks = game::blocks();
    [
        ("list", error(saves.list().pop().unwrap().meta)),
        ("read", error(saves.open("world", &blocks))),
        (
            "open",
            error(saves.open_locked("world", blocks, game::items())),
        ),
        ("rename", error(saves.rename("world", "Other"))),
        ("difficulty", error(saves.set_difficulty("world", 1))),
        ("commands", error(saves.set_commands("world", true))),
        ("hardcore", error(saves.set_hardcore("world"))),
    ]
}

/// Opened with other land than its own, a world would be saved that way.
#[test]
fn an_unknown_generator_is_refused_and_the_world_stays_as_it_is() {
    const NEWER: &str = "newer Mako";
    const UNKNOWN: &str = "unknown";
    const DAMAGED: &str = "damaged";
    let mut wrong = Vec::new();
    for (world, format, number, wanted) in [
        ("v0.2.0-generated", 1, "0", UNKNOWN),
        ("v0.2.0-generated", 1, "5", NEWER),
        ("v0.2.0-generated", 2, "5", NEWER),
        ("v0.2.0-generated", 3, "5", NEWER),
        ("v0.2.0-generated", 3, "4294967295", NEWER),
        ("v0.2.0-generated", 1, "4294967296", DAMAGED),
        ("v0.2.0-generated", 1, "-1", DAMAGED),
        ("v0.2.0-generated", 1, "2.5", DAMAGED),
        ("v0.2.0-generated", 1, "\"3\"", DAMAGED),
        ("v0.2.0-generated", 1, "null", DAMAGED),
        ("v0.2.0-flat", 1, "0", UNKNOWN),
        ("v0.2.0-flat", 1, "3", UNKNOWN),
        ("v0.2.0-flat", 1, "4", UNKNOWN),
        ("v0.2.0-flat", 1, "5", NEWER),
        ("v0.2.0-flat", 3, "4294967295", NEWER),
    ] {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("saves");
        let dir = with_generator(&root, world, format, Some(number));
        let before = contents(&dir);
        let saves = SavesV774::new(Some(root));
        for (what, error) in uses(&saves) {
            if !error.as_ref().is_some_and(|error| error.contains(wanted)) {
                wrong.push(format!(
                    "{world}, format {format}, {number}, {what}: {error:?}"
                ));
            }
        }
        if contents(&dir) != before {
            wrong.push(format!("{world}, format {format}, {number}: changed"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn a_write_protected_world_is_listed_as_any_other() {
    for (number, newer) in [("2", false), ("5", true)] {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("saves");
        let dir = with_generator(&root, "v0.2.0-generated", 1, Some(number));
        let before = contents(&dir);
        let mut paths: Vec<PathBuf> = files_of(&dir).iter().map(|file| dir.join(file)).collect();
        paths.extend([dir.join("players"), dir.clone(), root.clone()]);
        let old: Vec<_> = paths
            .iter()
            .map(|path| fs::metadata(path).unwrap().permissions())
            .collect();
        for (path, old) in paths.iter().zip(&old) {
            let mut locked = old.clone();
            locked.set_readonly(true);
            fs::set_permissions(path, locked).unwrap();
        }
        let listed = SavesV774::new(Some(root)).list();
        for (path, old) in paths.iter().zip(old).rev() {
            fs::set_permissions(path, old).unwrap();
        }
        let [world] = &listed[..] else {
            panic!("{listed:?}");
        };
        assert_eq!(world.folder, "world");
        match &world.meta {
            Ok(_) => assert!(!newer, "a newer world is listed as a good one"),
            Err(error) => assert!(newer && error.contains("newer Mako"), "{error}"),
        }
        assert!(contents(&dir) == before);
        assert!(!dir.join("session.lock").exists());
    }
}

#[test]
fn a_new_world_of_each_kind_opens() {
    for switch in [false, true] {
        for kind in [WorldTypeV774::Flat, WorldTypeV774::Generated] {
            let temp = tempfile::tempdir().unwrap();
            let root = temp.path().join("saves");
            let saves = SavesV774::new(Some(root)).with_unfinished_terrain(switch);
            let (folder, made) = saves
                .create("New", 774, GameMode::Survival, kind, 1)
                .unwrap();
            let blocks = game::blocks();
            let flat = FlatBlocks::from_registry(&blocks);
            let mut target = saves.open_locked(&folder, blocks, game::items()).unwrap();
            assert_eq!(target.meta, made);
            target.vanilla = Some(land::files(temp.path()));
            let server = LocalServer::spawn_saved(ServerConfig::default(), flat, target).unwrap();
            server.shutdown().unwrap();
            assert_eq!(
                saves.list()[0].meta.as_ref().unwrap().generator,
                made.generator
            );
        }
    }
}

/// The land of a generator that is still being built may change until players get it.
#[test]
fn a_world_of_unfinished_terrain_needs_the_switch() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("saves");
    let dir = with_generator(&root, "v0.2.0-vanilla", 4, Some("4"));
    let before = contents(&dir);
    for (what, error) in uses(&SavesV774::new(Some(root))) {
        let error = error.unwrap_or_default();
        assert!(error.contains("still being built"), "{what}: {error}");
        assert!(!error.contains("MAKO_"), "{what}: {error}");
    }
    assert!(contents(&dir) == before);

    let saves = SavesV774::new(Some(dir.parent().unwrap().to_path_buf()));
    for (what, error) in uses(&saves.with_unfinished_terrain(true)) {
        assert_eq!(error, None, "{what}");
    }
    let meta = read_json(&dir.join("world.json"));
    assert_eq!(
        (&meta["format"], &meta["generator"]),
        (&json!(4), &json!(4))
    );
}
