//! The blocks of a scenario as the client itself sees them: its physics and its fluid.

use std::error::Error;
use std::sync::OnceLock;

use mako_physics_v774::collision::{classify_block, classify_fluid};
use mako_physics_v774::{BlockPhysics, FluidState};
use mako_world_v774::BlockRegistry;

#[path = "../game_blocks/mod.rs"]
mod game_blocks;

pub fn registry() -> Option<&'static BlockRegistry> {
    static REGISTRY: OnceLock<Option<BlockRegistry>> = OnceLock::new();
    REGISTRY
        .get_or_init(|| game_blocks::game().ok().map(|game| game.registry))
        .as_ref()
}

/// A state like `minecraft:kelp[age=25]`; what it does not name has its default.
pub fn seen(state: &str) -> Result<(BlockPhysics, FluidState), Box<dyn Error>> {
    let registry = registry().ok_or("block registry")?;
    let unknown = || format!("unknown block state {state}");
    let (name, properties) = state.split_once('[').unwrap_or((state, ""));
    let mut found = registry.default_state(name).ok_or_else(unknown)?;
    let properties = properties.trim_end_matches(']').split(',');
    for (key, value) in properties.filter_map(|p| p.split_once('=')) {
        found = registry
            .with_property(found, key, value)
            .ok_or_else(unknown)?;
    }
    Ok((
        classify_block(registry, found),
        classify_fluid(registry, found),
    ))
}
