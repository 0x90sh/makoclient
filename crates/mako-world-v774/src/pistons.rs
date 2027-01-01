//! What a piston does to the client's own blocks. The server says only that a piston moves (a Block
//! Event); the client works out which blocks go along, and the block updates that follow a few ticks
//! later settle them. The rules come from what the real client did in `1.21.11-pistons` and
//! `1.21.11-pistons-more`.

use crate::registry::BlockRegistry;
use crate::{AIR, BlockState, World};

/// The most blocks a piston moves.
pub const PUSH_LIMIT: usize = 12;
/// How far a moving block gets in a tick.
pub const STEP: f32 = 0.5;
/// The tick in which the client puts a moved block down when no block update did it before.
const ARRIVES: u8 = 8;
/// The event that lets a piston go out.
const EXTEND: u8 = 0;
/// The event that lets a piston go back without pulling a block.
const DROP: u8 = 2;

const WAYS: [(&str, [i32; 3]); 6] = [
    ("down", [0, -1, 0]),
    ("up", [0, 1, 0]),
    ("north", [0, 0, -1]),
    ("south", [0, 0, 1]),
    ("west", [-1, 0, 0]),
    ("east", [1, 0, 0]),
];

/// What a piston does to a block (`piston-probe.json`, every state of every block).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mobility {
    Moves,
    /// Pushed, but neither pulled nor taken along by slime and honey.
    PushOnly,
    /// Gives way to whatever is pushed into it.
    Breaks,
    /// Keeps the piston in.
    Stays,
}

const STAYS: &[&str] = &[
    "anvil",
    "barrel",
    "barrier",
    "beacon",
    "bedrock",
    "bee_nest",
    "beehive",
    "blast_furnace",
    "brewing_stand",
    "calibrated_sculk_sensor",
    "campfire",
    "chain_command_block",
    "chipped_anvil",
    "chiseled_bookshelf",
    "command_block",
    "conduit",
    "crafter",
    "creaking_heart",
    "crying_obsidian",
    "damaged_anvil",
    "daylight_detector",
    "dispenser",
    "dropper",
    "enchanting_table",
    "end_gateway",
    "end_portal",
    "end_portal_frame",
    "furnace",
    "grindstone",
    "hopper",
    "jigsaw",
    "jukebox",
    "lectern",
    "light",
    "lodestone",
    "moving_piston",
    "nether_portal",
    "obsidian",
    "piston_head",
    "reinforced_deepslate",
    "repeating_command_block",
    "respawn_anchor",
    "sculk_catalyst",
    "sculk_sensor",
    "sculk_shrieker",
    "smoker",
    "soul_campfire",
    "spawner",
    "structure_block",
    "test_block",
    "test_instance_block",
    "trial_spawner",
    "vault",
];
const STAYS_ENDS: &[&str] = &["_shelf", "_sign", "_banner", "chest"];

const BREAKS: &[&str] = &[
    "allium",
    "amethyst_cluster",
    "attached_melon_stem",
    "attached_pumpkin_stem",
    "azalea",
    "azure_bluet",
    "bamboo",
    "beetroots",
    "bell",
    "big_dripleaf",
    "big_dripleaf_stem",
    "blue_orchid",
    "bubble_column",
    "budding_amethyst",
    "bush",
    "cactus",
    "cactus_flower",
    "cake",
    "candle",
    "candle_cake",
    "carrots",
    "carved_pumpkin",
    "cave_vines",
    "cave_vines_plant",
    "chorus_flower",
    "chorus_plant",
    "cobweb",
    "cocoa",
    "comparator",
    "cornflower",
    "crimson_fungus",
    "crimson_roots",
    "dandelion",
    "dead_bush",
    "decorated_pot",
    "dragon_egg",
    "fern",
    "fire",
    "firefly_bush",
    "flower_pot",
    "flowering_azalea",
    "frogspawn",
    "glow_lichen",
    "hanging_roots",
    "jack_o_lantern",
    "kelp",
    "kelp_plant",
    "ladder",
    "lantern",
    "large_fern",
    "lava",
    "leaf_litter",
    "lever",
    "lilac",
    "lily_of_the_valley",
    "lily_pad",
    "mangrove_propagule",
    "melon",
    "melon_stem",
    "moss_block",
    "moss_carpet",
    "nether_sprouts",
    "nether_wart",
    "oxeye_daisy",
    "pale_hanging_moss",
    "pale_moss_block",
    "pale_moss_carpet",
    "peony",
    "pink_petals",
    "pitcher_crop",
    "pitcher_plant",
    "pointed_dripstone",
    "poppy",
    "potatoes",
    "pumpkin",
    "pumpkin_stem",
    "red_mushroom",
    "brown_mushroom",
    "redstone_wire",
    "repeater",
    "resin_clump",
    "rose_bush",
    "scaffolding",
    "sculk_vein",
    "sea_pickle",
    "seagrass",
    "short_dry_grass",
    "short_grass",
    "shulker_box",
    "small_dripleaf",
    "snow",
    "soul_fire",
    "spore_blossom",
    "structure_void",
    "sugar_cane",
    "sunflower",
    "suspicious_gravel",
    "suspicious_sand",
    "sweet_berry_bush",
    "tall_dry_grass",
    "tall_grass",
    "tall_seagrass",
    "torch",
    "torchflower",
    "torchflower_crop",
    "tripwire",
    "tripwire_hook",
    "turtle_egg",
    "twisting_vines",
    "twisting_vines_plant",
    "vine",
    "warped_fungus",
    "warped_roots",
    "water",
    "weeping_vines",
    "weeping_vines_plant",
    "wheat",
    "wildflowers",
    "wither_rose",
];
const BREAKS_ENDS: &[&str] = &[
    "_amethyst_bud",
    "_bed",
    "_button",
    "_candle",
    "_candle_cake",
    "_coral",
    "_coral_fan",
    "_coral_wall_fan",
    "_door",
    "_eyeblossom",
    "_golem_statue",
    "_head",
    "_leaves",
    "_pressure_plate",
    "_sapling",
    "_shulker_box",
    "_skull",
    "_torch",
    "_tulip",
    "copper_lantern",
    "soul_lantern",
];

pub fn mobility(registry: &BlockRegistry, state: BlockState) -> Mobility {
    let Some(name) = registry.short_name(state) else {
        return Mobility::Stays;
    };
    let ends = |list: &[&str]| list.iter().any(|end| name.ends_with(end));
    if matches!(name, "piston" | "sticky_piston") {
        return if registry.property(state, "extended") == Some("true") {
            Mobility::Stays
        } else {
            Mobility::Moves
        };
    }
    if STAYS.contains(&name) || ends(STAYS_ENDS) {
        return Mobility::Stays;
    }
    if name.ends_with("_glazed_terracotta") {
        return Mobility::PushOnly;
    }
    let breaks = registry.is_air(state)
        || BREAKS.contains(&name)
        || name.starts_with("potted_")
        || ends(BREAKS_ENDS) && !name.starts_with("dead_");
    if breaks {
        Mobility::Breaks
    } else {
        Mobility::Moves
    }
}

/// A block on its way into the cell `at`, which holds a `moving_piston` until it is there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MovingBlock {
    pub at: [i32; 3],
    /// The block that will be there.
    pub state: BlockState,
    /// The way it goes, one block along one axis.
    pub way: [i32; 3],
    /// Pushed by a piston that goes out, not pulled by one that goes back.
    pub extending: bool,
    /// Set for the head of a piston that goes out and for a whole piston that goes back.
    pub piston: Option<PistonParts>,
    ticks: u8,
}

/// The states a piston shows on its way.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PistonParts {
    head: BlockState,
    /// The head whose arm does not reach out behind it.
    short_head: BlockState,
    /// The piston without its head, where it goes back.
    base: Option<BlockState>,
}

/// One block of what is seen of a moving block, and touched.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Piece {
    pub state: BlockState,
    /// Where it is, from the cell the moving block goes to.
    pub offset: [f32; 3],
    /// The cell whose light it has.
    pub lit_at: [i32; 3],
    /// It is on its way, unlike the base of a piston that goes back.
    pub slides: bool,
}

impl MovingBlock {
    /// How far it is after the last tick, from 0 to 1.
    pub fn progress(&self) -> f32 {
        (f32::from(self.ticks) * STEP).min(1.0)
    }

    /// How far it is drawn `partial` ticks after the last one.
    pub fn progress_at(&self, partial: f32) -> f32 {
        let before = (f32::from(self.ticks.saturating_sub(1)) * STEP).min(1.0);
        before + (self.progress() - before) * partial
    }

    /// The blocks to draw and to collide with once `progress` of the way is done. The arm of a
    /// head is short as long as the head is within half a block of the piston.
    pub fn pieces(&self, progress: f32) -> impl Iterator<Item = Piece> {
        let state = self.piston.map_or(self.state, |parts| {
            let near = if self.extending {
                progress <= 0.5
            } else {
                progress >= 0.5
            };
            if near { parts.short_head } else { parts.head }
        });
        let sliding = Piece {
            state,
            offset: self.way.map(|axis| axis as f32 * (progress - 1.0)),
            lit_at: step(self.at, self.way.map(|axis| -axis)),
            slides: true,
        };
        let base = self.piston.and_then(|parts| parts.base).map(|state| Piece {
            state,
            offset: [0.0; 3],
            lit_at: self.at,
            slides: false,
        });
        base.into_iter().chain([sliding])
    }
}

fn step(at: [i32; 3], way: [i32; 3]) -> [i32; 3] {
    [at[0] + way[0], at[1] + way[1], at[2] + way[2]]
}

/// The blocks a piston takes along, with their states, and the ones that give way.
#[derive(Default)]
struct Plan {
    moved: Vec<([i32; 3], BlockState)>,
    crushed: Vec<[i32; 3]>,
}

/// What a plan is made for. The piston itself never goes along, and the cell its head leaves is free.
struct Pushing<'a> {
    registry: &'a BlockRegistry,
    piston: [i32; 3],
    freed: Option<[i32; 3]>,
    way: [i32; 3],
}

impl Pushing<'_> {
    /// Whether slime or honey at one block takes a block beside it along.
    fn sticks(&self, sticky: &str, beside: BlockState) -> bool {
        let name = self.registry.short_name(beside).unwrap_or_default();
        mobility(self.registry, beside) == Mobility::Moves
            && !matches!(
                (sticky, name),
                ("slime_block", "honey_block") | ("honey_block", "slime_block")
            )
    }
}

impl World {
    /// The blocks on their way, in the order they were set off.
    pub fn moving_blocks(&self) -> &[MovingBlock] {
        &self.moving
    }

    pub fn moving_block(&self, at: [i32; 3]) -> Option<&MovingBlock> {
        self.moving.iter().find(|block| block.at == at)
    }

    /// Lets the moving block at `index` go on for a tick, and puts it down when it stood in its
    /// cell long enough without a block update. Returns whether it is still moving.
    pub fn step_moving_block(&mut self, index: usize, changed: &mut Vec<[i32; 3]>) -> bool {
        let Some(block) = self.moving.get_mut(index) else {
            return false;
        };
        block.ticks += 1;
        if block.ticks < ARRIVES {
            return true;
        }
        let (at, state) = (block.at, block.state);
        self.moving.remove(index);
        self.replace(at, state, changed);
        false
    }

    /// What a Block Event does at a piston, before the player's tick. The cells it changed join
    /// `changed`; returns whether the piston moved.
    pub fn piston_event(
        &mut self,
        registry: &BlockRegistry,
        at: [i32; 3],
        event: u8,
        changed: &mut Vec<[i32; 3]>,
    ) -> bool {
        self.run_piston(registry, at, event, changed).is_some()
    }

    fn run_piston(
        &mut self,
        registry: &BlockRegistry,
        at: [i32; 3],
        event: u8,
        changed: &mut Vec<[i32; 3]>,
    ) -> Option<()> {
        let base = self.block(at[0], at[1], at[2])?;
        let (sticky, kind) = match registry.short_name(base)? {
            "piston" => (false, "normal"),
            "sticky_piston" => (true, "sticky"),
            _ => return None,
        };
        let facing = registry.property(base, "facing")?;
        let out = WAYS.iter().find(|(name, _)| *name == facing)?.1;
        let state = |name: &str, properties: &[(&str, &str)]| {
            registry.with_properties(registry.default_state(name)?, properties)
        };
        let carrier = state("moving_piston", &[("facing", facing), ("type", "normal")])?;
        let piston_carrier = state("moving_piston", &[("facing", facing), ("type", kind)])?;
        let head = |short: &str| {
            let look = [("facing", facing), ("short", short), ("type", kind)];
            state("piston_head", &look)
        };
        let (head, short_head) = (head("false")?, head("true")?);
        let extended = registry.with_property(base, "extended", "true")?;
        let front = step(at, out);
        if event == EXTEND {
            let parts = PistonParts {
                head,
                short_head,
                base: None,
            };
            let plan = self.plan(
                &Pushing {
                    registry,
                    piston: at,
                    freed: None,
                    way: out,
                },
                front,
            )?;
            self.set_off(&plan, out, true, carrier, changed);
            let moving = MovingBlock {
                at: front,
                state: head,
                way: out,
                extending: true,
                piston: Some(parts),
                ticks: 0,
            };
            self.set_off_one(moving, piston_carrier, changed);
            self.replace(at, extended, changed);
            return Some(());
        }
        let retracted = registry.with_property(base, "extended", "false")?;
        let back = out.map(|axis| -axis);
        let second = step(front, out);
        // A block that is still on its way out is put down there and not pulled.
        let late = self
            .moving_block(second)
            .copied()
            .filter(|block| sticky && block.extending && block.way == out);
        let plan = if let Some(block) = late {
            self.replace(second, block.state, changed);
            None
        } else if sticky && event != DROP {
            let pushing = Pushing {
                registry,
                piston: at,
                freed: Some(front),
                way: back,
            };
            self.block(second[0], second[1], second[2])
                .filter(|&state| mobility(registry, state) == Mobility::Moves)
                .and_then(|_| self.plan(&pushing, second))
        } else {
            None
        };
        let moving = MovingBlock {
            at,
            state: retracted,
            way: back,
            extending: false,
            piston: Some(PistonParts {
                head,
                short_head,
                base: Some(extended),
            }),
            ticks: 0,
        };
        self.set_off_one(moving, piston_carrier, changed);
        self.replace(front, AIR, changed);
        if let Some(plan) = plan {
            self.set_off(&plan, back, false, carrier, changed);
        }
        Some(())
    }

    /// The blocks that go along when something is pushed into `start`, or `start` is pulled.
    /// `None` when one of them can't move or there are too many.
    fn plan(&self, pushing: &Pushing<'_>, start: [i32; 3]) -> Option<Plan> {
        let mut plan = Plan::default();
        let mut ahead = vec![start];
        while let Some(at) = ahead.pop() {
            if Some(at) == pushing.freed || plan.moved.iter().any(|(moved, _)| *moved == at) {
                continue;
            }
            if at == pushing.piston {
                return None;
            }
            let state = self.block(at[0], at[1], at[2])?;
            if pushing.registry.is_air(state) {
                continue;
            }
            match mobility(pushing.registry, state) {
                Mobility::Stays => return None,
                Mobility::Breaks => {
                    plan.crushed.push(at);
                    continue;
                }
                Mobility::Moves | Mobility::PushOnly => {}
            }
            if plan.moved.len() == PUSH_LIMIT {
                return None;
            }
            plan.moved.push((at, state));
            ahead.push(step(at, pushing.way));
            let name = pushing.registry.short_name(state).unwrap_or_default();
            if !matches!(name, "slime_block" | "honey_block") {
                continue;
            }
            for (_, side) in WAYS {
                let beside = step(at, side);
                if side != pushing.way
                    && beside != pushing.piston
                    && self
                        .block(beside[0], beside[1], beside[2])
                        .is_some_and(|state| pushing.sticks(name, state))
                {
                    ahead.push(beside);
                }
            }
        }
        Some(plan)
    }

    fn set_off(
        &mut self,
        plan: &Plan,
        way: [i32; 3],
        extending: bool,
        carrier: BlockState,
        changed: &mut Vec<[i32; 3]>,
    ) {
        for &at in &plan.crushed {
            self.replace(at, AIR, changed);
        }
        for &(at, _) in &plan.moved {
            self.replace(at, AIR, changed);
        }
        for &(from, state) in &plan.moved {
            let moving = MovingBlock {
                at: step(from, way),
                state,
                way,
                extending,
                piston: None,
                ticks: 0,
            };
            self.set_off_one(moving, carrier, changed);
        }
    }

    fn set_off_one(
        &mut self,
        block: MovingBlock,
        carrier: BlockState,
        changed: &mut Vec<[i32; 3]>,
    ) {
        if self.replace(block.at, carrier, changed) {
            self.moving.push(block);
        }
    }

    fn replace(&mut self, at: [i32; 3], state: BlockState, changed: &mut Vec<[i32; 3]>) -> bool {
        let done = self.set_block(at[0], at[1], at[2], state);
        if done {
            changed.push(at);
        }
        done
    }
}

/// The rest is checked against the real client's blocks in every tick (`pvp_1211` in
/// `mako-difftest`).
#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::{BiomeSection, Column, Dimension, LightSection, Section};

    const PISTON: [i32; 3] = [1, 70, 1];

    /// The blocks the tests use, with every state of the piston's parts.
    fn registry() -> BlockRegistry {
        let mut report = serde_json::Map::new();
        let mut next = 0;
        let mut add = |name: &str, states: Vec<Value>| {
            let states: Vec<Value> = states
                .into_iter()
                .enumerate()
                .map(|(index, properties)| {
                    next += 1;
                    json!({"id": next - 1, "default": index == 0, "properties": properties})
                })
                .collect();
            report.insert(format!("minecraft:{name}"), json!({"states": states}));
        };
        for name in ["air", "stone", "obsidian", "torch"] {
            add(name, vec![json!({})]);
        }
        let facings = || WAYS.iter().map(|(name, _)| *name);
        for name in ["piston", "sticky_piston"] {
            let states = facings().flat_map(|facing| {
                ["false", "true"].map(|out| json!({"facing": facing, "extended": out}))
            });
            add(name, states.collect());
        }
        for name in ["piston_head", "moving_piston"] {
            let states = facings().flat_map(|facing| {
                ["normal", "sticky"].into_iter().flat_map(move |kind| {
                    let shorts: &[&str] = if name == "piston_head" {
                        &["false", "true"]
                    } else {
                        &[""]
                    };
                    shorts.iter().map(move |short| {
                        let mut look = json!({"facing": facing, "type": kind});
                        if !short.is_empty() {
                            look["short"] = json!(short);
                        }
                        look
                    })
                })
            });
            add(name, states.collect());
        }
        BlockRegistry::from_blocks_report(Value::Object(report).to_string().as_bytes()).unwrap()
    }

    /// An empty column with a piston that points east and `row` in front of it.
    fn scene(registry: &BlockRegistry, row: &[&str]) -> World {
        let dimension = Dimension::OVERWORLD;
        let mut world = World::new(dimension);
        world.insert_column(
            0,
            0,
            Column {
                sections: vec![Section::Uniform(AIR); dimension.sections()],
                biomes: vec![BiomeSection::Uniform(0); dimension.sections()],
                sky_light: vec![LightSection::Uniform(0); dimension.light_sections()],
                block_light: vec![LightSection::Uniform(0); dimension.light_sections()],
                block_entities: Default::default(),
            },
        );
        let piston = registry.default_state("piston").unwrap();
        let piston = registry.with_property(piston, "facing", "east").unwrap();
        let [x, y, z] = PISTON;
        assert!(world.set_block(x, y, z, piston));
        for (at, name) in (x + 1..).zip(row) {
            assert!(world.set_block(at, y, z, registry.default_state(name).unwrap()));
        }
        world
    }

    fn name_at(world: &World, registry: &BlockRegistry, x: i32) -> String {
        let state = world.block(x, PISTON[1], PISTON[2]).unwrap();
        registry.short_name(state).unwrap().to_owned()
    }

    #[test]
    fn a_piston_moves_twelve_blocks_and_no_obsidian() {
        let registry = registry();
        let mut row = vec!["stone"; PUSH_LIMIT];
        let mut world = scene(&registry, &row);
        assert!(world.piston_event(&registry, PISTON, EXTEND, &mut Vec::new()));
        assert_eq!(world.moving_blocks().len(), PUSH_LIMIT + 1);

        row.push("torch");
        let mut world = scene(&registry, &row);
        assert!(world.piston_event(&registry, PISTON, EXTEND, &mut Vec::new()));

        for last in ["stone", "obsidian"] {
            row[PUSH_LIMIT] = last;
            let mut world = scene(&registry, &row);
            let mut changed = Vec::new();
            assert!(!world.piston_event(&registry, PISTON, EXTEND, &mut changed));
            assert!(world.moving_blocks().is_empty() && changed.is_empty());
        }
    }

    /// Without a block update nothing stays under way for good.
    #[test]
    fn moved_blocks_are_put_down_when_no_update_comes() {
        let registry = registry();
        let mut world = scene(&registry, &["stone"]);
        assert!(world.piston_event(&registry, PISTON, EXTEND, &mut Vec::new()));
        for tick in 1..=ARRIVES {
            assert_eq!(world.moving_blocks().len(), 2, "tick {tick}");
            assert_eq!(name_at(&world, &registry, 3), "moving_piston");
            let mut index = 0;
            while index < world.moving_blocks().len() {
                index += usize::from(world.step_moving_block(index, &mut Vec::new()));
            }
        }
        assert!(world.moving_blocks().is_empty());
        assert_eq!(name_at(&world, &registry, 2), "piston_head");
        assert_eq!(name_at(&world, &registry, 3), "stone");
    }

    #[test]
    fn an_update_or_an_unload_ends_the_way() {
        let registry = registry();
        let stone = registry.default_state("stone").unwrap();
        let mut world = scene(&registry, &["stone"]);
        assert!(world.piston_event(&registry, PISTON, EXTEND, &mut Vec::new()));
        world.set_block(3, PISTON[1], PISTON[2], stone);
        assert!(world.moving_block([3, PISTON[1], PISTON[2]]).is_none());
        assert_eq!(world.moving_blocks().len(), 1);
        world.unload(0, 0);
        assert!(world.moving_blocks().is_empty());
    }
}
