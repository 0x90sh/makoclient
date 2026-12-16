use mako_physics::{blocks_movement, floor_double, has_solid_top};
use mako_world::{BlockState, SectionPos, World};

use super::special::{face_step, is_replaceable};

pub const BED_ITEM: u16 = 355;
pub const BED: u16 = 26;
const HEAD: u8 = 8;
const FACE_UP: u8 = 1;
const NIGHT_START: u64 = 12_541;
const NIGHT_END: u64 = 23_458;
const DAY: u64 = 24_000;
pub const TOP: f64 = 0.5625;
pub const MONSTER_REACH: f64 = 8.0;
pub const MONSTER_HEIGHT: f64 = 5.0;
const REACH: f64 = 3.0;
const REACH_UP: f64 = 2.0;
pub const SLEEP_TICKS: u32 = 100;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    NotNow,
    NotSafe,
    TooFar,
    Busy,
}

impl Refusal {
    pub fn message(self) -> Option<(&'static str, &'static str)> {
        match self {
            Self::NotNow => Some(("tile.bed.noSleep", "You can only sleep at night")),
            Self::NotSafe => Some((
                "tile.bed.notSafe",
                "You may not rest now, there are monsters nearby",
            )),
            Self::TooFar | Self::Busy => None,
        }
    }
}

pub const MISSING: (&str, &str) = (
    "tile.bed.notValid",
    "Your home bed was missing or obstructed",
);

fn toward(direction: u8) -> [i32; 2] {
    match direction & 3 {
        0 => [0, 1],
        1 => [-1, 0],
        2 => [0, -1],
        _ => [1, 0],
    }
}

fn step(at: [i32; 3], direction: u8, sign: i32) -> [i32; 3] {
    let [dx, dz] = toward(direction);
    [at[0] + dx * sign, at[1], at[2] + dz * sign]
}

pub fn direction_of(yaw: f32) -> u8 {
    (floor_double(f64::from(yaw) * 4.0 / 360.0 + 0.5) & 3) as u8
}

pub fn may_sleep(time_of_day: u64, thundering: bool) -> bool {
    thundering || (NIGHT_START..=NIGHT_END).contains(&(time_of_day % DAY))
}

pub fn next_morning(total: u64) -> u64 {
    let later = total + DAY;
    later - later % DAY
}

pub fn is_bed(world: &World, at: [i32; 3]) -> bool {
    world.block(at[0], at[1], at[2]).id() == BED
}

pub fn partner(world: &World, at: [i32; 3]) -> Option<[i32; 3]> {
    let state = world.block(at[0], at[1], at[2]);
    if state.id() != BED {
        return None;
    }
    let head = state.meta() & HEAD != 0;
    let other = step(at, state.meta(), if head { -1 } else { 1 });
    let found = world.block(other[0], other[1], other[2]);
    (found.id() == BED && (found.meta() & HEAD != 0) != head).then_some(other)
}

pub fn head_of(world: &World, at: [i32; 3]) -> Option<[i32; 3]> {
    let state = world.block(at[0], at[1], at[2]);
    if state.id() != BED {
        return None;
    }
    if state.meta() & HEAD != 0 {
        return Some(at);
    }
    partner(world, at)
}

pub fn place(
    world: &mut World,
    block: [i32; 3],
    face: u8,
    yaw: f32,
    dirty: &mut Vec<SectionPos>,
) -> Option<[i32; 3]> {
    if face != FACE_UP {
        return None;
    }
    let clicked = world.block(block[0], block[1], block[2]);
    let foot = if is_replaceable(clicked) && !clicked.is_air() {
        block
    } else {
        face_step(block, face)?
    };
    let direction = direction_of(yaw);
    let head = step(foot, direction, 1);
    let free = |cell: [i32; 3]| {
        let here = world.block(cell[0], cell[1], cell[2]);
        (here.is_air() || is_replaceable(here))
            && has_solid_top(world, [cell[0], cell[1] - 1, cell[2]])
    };
    if !(0..mako_world::WORLD_HEIGHT).contains(&foot[1]) || !free(foot) || !free(head) {
        return None;
    }
    world.set_block_lit(
        foot[0],
        foot[1],
        foot[2],
        BlockState::new(BED, direction),
        dirty,
    );
    world.set_block_lit(
        head[0],
        head[1],
        head[2],
        BlockState::new(BED, direction | HEAD),
        dirty,
    );
    Some(head)
}

fn can_stand(world: &World, at: [i32; 3]) -> bool {
    let feet = world.block(at[0], at[1], at[2]).id();
    let head = world.block(at[0], at[1] + 1, at[2]).id();
    has_solid_top(world, [at[0], at[1] - 1, at[2]])
        && !blocks_movement(feet)
        && !blocks_movement(head)
}

pub fn standing_spot(world: &World, head: [i32; 3]) -> Option<[f64; 3]> {
    let state = world.block(head[0], head[1], head[2]);
    if state.id() != BED {
        return None;
    }
    let foot = step(head, state.meta(), -1);
    let (x0, x1) = (head[0].min(foot[0]) - 1, head[0].max(foot[0]) + 1);
    let (z0, z1) = (head[2].min(foot[2]) - 1, head[2].max(foot[2]) + 1);
    let y = head[1];
    (x0..=x1)
        .flat_map(|x| (z0..=z1).map(move |z| [x, y, z]))
        .filter(|&cell| cell != head && cell != foot)
        .find(|&cell| can_stand(world, cell))
        .map(|[x, y, z]| [f64::from(x) + 0.5, f64::from(y), f64::from(z) + 0.5])
}

pub fn in_reach(player: [f64; 3], bed: [i32; 3]) -> bool {
    (player[0] - f64::from(bed[0])).abs() <= REACH
        && (player[1] - f64::from(bed[1])).abs() <= REACH_UP
        && (player[2] - f64::from(bed[2])).abs() <= REACH
}

pub fn resting_spot(head: [i32; 3]) -> [f64; 3] {
    [
        f64::from(head[0]) + 0.5,
        f64::from(head[1]) + TOP,
        f64::from(head[2]) + 0.5,
    ]
}

#[cfg(test)]
mod tests {
    use mako_world::{Column, ColumnPos, Section};

    use super::*;

    const STONE: BlockState = BlockState::new(1, 0);

    fn world() -> World {
        let mut world = World::new();
        let mut column = Column::empty();
        column.sections[4] = Some(Section::empty());
        world.insert_column(ColumnPos { x: 0, z: 0 }, column);
        for x in 0..16 {
            for z in 0..16 {
                world.set_block(x, 64, z, STONE);
            }
        }
        world
    }

    #[test]
    fn a_bed_takes_two_blocks_and_its_head_points_where_the_player_looks() {
        let mut world = world();
        let mut dirty = Vec::new();
        assert_eq!(
            place(&mut world, [4, 64, 4], 1, 0.0, &mut dirty),
            Some([4, 65, 5])
        );
        assert_eq!(world.block(4, 65, 4), BlockState::new(BED, 0));
        assert_eq!(world.block(4, 65, 5), BlockState::new(BED, 8));
        assert_eq!(
            place(&mut world, [8, 64, 8], 1, 90.0, &mut dirty),
            Some([7, 65, 8])
        );
        assert_eq!(world.block(7, 65, 8), BlockState::new(BED, 1 | 8));
        assert_eq!(direction_of(180.0), 2);
        assert_eq!(direction_of(-90.0), 3);
        assert_eq!(head_of(&world, [4, 65, 4]), Some([4, 65, 5]));
        assert_eq!(head_of(&world, [4, 65, 5]), Some([4, 65, 5]));
        assert_eq!(partner(&world, [4, 65, 5]), Some([4, 65, 4]));
    }

    #[test]
    fn a_bed_needs_the_top_face_room_and_floor_for_both_halves() {
        let mut world = world();
        let mut dirty = Vec::new();
        assert_eq!(place(&mut world, [4, 64, 4], 2, 0.0, &mut dirty), None);
        world.set_block(4, 65, 5, STONE);
        assert_eq!(place(&mut world, [4, 64, 4], 1, 0.0, &mut dirty), None);
        assert_eq!(place(&mut world, [4, 64, 15], 1, 0.0, &mut dirty), None);
        world.set_block(10, 64, 11, BlockState::AIR);
        assert_eq!(place(&mut world, [10, 64, 10], 1, 0.0, &mut dirty), None);
        world.set_block(2, 65, 2, BlockState::new(31, 1));
        assert_eq!(
            place(&mut world, [2, 65, 2], 1, 0.0, &mut dirty),
            Some([2, 65, 3])
        );
    }

    #[test]
    fn a_bed_can_lie_on_upper_slabs_but_not_on_lower_ones() {
        let mut world = world();
        let mut dirty = Vec::new();
        world.set_block(4, 64, 4, BlockState::new(44, 8));
        world.set_block(4, 64, 5, BlockState::new(44, 8));
        assert_eq!(
            place(&mut world, [4, 64, 4], 1, 0.0, &mut dirty),
            Some([4, 65, 5])
        );
        world.set_block(8, 64, 8, BlockState::new(44, 0));
        world.set_block(8, 64, 9, BlockState::new(44, 0));
        assert_eq!(place(&mut world, [8, 64, 8], 1, 0.0, &mut dirty), None);
    }

    #[test]
    fn sleeping_is_allowed_only_in_the_wiki_night_window_or_a_thunderstorm() {
        assert!(!may_sleep(12_540, false));
        assert!(may_sleep(12_541, false));
        assert!(may_sleep(23_458, false));
        assert!(!may_sleep(23_459, false));
        assert!(!may_sleep(6000, false));
        assert!(may_sleep(6000, true));
        assert!(may_sleep(24_000 * 3 + 18_000, false));
    }

    #[test]
    fn the_night_skips_to_the_next_morning() {
        assert_eq!(next_morning(18_000), 24_000);
        assert_eq!(next_morning(24_000 * 5 + 13_000), 24_000 * 6);
    }

    #[test]
    fn the_player_wakes_beside_the_bed_and_never_inside_a_wall() {
        let mut world = world();
        let mut dirty = Vec::new();
        let head = place(&mut world, [4, 64, 4], 1, 0.0, &mut dirty).unwrap();
        let spot = standing_spot(&world, head).unwrap();
        let cell = [
            spot[0].floor() as i32,
            spot[1] as i32,
            spot[2].floor() as i32,
        ];
        assert!(can_stand(&world, cell));
        assert!(cell != head && cell != [4, 65, 4]);
        for x in 3..=5 {
            for z in 3..=6 {
                if !is_bed(&world, [x, 65, z]) {
                    world.set_block(x, 65, z, STONE);
                }
            }
        }
        assert_eq!(standing_spot(&world, head), None);
        world.set_block(4, 65, 5, BlockState::AIR);
        assert_eq!(standing_spot(&world, head), None);
    }

    #[test]
    fn a_bed_is_used_from_three_blocks_away_at_most() {
        assert!(in_reach([4.5, 65.0, 7.5], [4, 65, 5]));
        assert!(!in_reach([8.5, 65.0, 5.5], [4, 65, 5]));
        assert!(!in_reach([4.5, 68.0, 5.5], [4, 65, 5]));
    }
}
