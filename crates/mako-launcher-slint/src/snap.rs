//! Snap guides for the Theme Studio's figures (`ui/figures.slint`, `ui/snap.slint`). While a figure is dragged the
//! window asks `snap` for the nearest edge or centre of the layer, of another figure or of a safe-area zone. The
//! zones report their rectangles here as they move; nothing is allocated while a figure moves.

use std::cell::RefCell;
use std::rc::Rc;

use slint::{ComponentHandle, Model};

use crate::ui::{AppWindow, SnapHit, SnapQuery, Snapping, ThemeArt};

/// Zone slots: 16 for the launcher's Play page, 16 for the In game preview.
const SLOTS: usize = 32;
const PER_SCENE: usize = 16;

/// A box in the layer's units; `centred` also offers its centre line.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Box2 {
    left: f32,
    top: f32,
    right: f32,
    bottom: f32,
    centred: bool,
}

/// The nearest target within `reach` for the three lines of one axis (low edge, centre, high edge).
struct Axis {
    handles: [f32; 3],
    reach: f32,
    best: Option<(f32, f32)>,
}

impl Axis {
    fn new(low: f32, size: f32, reach: f32) -> Self {
        Self {
            handles: [low, low + size / 2.0, low + size],
            reach,
            best: None,
        }
    }

    fn offer(&mut self, target: f32) {
        for handle in self.handles {
            let delta = target - handle;
            if delta.abs() <= self.reach
                && self.best.is_none_or(|(best, _)| delta.abs() < best.abs())
            {
                self.best = Some((delta, target));
            }
        }
    }

    fn offer_box(&mut self, low: f32, high: f32, centred: bool) {
        self.offer(low);
        self.offer(high);
        if centred {
            self.offer((low + high) / 2.0);
        }
    }
}

/// The offset that puts the dragged box on the nearest targets, and where the guide lines go.
fn solve(query: &Query, others: impl Iterator<Item = Box2>) -> Hit {
    let mut x = Axis::new(query.x, query.width, query.reach);
    let mut y = Axis::new(query.y, query.height, query.reach);
    // The layer's own edges and centre.
    x.offer_box(0.0, query.layer_width, true);
    y.offer_box(0.0, query.layer_height, true);
    for other in others {
        x.offer_box(other.left, other.right, other.centred);
        y.offer_box(other.top, other.bottom, other.centred);
    }
    Hit {
        x: x.best,
        y: y.best,
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Query {
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    layer_width: f32,
    layer_height: f32,
    reach: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Hit {
    /// (offset, guide line) per axis.
    x: Option<(f32, f32)>,
    y: Option<(f32, f32)>,
}

pub fn init(app: &AppWindow) {
    let zones = Rc::new(RefCell::new([[0.0_f32; 4]; SLOTS]));
    let snapping = app.global::<Snapping>();
    snapping.on_report({
        let zones = zones.clone();
        move |slot, x, y, width, height| {
            let slot = usize::try_from(slot).unwrap_or(SLOTS);
            if let Some(zone) = zones.borrow_mut().get_mut(slot) {
                *zone = [x, y, width, height];
            }
        }
    });
    let weak = app.as_weak();
    snapping.on_snap(move |query: SnapQuery| {
        let Some(app) = weak.upgrade() else {
            return SnapHit::default();
        };
        let figures = app.global::<ThemeArt>().get_figures();
        let zones = zones.borrow();
        let scene = usize::try_from(query.scene).unwrap_or(0).min(1) * PER_SCENE;
        let seen = query.seen.max(0.01);
        let skip = usize::try_from(query.index).ok();
        let others = (0..figures.row_count())
            .filter(|at| Some(*at) != skip)
            .filter_map(|at| figures.row_data(at))
            .map(|figure| {
                let size = figure.image.size();
                let height = figure.height * query.layer_height;
                let width = height * size.width as f32 / (size.height as f32).max(1.0);
                let (cx, cy) = (figure.x * query.layer_width, figure.y * query.layer_height);
                Box2 {
                    left: cx - width / 2.0,
                    top: cy - height / 2.0,
                    right: cx + width / 2.0,
                    bottom: cy + height / 2.0,
                    centred: true,
                }
            })
            .chain(
                zones[scene..scene + PER_SCENE]
                    .iter()
                    .filter(|zone| zone[2] > 0.5 && zone[3] > 0.5)
                    .map(|zone| {
                        // Window units to the layer's.
                        let left = (zone[0] - query.origin_x) / seen;
                        let top = (zone[1] - query.origin_y) / seen;
                        Box2 {
                            left,
                            top,
                            right: left + zone[2] / seen,
                            bottom: top + zone[3] / seen,
                            centred: false,
                        }
                    }),
            );
        let hit = solve(
            &Query {
                x: query.x,
                y: query.y,
                width: query.width,
                height: query.height,
                layer_width: query.layer_width,
                layer_height: query.layer_height,
                reach: query.reach,
            },
            others,
        );
        SnapHit {
            dx: hit.x.map_or(0.0, |hit| hit.0),
            dy: hit.y.map_or(0.0, |hit| hit.0),
            has_x: hit.x.is_some(),
            guide_x: hit.x.map_or(0.0, |hit| hit.1),
            has_y: hit.y.is_some(),
            guide_y: hit.y.map_or(0.0, |hit| hit.1),
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn query(x: f32, y: f32) -> Query {
        Query {
            x,
            y,
            width: 100.0,
            height: 200.0,
            layer_width: 1000.0,
            layer_height: 600.0,
            reach: 6.0,
        }
    }

    #[test]
    fn snaps_to_the_layer_edge_and_centre() {
        // Left edge 4 px from the layer's left edge; the vertical centre 3 px under the layer's centre.
        let hit = solve(&query(4.0, 203.0), std::iter::empty());
        assert_eq!(hit.x, Some((-4.0, 0.0)));
        assert_eq!(hit.y, Some((-3.0, 300.0)));
    }

    #[test]
    fn stays_free_beyond_the_reach() {
        let hit = solve(&query(40.0, 50.0), std::iter::empty());
        assert_eq!(hit.x, None);
        assert_eq!(hit.y, None);
    }

    #[test]
    fn takes_the_nearest_target() {
        let other = Box2 {
            left: 300.0,
            top: 0.0,
            right: 400.0,
            bottom: 50.0,
            centred: true,
        };
        // Right edge at 297: the other's left edge (300) is 3 away, its centre (350) is not near.
        let hit = solve(&query(197.0, 50.0), std::iter::once(other));
        assert_eq!(hit.x, Some((3.0, 300.0)));
    }

    #[test]
    fn a_safe_zone_offers_edges_not_its_centre() {
        let zone = Box2 {
            left: 400.0,
            top: 100.0,
            right: 600.0,
            bottom: 140.0,
            centred: false,
        };
        // The dragged centre at 502 is near the zone's centre (500), which a safe zone does not offer (the layer is
        // wide, so its own centre is far).
        let wide = Query {
            layer_width: 3000.0,
            ..query(452.0, 20.0)
        };
        let hit = solve(&wide, std::iter::once(zone));
        assert_eq!(hit.x, None);
    }
}
