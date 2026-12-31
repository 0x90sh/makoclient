//! The blocks pistons have under way, drawn from the model of their block like a falling block.
//!
//! Where each piece is, which states a piston shows on its way and which cell lights them was
//! measured on the real 1.21.11 client (`1.21.11-pistons-more/drawn`).

use mako_render::v774::{LoneBlockLight, SideLights};
use mako_world_v774::{BlockRenderClass, BlockState, World};

use super::falling::BlockLooks;

/// A piece of a moving block in this frame.
pub struct MovingPiece {
    pub state: BlockState,
    /// Which of the state's models the cell it comes from picks.
    pub choice: usize,
    /// The corner of its cell.
    pub at: [f64; 3],
    pub translucent: bool,
    lit_at: [i32; 3],
    /// The light on it, once it is in view.
    pub light: Option<SideLights>,
}

#[derive(Default)]
pub struct MovingBlocks {
    pieces: Vec<MovingPiece>,
    around: LoneBlockLight,
}

impl MovingBlocks {
    /// Finds the pieces of a frame `partial` ticks after the last tick.
    pub fn place(&mut self, world: &World, looks: BlockLooks<'_>, partial: f32) {
        self.pieces.clear();
        for block in world.moving_blocks() {
            let corner = block.at.map(f64::from);
            for piece in block.pieces(block.progress_at(partial)) {
                let class = looks.registry.render_class(piece.state);
                self.pieces.push(MovingPiece {
                    state: piece.state,
                    choice: looks.models.choice_at(piece.state, piece.lit_at),
                    at: std::array::from_fn(|axis| corner[axis] + f64::from(piece.offset[axis])),
                    translucent: class == BlockRenderClass::Translucent,
                    lit_at: piece.lit_at,
                    light: None,
                });
            }
        }
    }

    pub fn pieces(&self) -> &[MovingPiece] {
        &self.pieces
    }

    /// Finds the light on the pieces whose place `in_view` accepts.
    pub fn light_in_view(
        &mut self,
        world: &World,
        looks: BlockLooks<'_>,
        in_view: impl Fn([f64; 3]) -> bool,
    ) {
        for piece in &mut self.pieces {
            if in_view(piece.at) {
                piece.light = Some(self.around.look(
                    world,
                    looks.registry,
                    looks.models,
                    piece.state,
                    piece.lit_at,
                    looks.smooth,
                ));
            }
        }
    }
}
