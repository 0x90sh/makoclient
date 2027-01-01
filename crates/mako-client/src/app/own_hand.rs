//! An own world with one player who uses things by hand, for the tests of what the 1.8.9 server does then.

use mako_integrated_server::{CLASSIC_FLAT, GameMode, WorldSettings, WorldType};
use mako_world::inventory::HOTBAR_START;

use super::*;

pub(super) struct OwnWorld {
    pub app: App,
    saves: Saves,
    folder: String,
    _root: tempfile::TempDir,
}

fn player_app() -> App {
    let mut app = App::new(Options {
        smoke: true,
        checker: false,
        vsync: false,
        singleplayer: false,
        connect: None,
        name: "Steve".to_string(),
        capture: None,
        session: None,
        benchmark: None,
        backends: mako_render::backend_candidates(),
        record_packets: false,
        modern: false,
        closed_versions: Vec::new(),
    });
    app.game_options = GameOptions::default();
    app.in_game = true;
    app.grabbed = true;
    app.player_name = "Steve".to_string();
    app
}

impl OwnWorld {
    /// A floor of stone in the air, with the player in the middle of its near edge.
    pub fn new(mode: GameMode) -> Self {
        let root = tempfile::tempdir().unwrap();
        let saves = Saves::new(Some(root.path().to_path_buf()));
        let settings = WorldSettings {
            game_mode: mode,
            world_type: WorldType::Flat,
            generator_options: CLASSIC_FLAT.into(),
            ..Default::default()
        };
        let (folder, _) = saves.create("By hand", 5, settings, 0).unwrap();
        let mut app = player_app();
        app.enter_world_in(&saves, &folder);
        let mut own = Self {
            app,
            saves,
            folder,
            _root: root,
        };
        for x in -4..=4 {
            for z in -4..=6 {
                own.set([x, -1, z], 1, 0);
            }
        }
        own.stand();
        own.ticks(2);
        own.app.sounds.heard.borrow_mut().clear();
        own
    }

    /// Cells count from the block the player's feet are in.
    pub fn at(&self, cell: [i32; 3]) -> [i32; 3] {
        let [x, y, z] = self.origin();
        [x + cell[0], y + cell[1], z + cell[2]]
    }

    fn origin(&self) -> [i32; 3] {
        let [x, _, z] = self.app.survival.as_ref().unwrap().spawn_cell();
        [(x >> 4) * 16 + 8, 100, (z >> 4) * 16 + 8]
    }

    pub fn stand(&mut self) {
        let [x, y, z] = self.origin().map(f64::from);
        self.app.sim.spawn(x + 0.5, y, z + 0.5, 0.0, 0.0);
        self.app.sim.player.on_ground = true;
    }

    pub fn set(&mut self, cell: [i32; 3], id: u16, meta: u8) {
        let [x, y, z] = self.at(cell);
        self.app.world.set_block(x, y, z, BlockState::new(id, meta));
    }

    pub fn block(&self, cell: [i32; 3]) -> (u16, u8) {
        let [x, y, z] = self.at(cell);
        let state = self.app.world.block(x, y, z);
        (state.id(), state.meta())
    }

    pub fn hold(&mut self, stack: Option<mako_world::ItemStack>) {
        self.app.world.inventory.set_slot(HOTBAR_START, stack);
        self.app.world.inventory.select(0);
    }

    pub fn held(&self) -> Option<&mako_world::ItemStack> {
        self.app.world.inventory.slot(HOTBAR_START)
    }

    pub fn ticks(&mut self, count: u32) {
        for _ in 0..count {
            self.app.run_physics(0.05).unwrap();
        }
    }

    /// Looks at a point, counted like a cell, and clicks it once with the right button.
    pub fn use_at(&mut self, point: [f64; 3]) {
        self.aim(point);
        self.app.use_clicks = 1;
        self.ticks(1);
        self.ticks(5);
    }

    pub fn aim(&mut self, point: [f64; 3]) {
        let origin = self.origin();
        let player = &mut self.app.sim.player;
        let eye = player.eye_position();
        let to = [0, 1, 2].map(|axis| f64::from(origin[axis]) + point[axis] - eye[axis]);
        let yaw = (-to[0]).atan2(to[2]).to_degrees() as f32;
        let pitch = -to[1].atan2(to[0].hypot(to[2])).to_degrees() as f32;
        player.set_rotation(yaw, pitch);
        player.head_yaw = yaw;
    }

    /// The sounds since the last call: name, place counted like a cell, loudness and pitch.
    pub fn heard(&self) -> Vec<(String, [f64; 3], f32, f32)> {
        let origin = self.origin().map(f64::from);
        self.app
            .sounds
            .heard
            .borrow_mut()
            .drain(..)
            .map(|(name, at, volume, pitch)| {
                let place = [0, 1, 2].map(|axis| at[axis] - origin[axis]);
                (name, place, volume, pitch)
            })
            .collect()
    }

    pub fn reopen(&mut self) {
        self.app.leave_game(Page::Title);
        self.app.wait_for_saves();
        self.app = player_app();
        self.app.enter_world_in(&self.saves, &self.folder);
        self.stand();
    }
}

/// A sound with its tick: name, place, loudness and pitch.
pub(super) type Heard = (u64, String, [f64; 3], f32, f32);

/// What the real client did and heard in the scenes of `mako-difftest/scenarios/1.8.9-hand-sounds`.
pub(super) struct Scene(serde_json::Value);

fn numbers<const N: usize>(value: &serde_json::Value) -> [f64; N] {
    std::array::from_fn(|i| value[i].as_f64().unwrap())
}

/// The floor of the scenes is at 3, the player stands at 4.
fn cell_of(value: &serde_json::Value) -> [i32; 3] {
    let [x, y, z] = numbers::<3>(value).map(|v| v as i32);
    [x, y - 4, z]
}

impl Scene {
    pub fn all(start: &str) -> Vec<Self> {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../mako-difftest/traces/1.8.9-hand-sounds.json");
        let file: serde_json::Value =
            serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        let scenes: Vec<_> = file["scenes"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|scene| scene["name"].as_str().unwrap().starts_with(start))
            .cloned()
            .map(Self)
            .collect();
        assert!(!scenes.is_empty(), "no scene {start}");
        scenes
    }

    pub fn name(&self) -> &str {
        self.0["name"].as_str().unwrap()
    }

    pub fn heard(&self) -> Vec<Heard> {
        let heard = self.0["heard"].as_array().unwrap();
        heard
            .iter()
            .map(|sound| {
                let [x, y, z] = numbers(&sound[2]);
                (
                    sound[0].as_u64().unwrap(),
                    sound[1].as_str().unwrap().to_string(),
                    [x, y - 4.0, z],
                    sound[3].as_f64().unwrap() as f32,
                    sound[4].as_f64().unwrap() as f32,
                )
            })
            .collect()
    }

    /// The blocks of the scene's three cells when it ends.
    pub fn left(&self) -> Vec<([i32; 3], (u16, u8))> {
        let last = &self.0["seen"].as_array().unwrap().last().unwrap()[1];
        let cells = self.0["probe"].as_array().unwrap();
        cells
            .iter()
            .zip(last.as_array().unwrap())
            .map(|(at, state)| {
                let [id, meta] = numbers(state);
                (cell_of(at), (id as u16, meta as u8))
            })
            .collect()
    }

    /// Our game does the same; what the player hears.
    pub fn play(&self, own: &mut OwnWorld) -> Vec<Heard> {
        for block in self.0["blocks"].as_array().unwrap() {
            let (from, to) = (cell_of(&block[0]), cell_of(&block[1]));
            let (id, meta) = (block[2].as_u64().unwrap(), block[3].as_u64().unwrap());
            for x in from[0]..=to[0] {
                for y in from[1]..=to[1] {
                    for z in from[2]..=to[2] {
                        own.set([x, y, z], id as u16, meta as u8);
                    }
                }
            }
        }
        let hand = &self.0["hand"];
        own.hold(hand["item"].as_u64().map(|item| {
            mako_world::ItemStack::new(
                item as u16,
                hand["count"].as_u64().unwrap() as u8,
                hand["damage"].as_i64().unwrap() as i16,
            )
        }));
        let player = &mut own.app.sim.player;
        player.set_rotation(0.0, self.0["pitch"].as_f64().unwrap() as f32);
        player.head_yaw = 0.0;
        own.heard();
        let clicks = self.0["clicks"].as_array().unwrap();
        let mut all = Vec::new();
        for tick in 0..self.0["ticks"].as_u64().unwrap() {
            for click in clicks.iter().filter(|click| click[0] == tick) {
                match click[1].as_str().unwrap() {
                    "V" => own.app.use_clicks = 1,
                    _ => own.app.clicks = 1,
                }
            }
            own.ticks(1);
            all.extend(
                own.heard()
                    .into_iter()
                    .filter(|sound| {
                        !sound.0.starts_with("mob.") && !sound.0.starts_with("fire.fire")
                    })
                    .map(|(name, at, volume, pitch)| (tick, name, at, volume, pitch)),
            );
        }
        all
    }

    pub fn compare(&self, ours: &[Heard]) -> Result<(), String> {
        let theirs = self.heard();
        let same = ours.len() == theirs.len()
            && ours.iter().zip(&theirs).all(|(our, their)| {
                let near = |a: f64, b: f64| (a - b).abs() < 0.01;
                // The server answers a click one or two ticks later.
                our.0.abs_diff(their.0) <= 2
                    && our.1 == their.1
                    && (0..3).all(|axis| near(our.2[axis], their.2[axis]))
                    && near(f64::from(our.3), f64::from(their.3))
                    && pitch_fits(&our.1, our.4, their.4)
            });
        if same {
            return Ok(());
        }
        Err(format!(
            "{}:\n ours {ours:?}\n real {theirs:?}",
            self.name()
        ))
    }
}

fn pitch_fits(name: &str, ours: f32, real: f32) -> bool {
    match name {
        "random.door_open" | "random.door_close" => (0.9..=1.0).contains(&ours),
        "fire.ignite" | "item.fireCharge.use" => (0.8..=1.2).contains(&ours),
        "random.fizz" => (1.8..=3.4).contains(&ours),
        // A packet keeps a pitch in steps of 1/63.
        _ => (ours - real).abs() < 1.0 / 63.0,
    }
}
