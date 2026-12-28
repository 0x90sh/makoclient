//! Reads the block states and bakes their models on all cores, block by block. `ModelSetV774`
//! then puts the results together in the order of the states.

use std::collections::HashMap;

use mako_assets::{
    BakedModel, Blockstate, ModelJsonCache, Variant, bake_variants_cached, blockstate_path,
};
use mako_world_v774::{BlockRegistry, BlockRenderClass, BlockState, BlockStateInfo};
use rayon::prelude::*;
use rustc_hash::FxHashMap;

use super::block_entities;
use super::models::has_clear_pixels;

/// The models one state shows.
pub(super) struct Pick {
    pub models: Vec<Variant>,
    pub multipart: bool,
    /// For each part the weighted models a block's position picks between, when there is a choice.
    pub parts: Option<Vec<Vec<(u32, Variant)>>>,
}

impl Pick {
    pub fn new(blockstate: &Blockstate, info: &BlockStateInfo) -> Self {
        let properties: Vec<(&str, &str)> = info
            .properties
            .iter()
            .map(|(k, v)| (k.as_ref(), v.as_ref()))
            .collect();
        let owned = |part: Vec<(u32, &Variant)>| {
            let part = part.into_iter();
            part.map(|(weight, variant)| (weight, variant.clone()))
                .collect()
        };
        Self {
            models: blockstate
                .resolve(&properties)
                .into_iter()
                .cloned()
                .collect(),
            multipart: blockstate.is_multipart(),
            parts: blockstate
                .choices(&properties)
                .map(|parts| parts.into_iter().map(owned).collect()),
        }
    }
}

/// What was found for one block. Whatever is missing here is read again when it is needed.
#[derive(Default)]
pub(super) struct Prebaked {
    pub picks: FxHashMap<BlockState, Pick>,
    pub models: FxHashMap<Vec<Variant>, Option<BakedModel>>,
    pub clear_pixels: HashMap<String, bool>,
}

const BLOCKS_PER_JOB: usize = 8;

/// `reader` makes a reader of the game's files for each thread.
pub(super) fn prebake<R>(registry: &BlockRegistry, reader: impl Fn() -> R + Sync) -> Prebaked
where
    R: FnMut(&str) -> Option<Vec<u8>>,
{
    let blocks = state_runs(registry);
    let parts: Vec<Prebaked> = blocks
        .par_iter()
        .with_min_len(BLOCKS_PER_JOB)
        .map_init(
            || (reader(), ModelJsonCache::default()),
            |(read, json), states| prebake_block(registry, states.clone(), read, json),
        )
        .collect();
    let mut all = Prebaked::default();
    for part in parts {
        all.picks.extend(part.picks);
        all.models.extend(part.models);
        all.clear_pixels.extend(part.clear_pixels);
    }
    all
}

/// The ranges of states that belong to one block.
fn state_runs(registry: &BlockRegistry) -> Vec<std::ops::Range<u32>> {
    let block = |state: u32| registry.state(state).map(|info| info.block);
    let mut runs: Vec<std::ops::Range<u32>> = Vec::with_capacity(registry.block_count());
    for state in 0..registry.state_count() as u32 {
        match runs.last_mut() {
            Some(run) if block(run.start) == block(state) => run.end = state + 1,
            _ => runs.push(state..state + 1),
        }
    }
    runs
}

fn prebake_block(
    registry: &BlockRegistry,
    states: std::ops::Range<u32>,
    read: &mut dyn FnMut(&str) -> Option<Vec<u8>>,
    json: &mut ModelJsonCache,
) -> Prebaked {
    let mut out = Prebaked::default();
    let Some(entry) = registry.block(states.start) else {
        return out;
    };
    if matches!(
        entry.render_class,
        BlockRenderClass::Air | BlockRenderClass::Liquid
    ) {
        return out;
    }
    let mut blockstate = None;
    for state in states {
        let Some(info) = registry.state(state) else {
            continue;
        };
        if block_entities::shape_of(&entry.short_name, &info.properties).is_some() {
            continue;
        }
        if blockstate.is_none() {
            blockstate = read(&blockstate_path(&entry.short_name))
                .and_then(|bytes| Blockstate::parse(&bytes));
        }
        let Some(blockstate) = &blockstate else {
            return out;
        };
        let pick = Pick::new(blockstate, info);
        let single = pick.parts.iter().flatten().flatten();
        let lists = single
            .map(|(_, variant)| std::slice::from_ref(variant))
            .chain([pick.models.as_slice()]);
        for list in lists {
            if list.is_empty() || out.models.contains_key(list) {
                continue;
            }
            let model = bake_variants_cached(read, &list.iter().collect::<Vec<_>>(), json);
            if entry.render_class == BlockRenderClass::Opaque {
                for quad in model.iter().flat_map(|model| &model.quads) {
                    if !out.clear_pixels.contains_key(&quad.texture) {
                        let clear = has_clear_pixels(read, &quad.texture);
                        out.clear_pixels.insert(quad.texture.clone(), clear);
                    }
                }
            }
            out.models.insert(list.to_vec(), model);
        }
        out.picks.insert(state, pick);
    }
    out
}
