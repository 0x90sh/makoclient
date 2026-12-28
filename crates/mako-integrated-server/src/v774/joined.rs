//! Blocks that take their state from the blocks around them as soon as they or their neighbour are
//! placed: fences, panes, bars, walls, tripwire, pale moss carpets, note blocks and grass under
//! snow (`placed_joins_1211.rs` and `placed_around_1211.rs`).

use mako_physics_v774::{Direction, classify_block, is_sturdy, push_block_boxes};
use mako_protocol::v774::play::BlockPos;
use mako_world_v774::{BlockRegistry, BlockState};

use super::around;
use super::doubled::{is_chest, partner_of};
use super::placement::{PlacementWorld, beside};

const SIDES: [(Direction, &str); 4] = [
    (Direction::North, "north"),
    (Direction::East, "east"),
    (Direction::South, "south"),
    (Direction::West, "west"),
];

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    WoodenFence,
    NetherBrickFence,
    Pane,
    Wall,
    Tripwire,
    Carpet,
    NoteBlock,
    Soil,
    Chest,
}

fn kind(name: &str) -> Option<Kind> {
    Some(match name {
        "nether_brick_fence" => Kind::NetherBrickFence,
        "tripwire" => Kind::Tripwire,
        "pale_moss_carpet" => Kind::Carpet,
        "note_block" => Kind::NoteBlock,
        "grass_block" | "podzol" | "mycelium" => Kind::Soil,
        _ if is_chest(name) => Kind::Chest,
        _ if name.ends_with("_fence") => Kind::WoodenFence,
        _ if name.ends_with("glass_pane") || name.ends_with("_bars") => Kind::Pane,
        _ if name.ends_with("_wall") => Kind::Wall,
        _ => return None,
    })
}

/// These do not take a fence, a pane or a wall although their sides are full.
fn never_joins(name: &str) -> bool {
    matches!(
        name,
        "barrier" | "carved_pumpkin" | "jack_o_lantern" | "melon" | "pumpkin"
    ) || name.ends_with("shulker_box")
}

/// Whether a fence, pane or wall reaches to `other`, whose `face` looks at it.
fn reaches(registry: &BlockRegistry, own: Kind, other: BlockState, face: Direction) -> bool {
    let Some(name) = registry.short_name(other) else {
        return false;
    };
    let theirs = kind(name);
    if theirs == Some(own) {
        return true;
    }
    match own {
        Kind::Pane if theirs == Some(Kind::Wall) => return true,
        Kind::Wall if theirs == Some(Kind::Pane) => return true,
        Kind::WoodenFence | Kind::NetherBrickFence | Kind::Wall
            if name.ends_with("_fence_gate") =>
        {
            let across = matches!(face, Direction::North | Direction::South);
            return registry
                .property(other, "facing")
                .is_some_and(|facing| matches!(facing, "north" | "south") != across);
        }
        _ => {}
    }
    !never_joins(name) && is_sturdy(registry, other, face)
}

/// Whether a pale moss carpet climbs `other`, whose `face` looks at it: a face that is full in the
/// shape that holds blocks up or in the one that stops the player, as with leaves.
fn climbed(registry: &BlockRegistry, other: BlockState, face: Direction) -> bool {
    if is_sturdy(registry, other, face) {
        return true;
    }
    // Ours stops the player like a full block, but the real one holds no carpet.
    if registry.short_name(other) == Some("moving_piston") {
        return false;
    }
    let mut boxes = Vec::new();
    push_block_boxes(classify_block(registry, other), 0, 0, 0, &mut boxes);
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

/// Whether tripwire reaches to `other` on its side `side`.
fn strung(registry: &BlockRegistry, other: BlockState, side: Direction) -> bool {
    match registry.short_name(other) {
        Some("tripwire") => true,
        Some("tripwire_hook") => {
            registry.property(other, "facing") == Some(toward(side.opposite()))
        }
        _ => false,
    }
}

fn toward(side: Direction) -> &'static str {
    SIDES
        .iter()
        .find(|(direction, _)| *direction == side)
        .map_or("north", |(_, name)| name)
}

fn head_instrument(name: &str) -> Option<&'static str> {
    Some(match name {
        "skeleton_skull" => "skeleton",
        "wither_skeleton_skull" => "wither_skeleton",
        "zombie_head" => "zombie",
        "player_head" => "custom_head",
        "creeper_head" => "creeper",
        "dragon_head" => "dragon",
        "piglin_head" => "piglin",
        _ => return None,
    })
}

struct Around<'a> {
    registry: &'a BlockRegistry,
    world: &'a mut dyn PlacementWorld,
    cells: &'a [(BlockPos, BlockState)],
}

impl Around<'_> {
    /// The block at `at` with the placed cells in it.
    fn block(&mut self, at: BlockPos) -> Option<BlockState> {
        self.cells
            .iter()
            .find(|(cell, _)| *cell == at)
            .map(|&(_, state)| state)
            .or_else(|| self.world.block(at.x, at.y, at.z))
    }

    fn set(&self, state: BlockState, key: &str, value: &str) -> BlockState {
        self.registry
            .with_property(state, key, value)
            .unwrap_or(state)
    }

    /// The heights of a wall's arms and whether its post stands, for the arms it has.
    fn wall(&mut self, at: BlockPos, state: BlockState, arms: [bool; 4]) -> BlockState {
        let above = self.block(beside(at, Direction::Up));
        let cover = above.map_or(0, around::wall_cover);
        let tall: [bool; 4] = std::array::from_fn(|i| arms[i] && cover & (1 << i) != 0);
        let mut state = state;
        for (i, (_, key)) in SIDES.into_iter().enumerate() {
            let value = match (arms[i], tall[i]) {
                (false, _) => "none",
                (true, false) => "low",
                (true, true) => "tall",
            };
            state = self.set(state, key, value);
        }
        let [north, east, south, west] = arms;
        let post = cover & around::POST_ALWAYS != 0
            || arms == [false; 4]
            || north != south
            || east != west
            || (!(tall[0] && tall[2] || tall[1] && tall[3]) && cover & around::POST_OVER != 0);
        self.set(state, "up", if post { "true" } else { "false" })
    }

    fn arms(&self, state: BlockState) -> [bool; 4] {
        std::array::from_fn(|i| {
            self.registry
                .property(state, SIDES[i].1)
                .is_some_and(|value| value != "none")
        })
    }

    fn note(&mut self, at: BlockPos, state: BlockState) -> BlockState {
        let head = self
            .block(beside(at, Direction::Up))
            .and_then(|above| self.registry.short_name(above))
            .and_then(head_instrument);
        let instrument = head.unwrap_or_else(|| {
            let below = self.block(beside(at, Direction::Down));
            below.map_or("harp", around::instrument)
        });
        self.set(state, "instrument", instrument)
    }

    fn soil(&mut self, at: BlockPos, state: BlockState) -> BlockState {
        let above = self.block(beside(at, Direction::Up));
        let snowy = above
            .and_then(|above| self.registry.short_name(above))
            .is_some_and(|name| matches!(name, "snow" | "snow_block" | "powder_snow"));
        self.set(state, "snowy", if snowy { "true" } else { "false" })
    }

    fn carpet(&mut self, at: BlockPos, state: BlockState) -> BlockState {
        let mut out = state;
        for (side, key) in SIDES {
            let held = self
                .block(beside(at, side))
                .is_some_and(|other| climbed(self.registry, other, side.opposite()));
            let value = match (held, self.registry.property(state, key)) {
                (false, _) => "none",
                (true, Some("tall")) => "tall",
                (true, _) => "low",
            };
            out = self.set(out, key, value);
        }
        out
    }

    /// The placed `state` at `at`, with what its neighbours give it.
    fn placed(&mut self, at: BlockPos, state: BlockState) -> BlockState {
        let Some(own) = self.registry.short_name(state).and_then(kind) else {
            return state;
        };
        match own {
            Kind::NoteBlock => return self.note(at, state),
            Kind::Soil => return self.soil(at, state),
            Kind::Carpet => return self.carpet(at, state),
            Kind::Chest => return state,
            _ => {}
        }
        let mut joined = [false; 4];
        let mut out = state;
        for (i, (side, key)) in SIDES.into_iter().enumerate() {
            let Some(other) = self.block(beside(at, side)) else {
                continue;
            };
            joined[i] = if own == Kind::Tripwire {
                strung(self.registry, other, side)
            } else {
                reaches(self.registry, own, other, side.opposite())
            };
            if own != Kind::Wall {
                out = self.set(out, key, if joined[i] { "true" } else { "false" });
            }
        }
        if own == Kind::Wall {
            out = self.wall(at, out, joined);
        }
        out
    }

    /// What `state` at `at` turns into because the block on its side `from` was placed.
    fn beside_placed(&mut self, at: BlockPos, state: BlockState, from: Direction) -> BlockState {
        let Some(own) = self.registry.short_name(state).and_then(kind) else {
            return state;
        };
        let flat = SIDES.iter().position(|(side, _)| *side == from);
        let Some(placed) = self.block(beside(at, from)) else {
            return state;
        };
        match (own, flat) {
            (Kind::NoteBlock, None) => self.note(at, state),
            (Kind::Soil, None) if from == Direction::Up => self.soil(at, state),
            (Kind::Carpet, None)
                if from == Direction::Down
                    && self.registry.property(state, "bottom") == Some("true") =>
            {
                self.carpet(at, state)
            }
            // A half of a double chest is alone once another block stands where its partner did.
            // Beside a chest of its own kind it stays a half (`chest_east`; `between`, case 132 of
            // `1.21.11-double-chests`).
            (Kind::Chest, Some(_))
                if partner_of(self.registry, state) == Some(toward(from))
                    && self.registry.short_name(placed) != self.registry.short_name(state) =>
            {
                self.set(state, "type", "single")
            }
            (Kind::Wall, None) if from == Direction::Up => {
                let arms = self.arms(state);
                self.wall(at, state, arms)
            }
            (Kind::Wall, Some(i)) => {
                let mut arms = self.arms(state);
                arms[i] = reaches(self.registry, own, placed, from.opposite());
                self.wall(at, state, arms)
            }
            (Kind::Tripwire, Some(i)) => {
                let joined = strung(self.registry, placed, from);
                self.set(state, SIDES[i].1, if joined { "true" } else { "false" })
            }
            (Kind::WoodenFence | Kind::NetherBrickFence | Kind::Pane, Some(i)) => {
                let joined = reaches(self.registry, own, placed, from.opposite());
                self.set(state, SIDES[i].1, if joined { "true" } else { "false" })
            }
            _ => state,
        }
    }
}

const NEIGHBOURS: [Direction; 6] = [
    Direction::North,
    Direction::East,
    Direction::South,
    Direction::West,
    Direction::Down,
    Direction::Up,
];

/// Joins the placed cells to their neighbours and the neighbours to them.
pub(super) fn join(
    registry: &BlockRegistry,
    world: &mut dyn PlacementWorld,
    cells: &mut Vec<(BlockPos, BlockState)>,
) {
    for index in 0..cells.len() {
        let (at, state) = cells[index];
        let state = Around {
            registry,
            world,
            cells,
        }
        .placed(at, state);
        cells[index].1 = state;
        for side in NEIGHBOURS {
            let there = beside(at, side);
            if cells.iter().any(|(cell, _)| *cell == there) {
                continue;
            }
            let Some(other) = world.block(there.x, there.y, there.z) else {
                continue;
            };
            let changed = Around {
                registry,
                world,
                cells,
            }
            .beside_placed(there, other, side.opposite());
            if changed != other {
                cells.push((there, changed));
            }
        }
    }
}
