//! Block feedback in the 1.21.11 world: the destroy-stage crack on the block
//! being mined and the selection outline on the block under the crosshair,
//! both following the block's model.

use glam::Vec3;
use mako_render::crack::{Crack, FaceCrack};
use mako_render::outline::MAX_OUTLINE_BOXES;
use mako_render::v774::{ModelSetV774, V774Model};
use mako_world_v774::position::outline_offset;
use mako_world_v774::{BlockRegistry, BlockState};

const STAGES: u8 = 10;

type Box3 = [[f32; 3]; 2];

const CUBE: Box3 = [[0.0; 3], [1.0; 3]];

/// What a crack is drawn on: the block's own faces, or the unit cube when it
/// has no model.
#[derive(Debug, PartialEq)]
pub enum BlockCrack {
    Cube(Crack),
    Faces(FaceCrack),
}

fn contains(outer: &Box3, inner: &Box3) -> bool {
    (0..3).all(|axis| outer[0][axis] <= inner[0][axis] && inner[1][axis] <= outer[1][axis])
}

/// The models the block at `at` is drawn with.
fn drawn_models(
    models: &ModelSetV774,
    state: BlockState,
    at: [i32; 3],
) -> impl Iterator<Item = &V774Model> {
    let placed = models.placed_models(state, at);
    let single = placed.is_none().then(|| models.model(state)).flatten();
    single.into_iter().chain(placed.into_iter().flatten())
}

/// The outline of a block the chunk mesh draws nothing for.
fn unmodelled_box(short_name: &str) -> Box3 {
    let px = |v: f32| v / 16.0;
    match short_name {
        "decorated_pot" => [[px(1.0), 0.0, px(1.0)], [px(15.0), 1.0, px(15.0)]],
        "conduit" => [[px(5.0); 3], [px(11.0); 3]],
        "end_portal" => [[0.0, px(6.0), 0.0], [1.0, px(12.0), 1.0]],
        _ => CUBE,
    }
}

/// The boxes to outline for a block state at `at`, in block units. Liquids and air
/// have none and a state without a model is the full cube. Boxes inside
/// another box are dropped, and a shape of more boxes than the renderer draws
/// becomes the one box around all of them.
pub fn shape_boxes(
    models: &ModelSetV774,
    registry: &BlockRegistry,
    state: Option<BlockState>,
    at: [i32; 3],
) -> Vec<Box3> {
    let Some(state) = state.filter(|&state| !registry.is_air(state)) else {
        return Vec::new();
    };
    let Some(model) = models.model(state) else {
        return vec![unmodelled_box(
            registry.short_name(state).unwrap_or_default(),
        )];
    };
    if model.is_liquid {
        return Vec::new();
    }
    let mut kept: Vec<Box3> = Vec::new();
    for candidate in drawn_models(models, state, at).flat_map(|model| models.boxes(model)) {
        if kept.iter().any(|keep| contains(keep, candidate)) {
            continue;
        }
        kept.retain(|keep| !contains(candidate, keep));
        kept.push(*candidate);
    }
    let name = registry.short_name(state).unwrap_or_default();
    let shift = outline_offset(name, at[0], at[2]).map(|v| v as f32);
    for part in &mut kept {
        for corner in part.iter_mut() {
            *corner = (Vec3::from_array(*corner) + Vec3::from_array(shift)).to_array();
        }
    }
    match kept.len() {
        0 => vec![CUBE],
        1..=MAX_OUTLINE_BOXES => kept,
        _ => vec![bounds(&kept)],
    }
}

/// The world-space outline boxes of the block under the crosshair.
pub fn outline(block: [i32; 3], shape: &[Box3]) -> Vec<(Vec3, Vec3)> {
    let origin = Vec3::new(block[0] as f32, block[1] as f32, block[2] as f32);
    shape
        .iter()
        .map(|[min, max]| {
            (
                origin + Vec3::from_array(*min),
                origin + Vec3::from_array(*max),
            )
        })
        .collect()
}

/// The box around a shape, used where one box is enough (the particle spawn
/// area). The unit cube for a shapeless block.
pub fn bounds(shape: &[Box3]) -> Box3 {
    let Some(first) = shape.first() else {
        return CUBE;
    };
    let mut union = *first;
    for part in &shape[1..] {
        for axis in 0..3 {
            union[0][axis] = union[0][axis].min(part[0][axis]);
            union[1][axis] = union[1][axis].max(part[1][axis]);
        }
    }
    union
}

/// The destroy-stage texture for a dig progress of 0 to 1: stage 0 to 9 in
/// steps of a tenth. `None` for a progress that is not a number.
pub fn crack_stage(progress: f32) -> Option<u8> {
    if progress.is_nan() {
        return None;
    }
    Some(((progress.clamp(0.0, 1.0) * f32::from(STAGES)) as u8).min(STAGES - 1))
}

pub fn crack(
    dig: Option<([i32; 3], f32)>,
    models: &ModelSetV774,
    registry: &BlockRegistry,
    state: Option<BlockState>,
) -> Option<BlockCrack> {
    let (block, progress) = dig?;
    let stage = crack_stage(progress)?;
    if shape_boxes(models, registry, state, block).is_empty() {
        return None;
    }
    let faces: Vec<_> = state.map_or_else(Vec::new, |state| {
        let shift = Vec3::from_array(models.offset(registry, state, block));
        drawn_models(models, state, block)
            .flat_map(|model| models.faces(model))
            .map(|face| face.map(|corner| (Vec3::from_array(corner) + shift).to_array()))
            .collect()
    });
    if faces.is_empty() {
        let min = Vec3::new(block[0] as f32, block[1] as f32, block[2] as f32);
        return Some(BlockCrack::Cube(Crack {
            block,
            min,
            max: min + Vec3::ONE,
            stage,
            model: None,
        }));
    }
    Some(BlockCrack::Faces(FaceCrack {
        block,
        stage,
        faces,
    }))
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;

    const REPORT: &[u8] = br#"{
        "minecraft:air": {"states": [{"id": 0, "default": true}]},
        "minecraft:stone": {"states": [{"id": 1, "default": true}]},
        "minecraft:stone_slab": {"states": [{"id": 2, "default": true}]},
        "minecraft:oak_stairs": {"states": [{"id": 3, "default": true}]},
        "minecraft:dandelion": {"states": [{"id": 4, "default": true}]},
        "minecraft:water": {"states": [{"id": 5, "default": true, "properties": {"level": "0"}}]},
        "minecraft:mystery": {"states": [{"id": 6, "default": true}]},
        "minecraft:lattice": {"states": [{"id": 7, "default": true}]},
        "minecraft:grass_block": {"states": [{"id": 8, "default": true}]}
    }"#;

    fn element(from: &str, to: &str, extra: &str) -> String {
        format!(
            r##"{{"from": {from}, "to": {to}, {extra} "faces": {{"up": {{"texture": "#t"}}, "north": {{"texture": "#t"}}}}}}"##
        )
    }

    fn model(elements: &[String]) -> String {
        format!(
            r##"{{"textures": {{"t": "minecraft:block/stone", "particle": "minecraft:block/stone"}}, "elements": [{}]}}"##,
            elements.join(",")
        )
    }

    fn assets() -> HashMap<String, Vec<u8>> {
        let mut files = HashMap::new();
        let mut put = |name: &str, model_json: String| {
            files.insert(
                format!("assets/minecraft/blockstates/{name}.json"),
                format!(r#"{{"variants": {{"": {{"model": "minecraft:block/{name}"}}}}}}"#)
                    .into_bytes(),
            );
            files.insert(
                format!("assets/minecraft/models/block/{name}.json"),
                model_json.into_bytes(),
            );
        };
        put("stone", model(&[element("[0, 0, 0]", "[16, 16, 16]", "")]));
        put(
            "stone_slab",
            model(&[element("[0, 0, 0]", "[16, 8, 16]", "")]),
        );
        put(
            "oak_stairs",
            model(&[
                element("[0, 0, 0]", "[16, 8, 16]", ""),
                element("[8, 8, 0]", "[16, 16, 16]", ""),
            ]),
        );
        put(
            "dandelion",
            model(&[
                element(
                    "[0.8, 0, 8]",
                    "[15.2, 16, 8]",
                    r#""rotation": {"origin": [8, 8, 8], "axis": "y", "angle": 45},"#,
                ),
                element(
                    "[8, 0, 0.8]",
                    "[8, 16, 15.2]",
                    r#""rotation": {"origin": [8, 8, 8], "axis": "y", "angle": 45},"#,
                ),
            ]),
        );
        put(
            "lattice",
            model(
                &(0..10)
                    .map(|i| element(&format!("[{i}, 0, 0]"), &format!("[{}, 1, 1]", i + 1), ""))
                    .collect::<Vec<_>>(),
            ),
        );
        put(
            "grass_block",
            model(&[
                element("[0, 0, 0]", "[16, 16, 16]", ""),
                element("[0, 0, 0]", "[16, 16, 16]", ""),
            ]),
        );
        files
    }

    struct Fixture {
        registry: BlockRegistry,
        models: ModelSetV774,
    }

    fn fixture() -> Fixture {
        let registry = BlockRegistry::from_blocks_report(REPORT).unwrap();
        let files = assets();
        let models = ModelSetV774::build(&registry, &mut |path| files.get(path).cloned());
        Fixture { registry, models }
    }

    fn shape(fx: &Fixture, state: BlockState) -> Vec<Box3> {
        shape_boxes(&fx.models, &fx.registry, Some(state), [0; 3])
    }

    #[test]
    fn stage_is_the_tenth_of_progress_capped_at_nine() {
        assert_eq!(crack_stage(0.0), Some(0));
        assert_eq!(crack_stage(0.099), Some(0));
        assert_eq!(crack_stage(0.1), Some(1));
        assert_eq!(crack_stage(0.55), Some(5));
        assert_eq!(crack_stage(0.999), Some(9));
        assert_eq!(crack_stage(1.0), Some(9));
        assert_eq!(crack_stage(7.0), Some(9));
        assert_eq!(crack_stage(-1.0), Some(0));
        assert_eq!(crack_stage(f32::NAN), None);
    }

    #[test]
    fn a_full_cube_and_a_block_without_a_model_outline_the_unit_cube() {
        let fx = fixture();
        assert_eq!(shape(&fx, 1), vec![CUBE]);
        assert_eq!(shape(&fx, 6), vec![CUBE]);
        let (min, max) = outline([-3, 64, 7], &shape(&fx, 1))[0];
        assert_eq!(min, Vec3::new(-3.0, 64.0, 7.0));
        assert_eq!(max, Vec3::new(-2.0, 65.0, 8.0));
    }

    #[test]
    fn a_slab_outlines_its_half() {
        let fx = fixture();
        assert_eq!(shape(&fx, 2), vec![[[0.0; 3], [1.0, 0.5, 1.0]]]);
        let (min, max) = outline([4, 70, 4], &shape(&fx, 2))[0];
        assert_eq!(min, Vec3::new(4.0, 70.0, 4.0));
        assert_eq!(max, Vec3::new(5.0, 70.5, 5.0));
    }

    #[test]
    fn stairs_outline_both_element_boxes() {
        let fx = fixture();
        assert_eq!(
            shape(&fx, 3),
            vec![
                [[0.0; 3], [1.0, 0.5, 1.0]],
                [[0.5, 0.5, 0.0], [1.0, 1.0, 1.0]]
            ]
        );
    }

    #[test]
    fn a_flower_cross_outlines_the_footprint_of_its_planes() {
        let fx = fixture();
        let boxes = shape(&fx, 4);
        assert_eq!(boxes.len(), 1);
        let [mut min, mut max] = boxes[0];
        // At the origin the seed is zero, which shifts a flower a quarter block north-west.
        for axis in [0, 2] {
            min[axis] += 0.25;
            max[axis] += 0.25;
        }
        assert!(min[0] > 0.1 && min[0] < 0.3 && max[0] > 0.7 && max[0] < 0.9);
        assert!(min[2] > 0.1 && min[2] < 0.3 && max[2] > 0.7 && max[2] < 0.9);
        assert_eq!((min[1], max[1]), (0.0, 1.0));
    }

    #[test]
    fn duplicate_elements_collapse_and_air_and_liquids_have_no_outline() {
        let fx = fixture();
        assert_eq!(shape(&fx, 8), vec![CUBE]);
        assert!(shape(&fx, 0).is_empty());
        assert!(shape(&fx, 5).is_empty());
        assert!(shape_boxes(&fx.models, &fx.registry, None, [0; 3]).is_empty());
    }

    #[test]
    fn a_shape_of_too_many_boxes_becomes_one_box_around_them() {
        let fx = fixture();
        let boxes = shape(&fx, 7);
        assert_eq!(boxes.len(), 1);
        assert_eq!(boxes[0][0], [0.0; 3]);
        assert!((boxes[0][1][0] - 10.0 / 16.0).abs() < 1e-6);
        assert_eq!(bounds(&[]), CUBE);
        assert_eq!(
            bounds(&[
                [[0.0, 0.0, 0.0], [0.5, 0.5, 0.5]],
                [[0.5, 0.5, 0.5], [1.0, 1.0, 1.0]]
            ]),
            CUBE
        );
    }

    #[test]
    fn the_crack_follows_the_model_faces_or_falls_back_to_the_cube() {
        let fx = fixture();
        let dig = Some(([4, 70, -2], 0.42));
        assert_eq!(crack(None, &fx.models, &fx.registry, Some(1)), None);
        let Some(BlockCrack::Faces(faces)) = crack(dig, &fx.models, &fx.registry, Some(2)) else {
            panic!("a slab crack follows its faces");
        };
        assert_eq!(faces.block, [4, 70, -2]);
        assert_eq!(faces.stage, 4);
        assert_eq!(faces.faces.len(), 2);
        assert!(faces.faces.iter().flatten().all(|c| c[1] <= 0.5));
        let Some(BlockCrack::Cube(cube)) = crack(dig, &fx.models, &fx.registry, Some(6)) else {
            panic!("no model, so the cube");
        };
        assert_eq!(cube.min, Vec3::new(4.0, 70.0, -2.0));
        assert_eq!(cube.max, Vec3::new(5.0, 71.0, -1.0));
        assert_eq!(crack(dig, &fx.models, &fx.registry, Some(0)), None);
        assert_eq!(crack(dig, &fx.models, &fx.registry, Some(5)), None);
        assert_eq!(
            crack(Some(([0; 3], f32::NAN)), &fx.models, &fx.registry, Some(1)),
            None
        );
    }
}
