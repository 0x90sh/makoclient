//! What a player's body is in or on: water, lava, fire, campfires, cactus, berry bushes, magma, a
//! wall, rain, the space under the world.

use mako_physics_v774::collision::push_block_boxes;
use mako_physics_v774::{BlockPhysicsTable, Dimensions};
use mako_world_v774::{BlockRegistry, BlockState};

use super::vitals::{Surroundings, is_climbable, is_soft};
use super::world::ServerWorld;

const HALF_WIDTH: f64 = 0.3;
/// Half the width of the box a head can be stuck in (the Wiki's Suffocation: 80 % of the hitbox).
const HEAD_HALF_WIDTH: f64 = 0.24;
const SKIN: f64 = 1.0e-5;
/// The void hurts this far below the world's floor.
const VOID_DEPTH: i32 = 64;
/// How high the water of a source block or a flowing block stands.
const FULL_WATER: f64 = 8.0 / 9.0;

/// The block a player stands on is looked for this far below the feet, as for a landing: magma still
/// hurts through two layers of snow (0.125), no longer through three (0.25).
const SOLE: f64 = 0.2;
/// A berry bush pricks who moves at least this far along x or z with one movement packet. Steps of
/// 0.00299944 were free and steps of 0.00300639 were not (Oracle traces run 53189486472); this is the
/// number between them with the fewest digits.
const PRICKING_STEP: f64 = 0.003;

/// How the player has moved since the last tick.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Moves {
    /// Where the first step began.
    from: Option<[f64; 3]>,
    /// The last place where the player stood and did not sneak.
    stood: Option<[f64; 3]>,
    /// The longest way along x or z within one step, and that of the tick before: a client sends
    /// nothing in some ticks and two steps in the next.
    longest: f64,
    longest_before: f64,
}

impl Moves {
    /// One movement packet. `left` and `reached` say whether its two ends are on the ground.
    pub fn step(&mut self, from: [f64; 3], to: [f64; 3], left: bool, reached: bool, sneaks: bool) {
        self.from.get_or_insert(from);
        if !sneaks && (left || reached) {
            self.stood = Some(if reached { to } else { from });
        }
        let along = |axis: usize| (to[axis] - from[axis]).abs();
        self.longest = self.longest.max(along(0)).max(along(2));
    }

    /// Ends the tick and gives what was in it.
    pub fn take(&mut self) -> Self {
        let next = Self {
            longest_before: self.longest,
            ..Self::default()
        };
        std::mem::replace(self, next)
    }

    /// The player is on the ground at the end of the tick, with or without a step.
    pub fn stands(&mut self, at: [f64; 3]) {
        self.stood = Some(at);
    }

    fn pricks(&self) -> bool {
        self.longest.max(self.longest_before) >= PRICKING_STEP
    }
}

fn cells(from: [f64; 3], to: [f64; 3]) -> impl Iterator<Item = [i32; 3]> {
    let low = from.map(|v| v.floor() as i32);
    let high = to.map(|v| v.floor() as i32);
    (low[0]..=high[0]).flat_map(move |x| {
        (low[1]..=high[1]).flat_map(move |y| (low[2]..=high[2]).map(move |z| [x, y, z]))
    })
}

/// The height of the fluid `name` in the cell, if it holds it.
fn fluid_height(
    world: &mut ServerWorld,
    blocks: &BlockRegistry,
    [x, y, z]: [i32; 3],
    name: &str,
) -> Option<f64> {
    let state = world.block(x, y, z)?;
    let found = blocks.short_name(state)?;
    let waterlogged = name == "water"
        && (matches!(
            found,
            "bubble_column" | "seagrass" | "tall_seagrass" | "kelp" | "kelp_plant"
        ) || blocks.property(state, "waterlogged") == Some("true"));
    if found != name && !waterlogged {
        return None;
    }
    let above = world
        .block(x, y + 1, z)
        .and_then(|state| blocks.short_name(state));
    if above == Some(name) {
        return Some(1.0);
    }
    let level: u8 = blocks
        .property(state, "level")
        .and_then(|level| level.parse().ok())
        .unwrap_or(0);
    Some(if level == 0 || level >= 8 {
        FULL_WATER
    } else {
        f64::from(8 - level) / 9.0
    })
}

fn full_cube(blocks: &BlockRegistry, state: BlockState) -> bool {
    use mako_world_v774::BlockRenderClass;
    // Only plain opaque cubes: a head in a slab or a stair is left alone. In powder snow a player
    // freezes and does not suffocate (`die_frozen` of `1.21.11-hazards`).
    blocks.render_class(state) == BlockRenderClass::Opaque
        && blocks.short_name(state).is_some_and(|name| {
            ![
                "slab",
                "stairs",
                "fence",
                "wall",
                "door",
                "path",
                "farmland",
                "chest",
                "bed",
                "powder_snow",
            ]
            .iter()
            .any(|part| name.contains(part))
        })
}

fn open_to_sky(world: &mut ServerWorld, [x, y, z]: [i32; 3]) -> bool {
    !world.any_from(x, y, z, &|state| state != mako_world_v774::AIR)
}

/// Whether the point this far above `position` is in water.
pub fn water_above(
    world: &mut ServerWorld,
    blocks: &BlockRegistry,
    [x, y, z]: [f64; 3],
    height: f64,
) -> bool {
    let y = y + height;
    let cell = [x, y, z].map(|v| v.floor() as i32);
    fluid_height(world, blocks, cell, "water").is_some_and(|height| f64::from(cell[1]) + height > y)
}

/// Whether a body of this height stands in water.
pub fn touches_water(
    world: &mut ServerWorld,
    blocks: &BlockRegistry,
    [x, y, z]: [f64; 3],
    height: f64,
) -> bool {
    let from = [x - HALF_WIDTH + SKIN, y + SKIN, z - HALF_WIDTH + SKIN];
    let to = [
        x + HALF_WIDTH - SKIN,
        y + height - SKIN,
        z + HALF_WIDTH - SKIN,
    ];
    cells(from, to).any(|cell| {
        fluid_height(world, blocks, cell, "water")
            .is_some_and(|height| f64::from(cell[1]) + height > y)
    })
}

/// `size` is the one of the pose the body is in.
pub fn surroundings(
    world: &mut ServerWorld,
    blocks: &BlockRegistry,
    position: [f64; 3],
    size: Dimensions,
    raining: bool,
) -> Surroundings {
    let [x, y, z] = position;
    let (height, eye_height) = (f64::from(size.height), f64::from(size.eye_height));
    let mut around = Surroundings {
        below_world: y < f64::from(world.dimension().min_y - VOID_DEPTH),
        ..Surroundings::default()
    };
    for cell in body_cells(position, height) {
        let Some(state) = world.block(cell[0], cell[1], cell[2]) else {
            continue;
        };
        match blocks.short_name(state) {
            Some("fire") => around.in_fire = true,
            Some("soul_fire") => {
                around.in_fire = true;
                around.in_soul_fire = true;
            }
            Some("cactus") => around.on_cactus = true,
            Some("powder_snow") => around.in_powder_snow = true,
            _ => {}
        }
        if fluid_height(world, blocks, cell, "lava")
            .is_some_and(|height| f64::from(cell[1]) + height > y)
        {
            around.in_lava = true;
        }
        if fluid_height(world, blocks, cell, "water")
            .is_some_and(|height| f64::from(cell[1]) + height > y)
        {
            around.in_water = true;
        }
    }
    let eye = y + eye_height;
    around.eyes_in_water = water_above(world, blocks, position, eye_height);
    around.in_wall = cells(
        [x - HEAD_HALF_WIDTH, eye, z - HEAD_HALF_WIDTH],
        [x + HEAD_HALF_WIDTH, eye, z + HEAD_HALF_WIDTH],
    )
    .any(|[x, y, z]| {
        world
            .block(x, y, z)
            .is_some_and(|state| full_cube(blocks, state))
    });
    let head = [
        x.floor() as i32,
        (y + height).floor() as i32,
        z.floor() as i32,
    ];
    around.rained_on = raining && world.rains_at(head[0], head[2]) && open_to_sky(world, head);
    around
}

/// The cells a body of this height at `position` is in.
fn body_cells([x, y, z]: [f64; 3], height: f64) -> impl Iterator<Item = [i32; 3]> {
    cells(
        [x - HALF_WIDTH + SKIN, y + SKIN, z - HALF_WIDTH + SKIN],
        [
            x + HALF_WIDTH - SKIN,
            y + height - SKIN,
            z + HALF_WIDTH - SKIN,
        ],
    )
}

/// The powder snow a body of this height is in.
pub fn powder_snow(
    world: &mut ServerWorld,
    blocks: &BlockRegistry,
    position: [f64; 3],
    height: f64,
) -> Vec<[i32; 3]> {
    let mut is_snow = |[x, y, z]: &[i32; 3]| {
        let state = world.block(*x, *y, *z);
        state.and_then(|state| blocks.short_name(state)) == Some("powder_snow")
    };
    body_cells(position, height)
        .filter(|cell| is_snow(cell))
        .collect()
}

/// What ended a fall within a step.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Caught {
    /// As long as the body touches it nothing counts as a fall.
    ByWater,
    /// The fall begins anew with this step.
    ByBlock,
}

/// What a body of this height falls into on its way: a fast fall steps over whole cells. Of a longer
/// way than any fall has, only the end is looked at.
pub fn caught(
    world: &mut ServerWorld,
    blocks: &BlockRegistry,
    from: [f64; 3],
    to: [f64; 3],
    height: f64,
) -> Option<Caught> {
    const STRIDE: f64 = 0.5;
    const MOST_STRIDES: f64 = 32.0;
    let way = [0, 1, 2].map(|axis| to[axis] - from[axis]);
    let length = way.iter().fold(0.0_f64, |most, part| most.max(part.abs()));
    let strides = (length / STRIDE).ceil().max(1.0);
    let mut found = None;
    for stride in 0..=strides.min(MOST_STRIDES) as u32 {
        let back = f64::from(stride) / strides;
        let at = if back < 1.0 {
            [0, 1, 2].map(|axis| to[axis] - way[axis] * back)
        } else {
            from
        };
        if touches_water(world, blocks, at, height) {
            return Some(Caught::ByWater);
        }
        if found.is_some() {
            continue;
        }
        let mut is = |[x, y, z]: [i32; 3], what: fn(&str) -> bool| {
            let state = world.block(x, y, z);
            state
                .and_then(|state| blocks.block_name(state))
                .is_some_and(what)
        };
        if is(at.map(|v| v.floor() as i32), is_climbable)
            || body_cells(at, height).any(|cell| is(cell, is_soft))
        {
            found = Some(Caught::ByBlock);
        }
    }
    found
}

/// What hurts by how the player moved: magma, campfires and berry bushes.
pub fn touched(
    world: &mut ServerWorld,
    blocks: &BlockRegistry,
    table: &BlockPhysicsTable,
    position: [f64; 3],
    size: Dimensions,
    moves: &Moves,
    around: &mut Surroundings,
) {
    let height = f64::from(size.height);
    // Who jumps out of a campfire was in it: the scene `campfire_jump`.
    let begun = moves.from.into_iter();
    for [x, y, z] in begun.flat_map(|from| body_cells(from, height)) {
        if let Some(state) = world.block(x, y, z) {
            around.campfire(blocks, state);
        }
    }
    for [x, y, z] in body_cells(position, height) {
        let Some(state) = world.block(x, y, z) else {
            continue;
        };
        around.campfire(blocks, state);
        around.in_bush |= moves.pricks()
            && blocks.short_name(state) == Some("sweet_berry_bush")
            && blocks.property(state, "age") != Some("0");
    }
    around.on_magma = moves
        .stood
        .is_some_and(|at| stands_on_magma(world, blocks, table, at));
}

/// Whether magma carries a player who stands at this place. That is the block under the middle, or
/// when nothing there carries, the nearest one under an edge.
fn stands_on_magma(
    world: &mut ServerWorld,
    blocks: &BlockRegistry,
    table: &BlockPhysicsTable,
    [x, y, z]: [f64; 3],
) -> bool {
    let (half, sole) = (HALF_WIDTH - SKIN, y - SOLE);
    let under = || cells([x - half, sole, z - half], [x + half, sole, z + half]);
    let is_magma = |state| blocks.short_name(state) == Some("magma_block");
    // Nearly nobody stands near magma, and the shapes cost more than the names.
    if !under().any(|[x, y, z]| world.block(x, y, z).is_some_and(is_magma)) {
        return false;
    }
    let middle = [x, z].map(|v| v.floor() as i32);
    let mut boxes = Vec::new();
    let mut nearest: Option<(f64, BlockState)> = None;
    for [cx, cy, cz] in under() {
        let Some(state) = world.block(cx, cy, cz) else {
            continue;
        };
        boxes.clear();
        push_block_boxes(table.get(blocks, state), cx, cy, cz, &mut boxes);
        if !boxes.iter().any(|b| (sole..=y + SKIN).contains(&b.max_y)) {
            continue;
        }
        if [cx, cz] == middle {
            return is_magma(state);
        }
        let away = (f64::from(cx) + 0.5 - x).powi(2) + (f64::from(cz) + 0.5 - z).powi(2);
        if nearest.is_none_or(|(best, _)| away < best) {
            nearest = Some((away, state));
        }
    }
    nearest.is_some_and(|(_, state)| is_magma(state))
}
