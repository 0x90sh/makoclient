//! Blocks that take their state from the blocks around them as soon as they or their neighbour are
//! placed: fences, panes, bars, walls and strings reach to what is beside them, pale moss carpets
//! climb it, a gate between two walls is lower, half a double chest is alone again, grass turns
//! white under snow, and a note block takes the instrument of what is below or above it
//! (`placed_joins_1211.rs` and `placed_around_1211.rs`, the real client's answers next to, over and
//! under every block state). The real server answers the same when a neighbour changes or goes
//! (`1.21.11-supports`).

use mako_physics_v774::collision::{classify_block, push_block_boxes};
use mako_physics_v774::instruments::instrument_over;
use mako_physics_v774::{Aabb, Direction, is_sturdy, is_tagged, outline};
use mako_protocol::v774::play::BlockPos;
use mako_world_v774::position::outline_offset;
use mako_world_v774::{AIR, BlockRegistry, BlockState, RegistryLookups};

use super::doubled::{is_chest, partner_of};
use super::placement::{PlacementWorld, beside, turned_corner};

const SIDES: [(Direction, &str); 4] = [
    (Direction::North, "north"),
    (Direction::East, "east"),
    (Direction::South, "south"),
    (Direction::West, "west"),
];

/// What a block above has to cover, in sixteenths `[min x, max x, min z, max z]`: the arm of a wall
/// under it is tall then, in the order of `SIDES`.
const ARMS: [[i32; 4]; 4] = [[7, 9, 0, 9], [7, 16, 7, 9], [7, 9, 7, 16], [0, 9, 7, 9]];
/// The same for the post of a straight wall.
const POST: [i32; 4] = [7, 9, 7, 9];

/// What a block that looks at its neighbours is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Joined {
    WoodenFence,
    NetherBrickFence,
    Pane,
    Wall,
    String,
    Snowy,
    NoteBlock,
    Campfire,
    Chest,
    Gate,
    Carpet,
    Stairs,
    Dripstone,
}

impl Joined {
    pub(super) fn of(name: &str) -> Option<Self> {
        Some(match name {
            "nether_brick_fence" => Self::NetherBrickFence,
            "tripwire" => Self::String,
            "grass_block" | "podzol" | "mycelium" => Self::Snowy,
            "note_block" => Self::NoteBlock,
            "campfire" | "soul_campfire" => Self::Campfire,
            "pale_moss_carpet" => Self::Carpet,
            "pointed_dripstone" => Self::Dripstone,
            _ if name.ends_with("_fence") => Self::WoodenFence,
            _ if name.ends_with("glass_pane") || name.ends_with("_bars") => Self::Pane,
            _ if name.ends_with("_wall") => Self::Wall,
            _ if name.ends_with("_fence_gate") => Self::Gate,
            _ if name.ends_with("_stairs") => Self::Stairs,
            _ if is_chest(name) => Self::Chest,
            _ => return None,
        })
    }
}

/// The block at a cell, when it is known.
type Look<'a> = &'a mut dyn FnMut(BlockPos) -> Option<BlockState>;

/// These do not take a fence or a pane although their sides are full.
fn never_joins(name: &str) -> bool {
    matches!(
        name,
        "barrier" | "carved_pumpkin" | "jack_o_lantern" | "melon" | "pumpkin"
    ) || name.ends_with("shulker_box")
}

/// Whether a block of the kind `own` reaches to `other`, whose `face` looks at it.
fn reaches(registry: &BlockRegistry, own: Joined, other: BlockState, face: Direction) -> bool {
    let Some(name) = registry.short_name(other) else {
        return false;
    };
    if own == Joined::String && name == "tripwire_hook" {
        return SIDES
            .iter()
            .any(|(side, key)| *side == face && registry.property(other, "facing") == Some(key));
    }
    let alike = match own {
        Joined::Pane | Joined::Wall => {
            matches!(Joined::of(name), Some(Joined::Pane | Joined::Wall))
        }
        _ => Joined::of(name) == Some(own),
    };
    if alike || own == Joined::String {
        return alike;
    }
    if own != Joined::Pane && name.ends_with("_fence_gate") {
        let across = matches!(face, Direction::North | Direction::South);
        return registry
            .property(other, "facing")
            .is_some_and(|facing| matches!(facing, "north" | "south") != across);
    }
    !never_joins(name) && is_sturdy(registry, other, face)
}

/// Whether a pale moss carpet climbs `other`, whose `face` looks at it: a face that is full in the
/// shape that holds blocks up or in the one that stops the player, as with leaves.
fn climbed(
    registry: &BlockRegistry,
    other: BlockState,
    face: Direction,
    boxes: &mut Vec<Aabb>,
) -> bool {
    if is_sturdy(registry, other, face) {
        return true;
    }
    // Ours stops the player like a full block, but the real one holds no carpet.
    if registry.short_name(other) == Some("moving_piston") {
        return false;
    }
    boxes.clear();
    push_block_boxes(classify_block(registry, other), 0, 0, 0, boxes);
    boxes.iter().any(|b| {
        let tall = b.min_y <= 0.0 && b.max_y >= 1.0;
        let along_x = b.min_x <= 0.0 && b.max_x >= 1.0;
        let along_z = b.min_z <= 0.0 && b.max_z >= 1.0;
        match face {
            Direction::North => tall && along_x && b.min_z <= 0.0,
            Direction::South => tall && along_x && b.max_z >= 1.0,
            Direction::West => tall && along_z && b.min_x <= 0.0,
            Direction::East => tall && along_z && b.max_x >= 1.0,
            Direction::Down => along_x && along_z && b.min_y <= 0.0,
            Direction::Up => along_x && along_z && b.max_y >= 1.0,
        }
    })
}

/// The pale moss carpet `state` at `at` with the sides it climbs; a side that is tall already stays.
fn carpet(
    registry: &BlockRegistry,
    look: Look<'_>,
    (at, state): (BlockPos, BlockState),
    boxes: &mut Vec<Aabb>,
) -> BlockState {
    let mut out = state;
    for (side, key) in SIDES {
        let held = look(beside(at, side))
            .is_some_and(|other| climbed(registry, other, side.opposite(), boxes));
        let value = match (held, registry.property(state, key)) {
            (false, _) => "none",
            (true, Some("tall")) => "tall",
            (true, _) => "low",
        };
        out = registry.with_property(out, key, value).unwrap_or(out);
    }
    out
}

/// The chest `state` after `placed` came to its `side`. A half of a double chest is alone once
/// another block stands where its partner did. Beside a chest of its own kind it stays a half
/// (`chest_east`; `between`, case 132 of `1.21.11-double-chests`). A single one becomes the other
/// half of one that waits for it there (`1.21.11-supports`, `joined_by_command`; recorded for chests
/// that look north).
pub(super) fn chest(
    registry: &BlockRegistry,
    state: BlockState,
    placed: BlockState,
    side: Direction,
) -> BlockState {
    let name_of = |side: Direction| SIDES.iter().find(|(s, _)| *s == side).map(|(_, key)| *key);
    let Some(toward) = name_of(side) else {
        return state;
    };
    let alike = registry.short_name(placed) == registry.short_name(state);
    let half = match partner_of(registry, state) {
        Some(partner) if partner == toward && !alike => "single",
        None if alike
            && registry.property(placed, "facing") == registry.property(state, "facing")
            && partner_of(registry, placed) == name_of(side.opposite()) =>
        {
            match registry.property(placed, "type") {
                Some("left") => "right",
                _ => "left",
            }
        }
        _ => return state,
    };
    registry.with_property(state, "type", half).unwrap_or(state)
}

/// The boxes of the block above a wall that reach down to it: the ones to bump into, and the
/// outline, which knows the feet of a bed. Only what both cover counts. A dripstone stands beside the
/// middle of its cell, another way in each column (`above|sw|` in the recording).
struct Lid<'a> {
    solid: &'a [Aabb],
    outline: &'static [[f64; 6]],
    corner: [f64; 2],
    shift: [f64; 2],
}

impl<'a> Lid<'a> {
    fn of(
        registry: &BlockRegistry,
        above: BlockState,
        at: BlockPos,
        solid: &'a mut Vec<Aabb>,
    ) -> Self {
        solid.clear();
        push_block_boxes(classify_block(registry, above), at.x, 0, at.z, solid);
        solid.retain(|b| b.min_y <= 0.0);
        let outline = outline::of_state(registry, above).map_or(&[][..], outline::boxes);
        let name = registry.short_name(above).unwrap_or_default();
        let [x, _, z] = outline_offset(name, at.x, at.z);
        Self {
            solid,
            outline,
            corner: [f64::from(at.x), f64::from(at.z)],
            shift: [x, z],
        }
    }

    fn covers(&self, [min_x, max_x, min_z, max_z]: [i32; 4]) -> bool {
        let middle = |at: i32| (f64::from(at) + 0.5) / 16.0;
        let solid = |x: f64, z: f64| {
            let (x, z) = (x + self.corner[0], z + self.corner[1]);
            let mut boxes = self.solid.iter();
            boxes.any(|b| b.min_x < x && x < b.max_x && b.min_z < z && z < b.max_z)
        };
        let outlined = |x: f64, z: f64| {
            let (x, z) = (x - self.shift[0], z - self.shift[1]);
            let mut boxes = self.outline.iter();
            boxes.any(|b| b[1] <= 0.0 && b[0] < x && x < b[3] && b[2] < z && z < b[5])
        };
        (min_x..max_x).all(|x| {
            (min_z..max_z).all(|z| {
                let (x, z) = (middle(x), middle(z));
                solid(x, z) && outlined(x, z)
            })
        })
    }
}

/// The wall `state` that reaches to `joined` under `above`.
fn wall(
    registry: &BlockRegistry,
    tags: Option<&RegistryLookups>,
    (at, state): (BlockPos, BlockState),
    joined: [bool; 4],
    above: BlockState,
    boxes: &mut Vec<Aabb>,
) -> BlockState {
    let lid = Lid::of(registry, above, at, boxes);
    let mut tall = [false; 4];
    for (index, arm) in ARMS.into_iter().enumerate() {
        tall[index] = joined[index] && lid.covers(arm);
    }
    let [north, east, south, west] = joined;
    let straight = north == south && east == west && (north || east);
    let under_post = registry.property(above, "up") == Some("true")
        && registry.short_name(above).and_then(Joined::of) == Some(Joined::Wall);
    let up = if !straight || under_post {
        true
    } else if (tall[0] && tall[2]) || (tall[1] && tall[3]) {
        false
    } else {
        tall[0] != tall[2]
            || tall[1] != tall[3]
            || is_tagged(registry, tags, above, "wall_post_override")
            || lid.covers(POST)
    };
    let mut state = state;
    for (index, (_, key)) in SIDES.into_iter().enumerate() {
        let value = match (joined[index], tall[index]) {
            (false, _) => "none",
            (true, false) => "low",
            (true, true) => "tall",
        };
        state = registry.with_property(state, key, value).unwrap_or(state);
    }
    let up = if up { "true" } else { "false" };
    registry.with_property(state, "up", up).unwrap_or(state)
}

fn is_joined(registry: &BlockRegistry, state: BlockState, key: &str) -> bool {
    registry
        .property(state, key)
        .is_some_and(|value| !matches!(value, "false" | "none"))
}

/// What a note block plays: a head on it speaks for itself, else the block below decides.
fn instrument(registry: &BlockRegistry, below: BlockState, above: BlockState) -> &'static str {
    match registry.short_name(above) {
        Some("skeleton_skull") => "skeleton",
        Some("wither_skeleton_skull") => "wither_skeleton",
        Some("zombie_head") => "zombie",
        Some("player_head") => "custom_head",
        Some("creeper_head") => "creeper",
        Some("dragon_head") => "dragon",
        Some("piglin_head") => "piglin",
        _ => instrument_over(registry.short_name(below).unwrap_or_default()),
    }
}

/// The block at `at`, as it is after the changes in `cells`.
fn known(
    world: &mut dyn PlacementWorld,
    cells: &[(BlockPos, BlockState)],
    at: BlockPos,
) -> Option<BlockState> {
    cells
        .iter()
        .find(|(cell, _)| *cell == at)
        .map(|(_, state)| *state)
        .or_else(|| world.block(at.x, at.y, at.z))
}

/// What the real server makes of `state` at `at`, which is an `own`, after the block at `side` changed
/// (`1.21.11-supports`). For gates, stairs and carpets that is more than the client expects of them when a
/// player places something (`updated`).
pub(super) fn after_shape(
    own: Joined,
    registry: &BlockRegistry,
    tags: Option<&RegistryLookups>,
    look: Look<'_>,
    (at, state): (BlockPos, BlockState),
    side: Direction,
    boxes: &mut Vec<Aabb>,
) -> BlockState {
    match own {
        Joined::Gate => gate(registry, look, (at, state), side),
        Joined::Stairs if SIDES.iter().any(|(s, _)| *s == side) => {
            turned_corner(registry, look, (at, state))
        }
        Joined::Stairs => state,
        Joined::Carpet => climbing(registry, look, (at, state), boxes),
        _ => updated(own, registry, tags, look, (at, state), &[side], boxes),
    }
}

/// The two sides at the ends of a gate.
fn ends(registry: &BlockRegistry, gate: BlockState) -> [Direction; 2] {
    match registry.property(gate, "facing") {
        Some("north" | "south") => [Direction::East, Direction::West],
        _ => [Direction::North, Direction::South],
    }
}

/// A wall at one end is enough to make a gate lower.
fn gate(
    registry: &BlockRegistry,
    look: Look<'_>,
    (at, state): (BlockPos, BlockState),
    side: Direction,
) -> BlockState {
    let ends = ends(registry, state);
    if !ends.contains(&side) {
        return state;
    }
    let there = ends.map(|side| look(beside(at, side)));
    let is_wall =
        |there: BlockState| registry.short_name(there).and_then(Joined::of) == Some(Joined::Wall);
    let value = if there.into_iter().flatten().any(is_wall) {
        "true"
    } else if there.contains(&None) {
        return state;
    } else {
        "false"
    };
    registry
        .with_property(state, "in_wall", value)
        .unwrap_or(state)
}

/// A pale moss carpet on the ground looks at all four sides again at every change. Its side is tall only
/// under an upper part. That one only loses sides, and is gone with the last one.
///
/// Not recorded: whether a low side becomes tall when an upper part comes. It stays low here.
fn climbing(
    registry: &BlockRegistry,
    look: Look<'_>,
    (at, state): (BlockPos, BlockState),
    boxes: &mut Vec<Aabb>,
) -> BlockState {
    let is_upper = |state| registry.property(state, "bottom") == Some("false");
    let above = look(beside(at, Direction::Up)).unwrap_or(AIR);
    let climbs_on = |key: &str| {
        registry.short_name(above) == registry.short_name(state)
            && is_upper(above)
            && is_joined(registry, above, key)
    };
    let mut left = state;
    for (side, key) in SIDES {
        let Some(other) = look(beside(at, side)) else {
            continue;
        };
        let now = registry.property(state, key);
        let value = if !climbed(registry, other, side.opposite(), boxes) {
            "none"
        } else if is_upper(state) || (now == Some("tall") && climbs_on(key)) {
            continue;
        } else {
            "low"
        };
        left = registry.with_property(left, key, value).unwrap_or(left);
    }
    let bare = SIDES.iter().all(|(_, key)| !is_joined(registry, left, key));
    if is_upper(state) && bare { AIR } else { left }
}

/// `state` at `at`, which is an `own`, after the blocks at `sides` changed: its arms reach to them. The
/// block above shapes a wall in any case, and makes grass white. `boxes` is only room to work in.
pub(super) fn updated(
    own: Joined,
    registry: &BlockRegistry,
    tags: Option<&RegistryLookups>,
    look: Look<'_>,
    (at, state): (BlockPos, BlockState),
    sides: &[Direction],
    boxes: &mut Vec<Aabb>,
) -> BlockState {
    let with = |key: &str, value: &str| registry.with_property(state, key, value).unwrap_or(state);
    match own {
        Joined::Carpet => {
            let changes = match sides {
                [Direction::Down] => registry.property(state, "bottom") == Some("true"),
                [Direction::Up] => false,
                // One that hangs in the air doesn't answer (`kept|pale_moss_carpet_beside`).
                [_] => look(beside(at, Direction::Down)).is_some_and(|b| b != AIR),
                _ => true,
            };
            if changes {
                carpet(registry, look, (at, state), boxes)
            } else {
                state
            }
        }
        Joined::Chest => match sides {
            &[side] => {
                look(beside(at, side)).map_or(state, |placed| chest(registry, state, placed, side))
            }
            _ => state,
        },
        Joined::Gate => {
            if sides.len() == 1 {
                return state;
            }
            let walls = ends(registry, state).map(|side| {
                look(beside(at, side))
                    .and_then(|other| registry.short_name(other))
                    .and_then(Joined::of)
                    == Some(Joined::Wall)
            });
            if walls == [true; 2] {
                with("in_wall", "true")
            } else {
                state
            }
        }
        Joined::Snowy => {
            if !sides.contains(&Direction::Up) {
                return state;
            }
            let above = look(beside(at, Direction::Up)).unwrap_or(AIR);
            let white = matches!(
                registry.short_name(above),
                Some("snow" | "snow_block" | "powder_snow")
            );
            with("snowy", if white { "true" } else { "false" })
        }
        Joined::NoteBlock => {
            if !sides.contains(&Direction::Down) && !sides.contains(&Direction::Up) {
                return state;
            }
            let [below, above] =
                [Direction::Down, Direction::Up].map(|side| look(beside(at, side)).unwrap_or(AIR));
            with("instrument", instrument(registry, below, above))
        }
        Joined::Campfire => {
            if !sides.contains(&Direction::Down) {
                return state;
            }
            let below = look(beside(at, Direction::Down)).unwrap_or(AIR);
            let smokes = registry.short_name(below) == Some("hay_block");
            with("signal_fire", if smokes { "true" } else { "false" })
        }
        // Placing stairs works out the corners by itself.
        Joined::Stairs => state,
        // A hanging dripstone ends where something else is put under it.
        Joined::Dripstone => {
            let ends = sides == [Direction::Down]
                && registry.property(state, "vertical_direction") == Some("down")
                && look(beside(at, Direction::Down))
                    .is_some_and(|below| registry.short_name(below) != registry.short_name(state));
            if ends {
                with("thickness", "tip")
            } else {
                state
            }
        }
        Joined::WoodenFence
        | Joined::NetherBrickFence
        | Joined::Pane
        | Joined::Wall
        | Joined::String => arms(own, registry, tags, look, (at, state), sides, boxes),
    }
}

fn arms(
    own: Joined,
    registry: &BlockRegistry,
    tags: Option<&RegistryLookups>,
    look: Look<'_>,
    (at, state): (BlockPos, BlockState),
    sides: &[Direction],
    boxes: &mut Vec<Aabb>,
) -> BlockState {
    if sides == [Direction::Down] || (sides == [Direction::Up] && own != Joined::Wall) {
        return state;
    }
    let mut joined = SIDES.map(|(_, key)| is_joined(registry, state, key));
    for (index, (side, _)) in SIDES.into_iter().enumerate() {
        if sides.contains(&side)
            && let Some(other) = look(beside(at, side))
        {
            joined[index] = reaches(registry, own, other, side.opposite());
        }
    }
    if own == Joined::Wall {
        let above = look(beside(at, Direction::Up)).unwrap_or(AIR);
        return wall(registry, tags, (at, state), joined, above, boxes);
    }
    let mut state = state;
    for (index, (_, key)) in SIDES.into_iter().enumerate() {
        let value = if joined[index] { "true" } else { "false" };
        state = registry.with_property(state, key, value).unwrap_or(state);
    }
    state
}

/// So many blocks answer to one placing at most, whatever a server has built there.
const MOST: usize = 512;

/// Joins the placed cells to their neighbours and the neighbours to them. What changes shapes the
/// blocks beside and below it in turn (`1.21.11-block-place-cases`); of those above a placed block
/// only note blocks, dripstones and carpets look down.
pub(super) fn join(
    registry: &BlockRegistry,
    tags: Option<&RegistryLookups>,
    world: &mut dyn PlacementWorld,
    cells: &mut Vec<(BlockPos, BlockState)>,
) {
    const ALL: [Direction; 6] = [
        Direction::Up,
        Direction::North,
        Direction::East,
        Direction::South,
        Direction::West,
        Direction::Down,
    ];
    let placed = cells.len();
    let mut boxes = Vec::new();
    let mut turns: Vec<BlockPos> = cells.iter().map(|(at, _)| *at).collect();
    let mut index = 0;
    while index < turns.len().min(MOST) {
        let at = turns[index];
        if index < placed {
            change(
                registry,
                tags,
                world,
                cells,
                &mut turns,
                (at, Direction::Up),
                &mut boxes,
            );
            let (at, state) = cells[index];
            if let Some(own) = predicted(registry, state) {
                let look = &mut |at| known(world, cells, at);
                cells[index].1 = updated(own, registry, tags, look, (at, state), &ALL, &mut boxes);
            }
        }
        for (side, _) in SIDES {
            change(
                registry,
                tags,
                world,
                cells,
                &mut turns,
                (at, side),
                &mut boxes,
            );
        }
        change(
            registry,
            tags,
            world,
            cells,
            &mut turns,
            (at, Direction::Down),
            &mut boxes,
        );
        index += 1;
    }
}

/// What the block looks for when a player places it or something beside it. What the real client expects
/// of a campfire was not recorded, so that one waits for the server.
fn predicted(registry: &BlockRegistry, state: BlockState) -> Option<Joined> {
    let own = registry.short_name(state).and_then(Joined::of)?;
    (own != Joined::Campfire).then_some(own)
}

/// Lets the block at the `side` of `at` answer to the one there; its neighbours have their turn
/// later if it changes.
fn change(
    registry: &BlockRegistry,
    tags: Option<&RegistryLookups>,
    world: &mut dyn PlacementWorld,
    cells: &mut Vec<(BlockPos, BlockState)>,
    turns: &mut Vec<BlockPos>,
    (at, side): (BlockPos, Direction),
    boxes: &mut Vec<Aabb>,
) {
    let there = beside(at, side);
    let Some(other) = known(world, cells, there) else {
        return;
    };
    let Some(own) = predicted(registry, other) else {
        return;
    };
    let sides = [side.opposite()];
    let look = &mut |at| known(world, cells, at);
    let changed = updated(own, registry, tags, look, (there, other), &sides, boxes);
    if changed == other {
        return;
    }
    match cells.iter_mut().find(|(cell, _)| *cell == there) {
        Some(cell) => cell.1 = changed,
        None => cells.push((there, changed)),
    }
    turns.push(there);
}
