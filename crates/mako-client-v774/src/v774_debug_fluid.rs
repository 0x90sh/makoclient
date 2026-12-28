//! The fluid under the crosshair, for the debug screen's entry `looking_at_fluid`.
//!
//! Read from the real client (`1.21.11-shots-debug-lines/l01_fluid`, oracle run 52340086864): the
//! ray stops at any fluid and at the outline of any block, and the lines name the fluid of the
//! block it stopped in, `minecraft:empty` for a dry one.

use mako_physics_v774::{Aabb, BlockPhysics, CollisionWorld, FluidState, WorldCollider};

use crate::v774_debug::Line;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LookedFluid {
    pub at: [i32; 3],
    pub water: FluidState,
    pub lava: FluidState,
}

impl LookedFluid {
    pub fn at(world: &WorldCollider<'_>, at: [i32; 3]) -> Self {
        let [x, y, z] = at;
        Self {
            at,
            water: world.fluid_state(x, y, z),
            lava: world.lava_state(x, y, z),
        }
    }

    pub fn lines(self) -> Vec<Line> {
        let [x, y, z] = self.at;
        let headline = Line::headline(format!("Targeted Fluid: {x}, {y}, {z}"));
        let (kind, fluid) = if !self.water.is_empty() {
            ("water", self.water)
        } else if !self.lava.is_empty() {
            ("lava", self.lava)
        } else {
            return vec![headline, "minecraft:empty".into()];
        };
        let source = fluid == FluidState::SOURCE;
        let flowing = if source { "" } else { "flowing_" };
        let mut lines = vec![
            headline,
            format!("minecraft:{flowing}{kind}").into(),
            Line::property("falling", if fluid.falling { "true" } else { "false" }),
        ];
        if !source {
            lines.push(Line::property("level", &fluid.amount.to_string()));
        }
        // The tags of a fluid are not kept from the server; these are the recorded ones.
        lines.push(format!("#minecraft:{kind}").into());
        lines
    }
}

/// The world as the ray sees it: fluids stop it like blocks.
pub struct WithFluids<'a>(pub WorldCollider<'a>);

impl CollisionWorld for WithFluids<'_> {
    fn block_physics(&self, x: i32, y: i32, z: i32) -> BlockPhysics {
        self.0.block_physics(x, y, z)
    }

    fn block_boxes(&self, x: i32, y: i32, z: i32, out: &mut Vec<Aabb>) {
        self.0.block_boxes(x, y, z, out);
    }

    fn pick_boxes(&self, x: i32, y: i32, z: i32, out: &mut Vec<Aabb>) {
        self.0.pick_boxes(x, y, z, out);
        for fluid in [CollisionWorld::fluid_state, CollisionWorld::lava_state] {
            let here = fluid(&self.0, x, y, z);
            if here.is_empty() {
                continue;
            }
            // Full where the same fluid stands on it.
            let height = if fluid(&self.0, x, y + 1, z).is_empty() {
                f64::from(here.own_height())
            } else {
                1.0
            };
            let [x, y, z] = [x, y, z].map(f64::from);
            out.push(Aabb::new(x, y, z, x + 1.0, y + height, z + 1.0));
        }
    }

    fn is_loaded(&self, chunk_x: i32, chunk_z: i32) -> bool {
        self.0.is_loaded(chunk_x, chunk_z)
    }

    fn fluid_state(&self, x: i32, y: i32, z: i32) -> FluidState {
        self.0.fluid_state(x, y, z)
    }

    fn lava_state(&self, x: i32, y: i32, z: i32) -> FluidState {
        self.0.lava_state(x, y, z)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(water: FluidState, lava: FluidState) -> Vec<String> {
        let at = [8, 3, 2];
        let lines = LookedFluid { at, water, lava }.lines();
        lines.into_iter().map(|line| line.text).collect()
    }

    /// The pictures `source`, `flowing`, `lava` and `stone`.
    #[test]
    fn the_lines_are_the_recorded_ones() {
        let (none, source) = (FluidState::NONE, FluidState::SOURCE);
        assert_eq!(
            text(source, none),
            [
                "Targeted Fluid: 8, 3, 2",
                "minecraft:water",
                "falling: false",
                "#minecraft:water"
            ]
        );
        assert_eq!(
            text(FluidState::from_level(3), none)[1..],
            [
                "minecraft:flowing_water",
                "falling: false",
                "level: 5",
                "#minecraft:water"
            ]
        );
        assert_eq!(text(none, source)[1], "minecraft:lava");
        assert_eq!(text(none, none)[1..], ["minecraft:empty"]);
    }
}
