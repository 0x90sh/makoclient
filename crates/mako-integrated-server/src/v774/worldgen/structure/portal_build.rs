//! Building a ruined portal: the template with its aged blocks, then the netherrack around it.
//!
//! Every block of 143 portals on four seeds is the one the vanilla server builds (run
//! 53206625698). The rules were read off 108 portals on three of these seeds (run 53170116238),
//! recorded with and without the structure:
//! - a portal is built in one go by the chunk that holds the middle of its box: 58 of 59 portals
//!   across a chunk border only fit that chunk's random;
//! - each block ages by its own `java.util.Random`, seeded with its position number. Crying
//!   obsidian has a first float below 0.15 (222 of 222, and 0 of 1276 plain ones); moss and the
//!   kind of stone follow from the draws in `age` without one exception in 970 blocks;
//! - the loot seed is the first long, the next int shifts the spread: 44 of 44 portals;
//! - the spread visits the columns 14 around the middle, X first. Its chance falls with the
//!   Manhattan distance;
//! - below the spread and below the portal's own netherrack it drips down: up to 8 more blocks,
//!   the best of 6 to 10. The spread starts at most 3 from the portal's bottom, the best of 2 to
//!   6;
//! - vines and leaves come last, in one walk through the box, Z slowest and X fastest.

use mako_world_v774::BlockRegistry;
use mako_world_v774::position::position_seed;

use serde_json::Value;

use super::super::noise::{JavaRandom, PerlinRandom};
use super::data::{Structure, StructureData};
use super::placement::next_float;
use super::portal::{PortalPlace, PortalStart};
use super::random::StructureRandom;
use super::shape::{join, soak, soaked};
use super::site::Site;
use super::template::TemplateState;

const CHEST: &str = "minecraft:chests/ruined_portal";
const NETHERRACK: &str = "minecraft:netherrack";
const MAGMA: &str = "minecraft:magma_block";
const LEAVES: &str = "minecraft:jungle_leaves[distance=7,persistent=true,waterlogged=false]";
const MAGMA_CHANCE: f32 = 0.07;
const SPREAD: i32 = 14;
const SPREAD_CHANCE: [f64; SPREAD as usize] = [
    1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 0.9, 0.9, 0.8, 0.7, 0.6, 0.4, 0.2,
];
const SPREAD_STEP: i32 = 3;
const DRIP: i32 = 8;
const SIDES: [&str; 4] = ["north", "east", "south", "west"];

pub struct PortalBuild<'a> {
    id: &'a str,
    start: &'a PortalStart,
    cold: bool,
    mossiness: f32,
    overgrown: bool,
    vines: bool,
}

fn plain(name: &str) -> TemplateState {
    TemplateState {
        name: name.to_owned(),
        properties: Vec::new(),
    }
}

fn with(name: &str, properties: &[(&str, &str)]) -> TemplateState {
    TemplateState {
        name: name.to_owned(),
        properties: properties
            .iter()
            .map(|&(k, v)| (k.to_owned(), v.to_owned()))
            .collect(),
    }
}

fn stairs(name: &str, side: u32, half: u32) -> TemplateState {
    with(
        name,
        &[
            ("facing", SIDES[side as usize % SIDES.len()]),
            ("half", if half == 0 { "top" } else { "bottom" }),
            ("shape", "straight"),
            ("waterlogged", "false"),
        ],
    )
}

fn slab(name: &str) -> TemplateState {
    with(name, &[("type", "bottom"), ("waterlogged", "false")])
}

fn untouched(block: Option<&str>) -> bool {
    is_air(block)
        || block.is_some_and(|b| {
            b == "minecraft:obsidian"
                || b.starts_with("minecraft:lava")
                || b.starts_with("minecraft:chest")
        })
}

fn is_air(block: Option<&str>) -> bool {
    matches!(block, Some("minecraft:air" | "minecraft:cave_air"))
}

fn leaves_above([x, y, z]: [i32; 3], site: &mut impl Site) {
    if site.block([x, y, z]) == Some(NETHERRACK) && is_air(site.block([x, y + 1, z])) {
        site.set([x, y + 1, z], LEAVES);
    }
}

/// Whether a vine can hang on this side of a block. Mud holds none: 57 of 57 in one swamp portal
/// (run 53187994905). Plants are not there yet when portals are built.
fn full_side(state: &str, side: &str) -> bool {
    let (name, properties) = state.split_once('[').unwrap_or((state, ""));
    if name.ends_with("_stairs") {
        return properties.contains(&format!("facing={side}"));
    }
    if name.ends_with("_slab") {
        return properties.contains("type=double");
    }
    ![
        "_bars", "_wall", ":chest", ":lava", ":mud", ":snow", ":water",
    ]
    .iter()
    .any(|end| name.ends_with(end))
}

fn vine([x, y, z]: [i32; 3], random: &mut StructureRandom, site: &mut impl Site) {
    let Some(state) = site.block([x, y, z]) else {
        return;
    };
    if is_air(Some(state)) || state.starts_with("minecraft:vine") {
        return;
    }
    let side = random.int(4) as usize % SIDES.len();
    let (dx, dz) = [(0, -1), (1, 0), (0, 1), (-1, 0)][side];
    let beside = [x + dx, y, z + dz];
    if !is_air(site.block(beside)) || !full_side(state, SIDES[side]) {
        return;
    }
    let back = SIDES[(side + 2) % SIDES.len()];
    let on = |name: &str| name == back;
    let text = format!(
        "minecraft:vine[east={},north={},south={},up=false,west={}]",
        on("east"),
        on("north"),
        on("south"),
        on("west")
    );
    site.set(beside, &text);
}

impl<'a> PortalBuild<'a> {
    /// `cold` tells whether it can snow where the portal stands.
    pub fn new(
        id: &'a str,
        structure: &Structure,
        start: &'a PortalStart,
        cold: bool,
    ) -> Option<Self> {
        let setup = structure.json.get("setups")?.get(start.setup)?;
        let flag = |key: &str| setup.get(key).and_then(Value::as_bool).unwrap_or(false);
        Some(Self {
            id,
            start,
            cold: cold && flag("can_be_cold"),
            mossiness: setup.get("mossiness")?.as_f64()? as f32,
            overgrown: flag("overgrown"),
            vines: flag("vines"),
        })
    }

    /// `free` gives the first free block of a column before the portal stood: above the ground, or
    /// above the water too if its last argument is set.
    pub fn build(
        &self,
        data: &StructureData,
        registry: &BlockRegistry,
        seed: i64,
        site: &mut impl Site,
        mut free: impl FnMut(i32, i32, bool) -> i32,
    ) -> Result<(), String> {
        let piece = &self.start.piece;
        let template = data.template(&piece.template)?;
        let (low, high) = piece.bounds(template.size);
        let middle = [0, 2].map(|i| low[i] + (high[i] - low[i] + 1) / 2);
        let mut random = StructureRandom::new(data, self.id, seed, middle[0] >> 4, middle[1] >> 4)
            .ok_or("the portal is not a surface structure")?;

        let mut placed = Vec::with_capacity(template.blocks.len());
        let mut chests = Vec::new();
        for (local, state) in template.states() {
            let at = piece.world(local);
            match state.name.as_str() {
                "minecraft:structure_void" | "minecraft:structure_block" | "minecraft:jigsaw" => {}
                "minecraft:air" if !self.start.air_pocket => {}
                "minecraft:air" => site.set(at, "minecraft:air"),
                _ => {
                    let aged = self.age(state, at);
                    let text = aged
                        .as_ref()
                        .unwrap_or(state)
                        .placed(piece.mirrored, piece.rotation);
                    let text = soaked(text, site.block(at));
                    site.set(at, &text);
                    placed.push(at);
                    if state.name == "minecraft:chest" {
                        chests.push((at, random.long()));
                    }
                }
            }
        }

        for (local, state) in template.jigsaws() {
            site.set(
                piece.world(local),
                &state.placed(piece.mirrored, piece.rotation),
            );
        }

        soak(site, &placed);
        join(registry, site, &placed);
        for (at, seed) in chests {
            site.loot(at, CHEST, seed);
        }

        let shift = random.int((8 - (template.size[0] + template.size[2]) / 4).max(1) as u32);
        for dx in -SPREAD..=SPREAD {
            for dz in -SPREAD..=SPREAD {
                let chance = usize::try_from(dx.abs() + dz.abs() + shift)
                    .ok()
                    .and_then(|far| SPREAD_CHANCE.get(far));
                let Some(&chance) = chance else {
                    continue;
                };
                if random.double() >= chance {
                    continue;
                }
                let (x, z) = (middle[0] + dx, middle[1] + dz);
                let y = self
                    .spread_height(free(x, z, self.start.place != PortalPlace::OnOceanFloor) - 1);
                if (y - low[1]).abs() > SPREAD_STEP || untouched(site.block([x, y, z])) {
                    continue;
                }
                self.netherrack([x, y, z], &mut random, site);
                if self.overgrown && random.float() < 0.5 {
                    leaves_above([x, y, z], site);
                }
                self.drip([x, y - 1, z], &mut random, site);
            }
        }
        for x in low[0] + 1..high[0] {
            for z in low[2] + 1..high[2] {
                if site.block([x, low[1], z]) == Some(NETHERRACK) {
                    self.drip([x, low[1] - 1, z], &mut random, site);
                }
            }
        }
        if self.vines || self.overgrown {
            self.grow(low, high, &mut random, site);
        }
        Ok(())
    }

    fn grow(
        &self,
        low: [i32; 3],
        high: [i32; 3],
        random: &mut StructureRandom,
        site: &mut impl Site,
    ) {
        for z in low[2]..=high[2] {
            for y in low[1]..=high[1] {
                for x in low[0]..=high[0] {
                    if self.vines {
                        vine([x, y, z], random, site);
                    }
                    if self.overgrown && random.float() < 0.5 {
                        leaves_above([x, y, z], site);
                    }
                }
            }
        }
    }

    fn spread_height(&self, ground: i32) -> i32 {
        match self.start.place {
            PortalPlace::OnLandSurface | PortalPlace::OnOceanFloor => ground,
            _ => ground.min(self.start.piece.position[1]),
        }
    }

    fn netherrack(&self, at: [i32; 3], random: &mut StructureRandom, site: &mut impl Site) {
        let magma = !self.cold && random.float() < MAGMA_CHANCE;
        site.set(at, if magma { MAGMA } else { NETHERRACK });
    }

    fn drip(&self, [x, mut y, z]: [i32; 3], random: &mut StructureRandom, site: &mut impl Site) {
        self.netherrack([x, y, z], random, site);
        let mut left = DRIP;
        while left > 0 && random.float() < 0.5 {
            left -= 1;
            y -= 1;
            self.netherrack([x, y, z], random, site);
        }
    }

    /// What a block of the template turned into, or `None` if it stayed.
    fn age(&self, state: &TemplateState, [x, y, z]: [i32; 3]) -> Option<TemplateState> {
        let mut random = JavaRandom::new(position_seed(x, y, z));
        let first = next_float(&mut random);
        let renamed = |name: &str| TemplateState {
            name: name.to_owned(),
            properties: state.properties.clone(),
        };
        match state.name.as_str() {
            "minecraft:obsidian" if first < 0.15 => Some(plain("minecraft:crying_obsidian")),
            "minecraft:gold_block" if first < 0.3 => Some(plain("minecraft:air")),
            "minecraft:netherrack" if !self.cold && first < MAGMA_CHANCE => Some(plain(MAGMA)),
            "minecraft:lava" if self.cold => Some(plain(NETHERRACK)),
            "minecraft:lava" if self.start.place == PortalPlace::OnOceanFloor || first < 0.2 => {
                Some(plain(MAGMA))
            }
            "minecraft:stone" | "minecraft:stone_bricks" | "minecraft:chiseled_stone_bricks"
                if first < 0.5 =>
            {
                let bare = (random.next_int(4), random.next_int(2));
                let mossy = (random.next_int(4), random.next_int(2));
                Some(
                    match (next_float(&mut random) < self.mossiness, random.next_int(2)) {
                        (false, 0) => plain("minecraft:cracked_stone_bricks"),
                        (false, _) => stairs("minecraft:stone_brick_stairs", bare.0, bare.1),
                        (true, 0) => plain("minecraft:mossy_stone_bricks"),
                        (true, _) => stairs("minecraft:mossy_stone_brick_stairs", mossy.0, mossy.1),
                    },
                )
            }
            "minecraft:stone_brick_stairs" if first < 0.5 => Some(
                match (next_float(&mut random) < self.mossiness, random.next_int(2)) {
                    (false, 0) => slab("minecraft:stone_slab"),
                    (false, _) => slab("minecraft:stone_brick_slab"),
                    (true, 0) => renamed("minecraft:mossy_stone_brick_stairs"),
                    (true, _) => slab("minecraft:mossy_stone_brick_slab"),
                },
            ),
            "minecraft:stone_slab"
            | "minecraft:smooth_stone_slab"
            | "minecraft:stone_brick_slab"
                if first < self.mossiness =>
            {
                Some(renamed("minecraft:mossy_stone_brick_slab"))
            }
            "minecraft:stone_brick_wall" if first < self.mossiness => {
                Some(renamed("minecraft:mossy_stone_brick_wall"))
            }
            _ => None,
        }
    }
}
