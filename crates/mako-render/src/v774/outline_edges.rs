//! The 1.21.11 block outline: the edges of a shape made of boxes, without the lines where two
//! boxes touch.

use glam::Vec3;

use crate::outline::OUTLINE_GROW;

type Box3 = [[f32; 3]; 2];
type Segment = [Vec3; 2];

/// The outline of the last block looked at. Its lines are worked out once for a shape and not
/// again for every frame.
#[derive(Debug, Default)]
pub struct OutlineShape {
    boxes: Vec<Box3>,
    lines: Vec<Segment>,
}

impl OutlineShape {
    /// Takes the boxes to outline; whether the lines had to be worked out anew.
    pub fn set(&mut self, boxes: &[Box3]) -> bool {
        if self.boxes == boxes {
            return false;
        }
        self.boxes.clear();
        self.boxes.extend_from_slice(boxes);
        self.lines = edges(boxes);
        true
    }

    pub fn lines(&self) -> &[Segment] {
        &self.lines
    }
}

/// The lines around the joined boxes, a hair outside of them. A line runs where the four cells
/// around it are neither all alike nor split by one flat face (`1.21.11-shots-outline`, run
/// 52128118586).
pub fn edges(boxes: &[Box3]) -> Vec<Segment> {
    let cuts: [Vec<f32>; 3] = std::array::from_fn(|axis| {
        let mut cuts: Vec<f32> = boxes.iter().flat_map(|[a, b]| [a[axis], b[axis]]).collect();
        cuts.sort_by(f32::total_cmp);
        cuts.dedup();
        cuts
    });
    let filled = |cell: [i32; 3]| {
        let mut middle = Vec3::ZERO;
        for axis in 0..3 {
            let at = |i: i32| usize::try_from(i).ok().and_then(|i| cuts[axis].get(i));
            let (Some(low), Some(high)) = (at(cell[axis]), at(cell[axis] + 1)) else {
                return false;
            };
            middle[axis] = (low + high) * 0.5;
        }
        boxes
            .iter()
            .any(|[a, b]| (0..3).all(|axis| (a[axis]..=b[axis]).contains(&middle[axis])))
    };
    let mut out = Vec::new();
    for along in 0..3 {
        let (u, v) = ((along + 1) % 3, (along + 2) % 3);
        for i in 0..cuts[u].len() {
            for j in 0..cuts[v].len() {
                let mut run: Option<(Segment, [f32; 2])> = None;
                for k in 0..cuts[along].len().saturating_sub(1) {
                    let around: [bool; 4] = std::array::from_fn(|side| {
                        let mut cell = [0; 3];
                        cell[along] = k as i32;
                        cell[u] = i as i32 - i32::from(side & 1 == 0);
                        cell[v] = j as i32 - i32::from(side & 2 == 0);
                        filled(cell)
                    });
                    let Some(push) = corner_push(around) else {
                        out.extend(run.take().map(|(line, _)| line));
                        continue;
                    };
                    let mut point = Vec3::ZERO;
                    point[u] = cuts[u][i] + push[0] * OUTLINE_GROW;
                    point[v] = cuts[v][j] + push[1] * OUTLINE_GROW;
                    point[along] = cuts[along][k] - OUTLINE_GROW;
                    let end = cuts[along][k + 1] + OUTLINE_GROW;
                    match &mut run {
                        Some((line, was)) if *was == push => line[1][along] = end,
                        _ => {
                            out.extend(run.take().map(|(line, _)| line));
                            let mut to = point;
                            to[along] = end;
                            run = Some(([point, to], push));
                        }
                    }
                }
                out.extend(run.map(|(line, _)| line));
            }
        }
    }
    out
}

/// Which way out of the shape a line goes, `None` where there is none. The cells lie around the
/// line in the order low low, high low, low high, high high.
fn corner_push(around: [bool; 4]) -> Option<[f32; 2]> {
    let [ll, hl, lh, hh] = around;
    if (ll == hl && lh == hh) || (ll == lh && hl == hh) {
        return None;
    }
    let weight = |filled: bool| if filled { -1.0 } else { 1.0_f32 };
    let [ll, hl, lh, hh] = around.map(weight);
    let sign = |v: f32| if v == 0.0 { 0.0 } else { v.signum() };
    Some([sign(hl + hh - ll - lh), sign(lh + hh - ll - hl)])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cube_has_its_twelve_edges_a_hair_outside() {
        let lines = edges(&[[[0.0; 3], [1.0; 3]]]);
        assert_eq!(lines.len(), 12);
        for [a, b] in lines {
            for v in [a, b].iter().flat_map(|p| p.to_array()) {
                assert!(v == -OUTLINE_GROW || v == 1.0 + OUTLINE_GROW, "{v}");
            }
        }
    }

    #[test]
    fn boxes_that_make_one_cube_have_no_line_between_them() {
        let halves = [[[0.0; 3], [1.0, 0.5, 1.0]], [[0.0, 0.5, 0.0], [1.0; 3]]];
        assert_eq!(edges(&halves).len(), 12);
    }

    #[test]
    fn a_step_has_its_inner_edge() {
        let stairs = [
            [[0.0; 3], [1.0, 0.5, 1.0]],
            [[0.0, 0.5, 0.0], [1.0, 1.0, 0.5]],
        ];
        let lines = edges(&stairs);
        assert_eq!(lines.len(), 18);
        let inner = lines.iter().filter(|[a, b]| {
            (a.y - 0.5).abs() < 0.01 && (a.z - 0.5).abs() < 0.01 && (b.x - a.x) > 0.9
        });
        assert_eq!(inner.count(), 1);
    }

    #[test]
    fn the_lines_of_a_shape_are_worked_out_once() {
        let mut shape = OutlineShape::default();
        let slab = [[[0.0; 3], [1.0, 0.5, 1.0]]];
        assert!(shape.set(&slab));
        assert!(!shape.set(&slab));
        assert_eq!(shape.lines().len(), 12);
        assert!(shape.set(&[]));
        assert!(shape.lines().is_empty());
    }

    #[test]
    fn nothing_has_no_lines() {
        assert!(edges(&[]).is_empty());
    }
}
