//! Which sides of a block nobody sees because the block next to it covers them: between two slabs,
//! two layers of snow, two carpets. Drawn all the same, they show as thin dark lines along the
//! edges of an even floor.
//!
//! Seen from the inside of 198 pairs of blocks in the real client (`1.21.11-shots-inner-sides`,
//! oracle run 52833057218):
//! - The whole side of a plain box (under snow, a carpet or farmland, on top of an upper slab) hides
//!   whatever is on the other side of it, glass and leaves too.
//! - Any other side hides a side that does not stick out over it, and only of a block that hides
//!   sides itself. So do whole sides of blocks in several parts: stairs hide stone but not glass.

use std::ops::Range;

use mako_assets::{BakedQuad, Dir};

const SIDE: usize = 16;

/// What a block covers of its six sides, in the order of [`Dir`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) struct Sides {
    /// A row of cells for each sixteenth of the side.
    cells: [[u16; SIDE]; 6],
    /// The sides that hide every block, a bit each.
    whole: u8,
}

impl Sides {
    /// Covers nothing: it hides nothing, and only a whole side hides it.
    pub const NONE: Self = Self {
        cells: [[0; SIDE]; 6],
        whole: 0,
    };

    pub fn of(short_name: &str, solid: bool, quads: &[BakedQuad]) -> Self {
        let mut sides = Self::NONE;
        let plain = solid || is_plain_box(short_name);
        if !plain && !has_parts(short_name) {
            return sides;
        }
        for quad in quads {
            let Some((side, rows, columns)) = quad.cull.and_then(|dir| covered(dir, quad)) else {
                continue;
            };
            let row = columns.clone().fold(0, |row, column| row | 1 << column);
            for cells in &mut sides.cells[side][rows.clone()] {
                *cells |= row;
            }
            let whole = plain && rows.len() == SIDE && columns.len() == SIDE;
            sides.whole |= u8::from(whole) << side;
        }
        sides
    }

    /// Whether `other`, the block next to `side`, hides that side.
    pub fn hidden(&self, side: usize, other: &Self) -> bool {
        let (own, across) = (&self.cells[side], &other.cells[side ^ 1]);
        other.whole & 1 << (side ^ 1) != 0
            || (*own != Self::NONE.cells[side]
                && own
                    .iter()
                    .zip(across)
                    .all(|(own, across)| own & !across == 0))
    }
}

/// Blocks smaller than their cell that are one box to their neighbours. Glass, leaves, honey, slime,
/// trapdoors, cactus, hoppers, cauldrons, cake and the pale moss carpet hide nothing.
fn is_plain_box(name: &str) -> bool {
    matches!(
        name,
        "snow"
            | "farmland"
            | "dirt_path"
            | "enchanting_table"
            | "end_portal_frame"
            | "daylight_detector"
            | "stonecutter"
            | "sculk_sensor"
            | "calibrated_sculk_sensor"
    ) || name.ends_with("_slab")
        || (name.ends_with("_carpet") && name != "pale_moss_carpet")
}

/// Blocks in several parts that hide sides. What the whole sides of pistons and shriekers do to
/// glass was not recorded, so they are here: a side too many is better than a hole.
fn has_parts(name: &str) -> bool {
    matches!(
        name,
        "composter" | "lectern" | "piston" | "sticky_piston" | "sculk_shrieker"
    ) || ["_stairs", "_wall", "_fence", "_shelf"]
        .iter()
        .any(|kind| name.ends_with(kind))
}

/// The side a face lies on and the cells of it that it covers: its rows and the columns in them.
/// The two sides that meet between two blocks count them alike.
fn covered(dir: Dir, quad: &BakedQuad) -> Option<(usize, Range<usize>, Range<usize>)> {
    let (across, row, column) = match dir {
        Dir::Down | Dir::Up => (1, 2, 0),
        Dir::North | Dir::South => (2, 1, 0),
        Dir::West | Dir::East => (0, 1, 2),
    };
    let plane = match dir {
        Dir::Up | Dir::South | Dir::East => 16.0,
        Dir::Down | Dir::North | Dir::West => 0.0,
    };
    let off = |at: &[f32; 3]| (at[across] - plane).abs() > 1e-3;
    if quad.positions.iter().any(off) {
        return None;
    }
    let span = |axis: usize| {
        let at = quad.positions.iter().map(|at| at[axis]);
        let low = at.clone().fold(f32::MAX, f32::min).clamp(0.0, 16.0);
        let high = at.fold(f32::MIN, f32::max).clamp(0.0, 16.0);
        low.round() as usize..high.round() as usize
    };
    Some((dir.index(), span(row), span(column)))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The culled sides of a box from `low` to `high`, as a block model has them: those on the sides
    /// of the cell.
    fn cuboid(low: [f32; 3], high: [f32; 3]) -> Vec<BakedQuad> {
        Dir::ALL
            .into_iter()
            .map(|dir| {
                let (across, at) = match dir {
                    Dir::Up => (1, high[1]),
                    Dir::Down => (1, low[1]),
                    Dir::North => (2, low[2]),
                    Dir::South => (2, high[2]),
                    Dir::East => (0, high[0]),
                    Dir::West => (0, low[0]),
                };
                let mut positions = [low, low, high, high];
                let [a, b] = [(across + 1) % 3, (across + 2) % 3];
                positions[1][a] = high[a];
                positions[3][a] = low[a];
                (positions[0][b], positions[1][b]) = (low[b], low[b]);
                for corner in &mut positions {
                    corner[across] = at;
                }
                BakedQuad {
                    positions,
                    uvs: [[0.0; 2]; 4],
                    texture: String::new(),
                    tint_index: -1,
                    cull: (at == 0.0 || at == 16.0).then_some(dir),
                    shade: true,
                    normal: dir,
                }
            })
            .collect()
    }

    fn layer(name: &str, bottom: f32, top: f32) -> Sides {
        Sides::of(name, false, &cuboid([0.0, bottom, 0.0], [16.0, top, 16.0]))
    }

    /// Stairs that rise to the east.
    fn stairs() -> Sides {
        let mut quads = cuboid([0.0, 0.0, 0.0], [16.0, 8.0, 16.0]);
        quads.extend(cuboid([8.0, 8.0, 0.0], [16.0, 16.0, 16.0]));
        Sides::of("oak_stairs", false, &quads)
    }

    fn cube(name: &str, solid: bool) -> Sides {
        Sides::of(name, solid, &cuboid([0.0; 3], [16.0; 3]))
    }

    const UP: usize = Dir::Up.index();
    const DOWN: usize = Dir::Down.index();
    const NORTH: usize = Dir::North.index();
    const EAST: usize = Dir::East.index();
    const WEST: usize = Dir::West.index();

    /// The pairs `snow2_snow2`, `snow5_snow2`, `snow2_snow5`, `slab_slab`, `slab_top`, `top_slab`,
    /// `carpet_carpet`, `path_slab`, `slab_path` and `slab_trapdoor` of the recording.
    #[test]
    fn a_side_is_hidden_when_it_does_not_stick_out_over_the_one_beside_it() {
        let snow = |layers| layer("snow", 0.0, 2.0 * layers as f32);
        let (slab, upper) = (
            layer("stone_slab", 0.0, 8.0),
            layer("stone_slab", 8.0, 16.0),
        );
        let (path, carpet) = (layer("dirt_path", 0.0, 15.0), layer("red_carpet", 0.0, 1.0));
        for side in [NORTH, EAST, WEST] {
            assert!(snow(2).hidden(side, &snow(2)));
            assert!(snow(2).hidden(side, &snow(5)));
            assert!(!snow(5).hidden(side, &snow(2)));
            assert!(slab.hidden(side, &slab) && upper.hidden(side, &upper));
            assert!(!slab.hidden(side, &upper) && !upper.hidden(side, &slab));
            assert!(carpet.hidden(side, &carpet) && carpet.hidden(side, &slab));
            assert!(slab.hidden(side, &path) && !path.hidden(side, &slab));
            // Trapdoors neither hide nor are hidden by a part of a side.
            let trapdoor = layer("oak_trapdoor", 0.0, 3.0);
            assert!(!trapdoor.hidden(side, &slab) && !trapdoor.hidden(side, &trapdoor));
        }
    }

    /// The pairs `snow_on_*`, `top_under_*`, `slab_on_stone`, `glass_under_slab` and `slab_on_slab`.
    #[test]
    fn a_whole_side_hides_every_block_behind_it() {
        let (slab, upper) = (
            layer("stone_slab", 0.0, 8.0),
            layer("stone_slab", 8.0, 16.0),
        );
        let snow = layer("snow", 0.0, 8.0);
        for (name, solid) in [("stone", true), ("glass", false), ("oak_leaves", false)] {
            assert!(cube(name, solid).hidden(UP, &snow), "{name}");
            assert!(cube(name, solid).hidden(DOWN, &upper), "{name}");
        }
        assert!(!slab.hidden(DOWN, &cube("glass", false)));
        assert!(!upper.hidden(DOWN, &slab));
    }

    /// The pairs `stairsback_stone`, `stairsback_slab`, `back_glass`, `back_leaves`, `stairs_stairs`,
    /// `stairs_slab`, `slab_stairs`, `stairs_on_glass`, `stairs_on_leaves`, `composter_slab`,
    /// `composter_leaves`, `carpet_on_leaves` and `palemoss_palemoss`.
    #[test]
    fn blocks_in_parts_hide_only_solid_blocks() {
        let (stairs, slab) = (stairs(), layer("stone_slab", 0.0, 8.0));
        assert!(cube("stone", true).hidden(WEST, &stairs));
        assert!(slab.hidden(WEST, &stairs));
        assert!(!cube("glass", false).hidden(WEST, &stairs));
        assert!(!cube("oak_leaves", false).hidden(WEST, &stairs));
        assert!(stairs.hidden(NORTH, &stairs));
        assert!(slab.hidden(NORTH, &stairs) && !stairs.hidden(NORTH, &slab));
        let (glass, leaves) = (cube("glass", false), cube("oak_leaves", false));
        assert!(!glass.hidden(UP, &stairs) && !leaves.hidden(UP, &stairs));
        let composter = cube("composter", false);
        assert!(slab.hidden(WEST, &composter) && !leaves.hidden(WEST, &composter));
        assert!(leaves.hidden(UP, &layer("red_carpet", 0.0, 1.0)));
        let pale = layer("pale_moss_carpet", 0.0, 1.0);
        assert!(!pale.hidden(WEST, &pale) && !leaves.hidden(UP, &pale));
    }

    /// The pairs `wall_wall`, `wall_brick`, `wall_pane`, `wall_bars` and `pane_wall`.
    #[test]
    fn walls_hide_walls_but_no_panes() {
        let end = |name, low, high| {
            let arm = cuboid([low, 0.0, 0.0], [high, 16.0, 16.0]);
            Sides::of(name, false, &arm)
        };
        let wall = end("cobblestone_wall", 5.0, 11.0);
        assert!(wall.hidden(NORTH, &wall) && wall.hidden(NORTH, &end("brick_wall", 5.0, 11.0)));
        for name in ["glass_pane", "iron_bars"] {
            let thin = end(name, 7.0, 9.0);
            assert!(
                !thin.hidden(NORTH, &wall) && !wall.hidden(NORTH, &thin),
                "{name}"
            );
        }
    }

    #[test]
    fn a_block_with_nothing_on_a_side_is_not_hidden_by_a_part_of_it() {
        let post = Sides::of(
            "oak_fence",
            false,
            &cuboid([6.0, 0.0, 6.0], [10.0, 16.0, 10.0]),
        );
        assert!(!post.hidden(WEST, &layer("stone_slab", 0.0, 8.0)));
        assert!(!Sides::NONE.hidden(WEST, &Sides::NONE));
    }
}
