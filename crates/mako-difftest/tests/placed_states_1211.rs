//! What a placed block turns into for the way the player looks and the point that is clicked, against
//! the real client's own answers for every block item (`1.21.11-block-place-probe`).

use std::collections::{BTreeMap, HashMap};
use std::error::Error;

use mako_integrated_server::v774::{PlacementClick, PlacementWorld, predict_placement};
use mako_physics_v774::{Direction, Spot};
use mako_protocol::v774::play::BlockPos;
use mako_world_v774::{BlockRegistry, BlockState};
use serde_json::{Map, Value, json};

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

const BLOCKS: &str = include_str!("../traces/1.21.11-block-place-probe/blocks.txt");
const ITEMS: &str = include_str!("../traces/1.21.11-block-place-probe/items.txt");
const LOOKS: &str = include_str!("../traces/1.21.11-block-place-probe/looks.txt");

/// The cell the block goes into, and the cells the probe watches: it, then the ones below, above,
/// north, south, west and east.
const TARGET: [i32; 3] = [0, 6, 4];
const CELLS: [(char, [i32; 3]); 7] = [
    ('t', [0, 0, 0]),
    ('d', [0, -1, 0]),
    ('u', [0, 1, 0]),
    ('n', [0, 0, -1]),
    ('s', [0, 0, 1]),
    ('w', [-1, 0, 0]),
    ('e', [1, 0, 0]),
];

/// Every block of the game with its real state ids.
struct Game {
    registry: BlockRegistry,
    /// The default states, in block order.
    defaults: Vec<BlockState>,
    states: u32,
}

fn game() -> Result<Game> {
    let mut report = Map::new();
    let mut defaults = Vec::new();
    let mut next = 0;
    for line in BLOCKS.lines() {
        let fields: Vec<&str> = line.split('|').collect();
        let [name, properties, first, default] = fields[..] else {
            return Err(line.into());
        };
        let properties: Vec<(&str, Vec<&str>)> = properties
            .split(';')
            .filter_map(|p| p.split_once(':'))
            .map(|(key, values)| (key, values.split(',').collect()))
            .collect();
        let default: u32 = default.parse()?;
        defaults.push(default);
        next = first.parse()?;
        let count: usize = properties.iter().map(|(_, values)| values.len()).product();
        let states: Vec<Value> = (0..count)
            .map(|index| {
                let mut rest = index;
                let mut given = Map::new();
                for (key, values) in properties.iter().rev() {
                    given.insert((*key).into(), values[rest % values.len()].into());
                    rest /= values.len();
                }
                let id = next;
                next += 1;
                json!({"id": id, "default": id == default, "properties": given})
            })
            .collect();
        report.insert(format!("minecraft:{name}"), json!({ "states": states }));
    }
    let registry = BlockRegistry::from_blocks_report(Value::Object(report).to_string().as_bytes())?;
    Ok(Game {
        registry,
        defaults,
        states: next,
    })
}

const FACES: [(&str, Direction); 6] = [
    ("down", Direction::Down),
    ("up", Direction::Up),
    ("north", Direction::North),
    ("south", Direction::South),
    ("west", Direction::West),
    ("east", Direction::East),
];

fn direction(name: &str) -> Result<Direction> {
    FACES
        .iter()
        .find(|(known, _)| *known == name)
        .map(|(_, direction)| *direction)
        .ok_or_else(|| name.into())
}

/// The seven watched cells.
#[derive(Clone)]
struct Scene {
    cells: [BlockState; 7],
    air: BlockState,
}

impl Scene {
    fn index(at: [i32; 3]) -> Option<usize> {
        CELLS
            .iter()
            .position(|(_, offset)| (0..3).all(|i| at[i] == TARGET[i] + offset[i]))
    }
}

impl PlacementWorld for Scene {
    fn block(&mut self, x: i32, y: i32, z: i32) -> Option<BlockState> {
        Some(Self::index([x, y, z]).map_or(self.air, |index| self.cells[index]))
    }
}

/// One line of the record: the clicked face, whether the click goes on the block behind the target
/// instead of into it, and the angles and points it goes through.
struct Views {
    scene: Scene,
    face: Direction,
    on_block: bool,
    yaws: Vec<f32>,
    pitches: Vec<f32>,
    cursors: Vec<f64>,
}

fn views(game: &Game, name: &str) -> Result<Views> {
    let state = |name: &str| {
        game.registry
            .default_state(&format!("minecraft:{name}"))
            .ok_or("unknown block")
    };
    let air = state("air")?;
    let mut scene = Scene {
        cells: [air; 7],
        air,
    };
    let (rest, on_block) = name
        .strip_prefix("click_")
        .map_or((name, false), |rest| (rest, true));
    let (kind, face) = rest.rsplit_once('_').ok_or("face")?;
    let face = direction(face)?;
    let mut put = |side: Direction, block: BlockState| {
        let (x, y, z) = side.offset();
        if let Some(index) = CELLS.iter().position(|(_, offset)| *offset == [x, y, z]) {
            scene.cells[index] = block;
        }
    };
    match kind {
        "one" | "ties" => put(face.opposite(), state("stone")?),
        "all" | "angles" | "water" => {
            for (_, side) in FACES {
                put(side, state("stone")?);
            }
            if kind == "water" {
                put(Direction::Down, state("grass_block")?);
            }
        }
        "grass" => put(Direction::Down, state("grass_block")?),
        _ => put(
            direction(kind.strip_prefix("only_").ok_or("scene")?)?,
            state("stone")?,
        ),
    }
    if kind == "water" {
        scene.cells[0] = state("water")?;
    }
    let sixteen: Vec<f32> = (0..16u8).map(|i| f32::from(i) * 22.5 + 5.0).collect();
    let five = vec![-80.0, -30.0, 0.0, 30.0, 80.0];
    let (yaws, pitches, cursors) = match kind {
        "one" => (sixteen, five, vec![0.25, 0.75]),
        "ties" => (
            vec![10.0, 100.0, 190.0, 280.0],
            vec![20.0],
            vec![
                0.0,
                0.25,
                6.5f64.next_down() - 6.0,
                0.5,
                6.5f64.next_up() - 6.0,
                0.75,
                1.0,
            ],
        ),
        "angles" => (
            (0..128u8).map(|i| f32::from(i) * 2.8125 - 180.0).collect(),
            (0..33u8).map(|i| f32::from(i) * 5.625 - 90.0).collect(),
            vec![0.5],
        ),
        _ => (sixteen, five, vec![0.5]),
    };
    Ok(Views {
        scene,
        face,
        on_block,
        yaws,
        pitches,
        cursors,
    })
}

/// The answer in the words of the record.
fn describe(
    game: &Game,
    block: &str,
    before: &Scene,
    changes: &[(BlockPos, BlockState)],
) -> String {
    let mut after = before.clone();
    for (at, state) in changes {
        if let Some(index) = Scene::index([at.x, at.y, at.z]) {
            after.cells[index] = *state;
        }
    }
    let mut out = String::from("S");
    for ((letter, _), (old, new)) in CELLS.iter().zip(before.cells.iter().zip(&after.cells)) {
        if old == new {
            continue;
        }
        let name = game.registry.short_name(*new).unwrap_or("?");
        out.push_str(&format!(" {letter}:"));
        if game.registry.block_name(*old) != game.registry.block_name(*new) {
            out.push_str(if name == block {
                "*"
            } else if name.replace("wall_", "") == block {
                "*wall"
            } else {
                name
            });
        }
        let text = game.registry.state_name(*new).unwrap_or_default();
        if let Some(at) = text.find('[') {
            let properties = &text[at..];
            // These start at a random age.
            if name == "kelp" || name.ends_with("_vines") {
                out.push_str(&properties.replace("age=0", "age=?"));
            } else {
                out.push_str(properties);
            }
        }
    }
    out
}

fn place(
    game: &Game,
    block: &str,
    views: &Views,
    look: [f32; 2],
    point: [f64; 2],
) -> Result<String> {
    let base = game
        .registry
        .default_state(&format!("minecraft:{block}"))
        .ok_or("unknown block")?;
    let mut scene = views.scene.clone();
    let (dx, dy, dz) = views.face.offset();
    let side = if views.on_block { -1 } else { 1 };
    let on_face = |step: i32| f64::from(side * step + 1) * 0.5;
    let cursor = [
        if dx != 0 { on_face(dx) } else { point[0] },
        if dy != 0 {
            on_face(dy)
        } else if dx != 0 {
            point[0]
        } else {
            point[1]
        },
        if dz != 0 { on_face(dz) } else { point[1] },
    ];
    let [x, y, z] = TARGET;
    let target = BlockPos { x, y, z };
    let clicked = if views.on_block {
        BlockPos {
            x: x - dx,
            y: y - dy,
            z: z - dz,
        }
    } else {
        target
    };
    let hit = [
        f64::from(x) + cursor[0],
        f64::from(y) + cursor[1],
        f64::from(z) + cursor[2],
    ];
    let click = PlacementClick {
        clicked,
        target,
        face: views.face.id(),
        cursor: [
            hit[0] - f64::from(clicked.x),
            hit[1] - f64::from(clicked.y),
            hit[2] - f64::from(clicked.z),
        ],
        yaw: look[0],
        pitch: look[1],
        sneaking: false,
    };
    let stays = Spot {
        registry: &game.registry,
        tags: None,
        block_at: |x, y, z| scene.block(x, y, z),
        at: TARGET,
        light: 15..=15,
        face: views.face,
    }
    .holds(base);
    if !stays {
        return Ok("F".into());
    }
    let placement = predict_placement(&game.registry, None, &mut scene, base, click);
    Ok(placement.map_or_else(
        || "F".into(),
        |placement| describe(game, block, &views.scene, &placement.cells),
    ))
}

/// Lily pads and frogspawn are placed by the item use after the click. The others take their state
/// from the blocks around them or change those, which is not predicted yet; redstone wire is
/// (`placement_1211.rs`), by the client itself.
fn leaves_out(first_item: &str, scene: &str) -> bool {
    match first_item {
        "lily_pad" | "oak_fence" | "tuff_wall" | "pale_moss_carpet" | "note_block" | "redstone" => {
            true
        }
        "snow" | "snow_block" => scene.starts_with("grass_") || scene.starts_with("water_"),
        _ => false,
    }
}

#[test]
fn placed_blocks_turn_as_in_1_21_11() -> Result {
    let game = game()?;
    let blocks: HashMap<&str, &str> = ITEMS
        .lines()
        .filter_map(|line| {
            let mut fields = line.split('|');
            Some((fields.next()?, fields.next()?))
        })
        .collect();
    let answers: Vec<&str> = LOOKS
        .lines()
        .filter_map(|line| line.strip_prefix('='))
        .collect();
    let mut wrong: BTreeMap<String, (usize, String)> = BTreeMap::new();
    let mut items: Vec<&str> = Vec::new();
    let mut checked = 0usize;
    for line in LOOKS.lines().filter(|line| !line.starts_with('=')) {
        if let Some(names) = line.strip_prefix('@') {
            items = names.split(' ').collect();
            continue;
        }
        let mut fields = line.split('|');
        let (name, common, rest) = (
            fields.next().ok_or("scene")?,
            fields.next().ok_or("common")?,
            fields.next().ok_or("rest")?,
        );
        if leaves_out(items[0], name) {
            continue;
        }
        let views = views(&game, name)?;
        let count = views.yaws.len() * views.pitches.len() * views.cursors.len().pow(2);
        let mut expected = vec![answers[common.parse::<usize>()?]; count];
        for part in rest.split(';').filter(|part| !part.is_empty()) {
            let (answer, ranges) = part.split_once(' ').ok_or("answer")?;
            let answer = answers[answer.parse::<usize>()?];
            for range in ranges.split(',') {
                let (first, last) = range.split_once('-').unwrap_or((range, range));
                expected[first.parse()?..=last.parse()?].fill(answer);
            }
        }
        // Where every view gives the same, some of them do.
        let step = if rest.is_empty() { 13 } else { 1 };
        for index in (0..count).step_by(step) {
            let points = views.cursors.len();
            let view = index / (points * points);
            let look = [
                views.yaws[view / views.pitches.len()],
                views.pitches[view % views.pitches.len()],
            ];
            let point = [
                views.cursors[index / points % points],
                views.cursors[index % points],
            ];
            // The items of a kind take turns.
            let item = items[index / step % items.len()];
            let block = blocks.get(item).ok_or("item")?;
            let ours = place(&game, block, &views, look, point)?;
            // What cannot be planted is eaten.
            let theirs = if expected[index] == "C" {
                "F"
            } else {
                expected[index]
            };
            if ours != theirs {
                let entry = wrong
                    .entry(format!("{} {name}", items[0]))
                    .or_insert_with(|| {
                        (
                            0,
                            format!("{item} {look:?} {point:?}: ours {ours} vs real {theirs}"),
                        )
                    });
                entry.0 += 1;
            }
            checked += 1;
        }
    }
    let report: Vec<String> = wrong
        .iter()
        .map(|(what, (count, first))| format!("{what}: {count} wrong, {first}"))
        .collect();
    assert!(report.is_empty(), "{}", report.join("\n"));
    assert!(checked > 300_000, "{checked}");
    Ok(())
}
