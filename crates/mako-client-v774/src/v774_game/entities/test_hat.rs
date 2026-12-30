//! A made-up hat for the tests and for the pictures of the shot tool: a box with a different colour on each
//! side and a peak at the front, so a picture tells which way round it sits.

use std::sync::Arc;

use mako_assets::Image;
use mako_client_cosmetics::cosmetics::ItemMeta;
use mako_client_cosmetics::model_cosmetics::ModelItem;
use mako_render::{Attach, CosmeticModel};

const SIZE: u32 = 64;
/// In the order of a box's faces: front red, back blue, right green, left yellow, top white, underside pink.
pub const COLOURS: [[u8; 3]; 6] = [
    [220, 30, 30],
    [30, 60, 220],
    [30, 180, 60],
    [230, 210, 40],
    [245, 245, 245],
    [230, 60, 200],
];
/// Moves in every way the clients know, and shines.
#[cfg(feature = "dev")]
pub const MOVING: &str = r#","mako_animation":{"loop_seconds":4,"bob":1,"turns":1,"tilt":10,"glow":0.4,"sparkles":6}"#;

/// `more` are further keys of the geometry file.
pub fn hat(name: &str, attach: Attach, more: &str) -> ModelItem {
    let geometry = format!(
        r#"{{"format_version":"1.12.0","minecraft:geometry":[{{"description":{{"identifier":"geometry.test","texture_width":{SIZE},"texture_height":{SIZE}}},"bones":[{{"name":"hat","cubes":[{{"origin":[-4,32,-4],"size":[8,6,8],"uv":[0,0]}},{{"origin":[-3,32,-7],"size":[6,1,3],"uv":[0,32]}}]}}]}}]{more}}}"#
    );
    let model = CosmeticModel::parse(geometry.as_bytes(), attach, (SIZE, SIZE))
        .expect("the geometry of the test hat");
    ModelItem {
        item: name.into(),
        label: name.into(),
        hint: "".into(),
        locked: "".into(),
        about: "".into(),
        order: 0,
        key: name.into(),
        attach,
        over_armour: false,
        texture: Arc::new(painted(&model)),
        model: Arc::new(model),
        meta: ItemMeta::default(),
    }
}

/// Each face filled with the colour of its side.
fn painted(model: &CosmeticModel) -> Image {
    let mut rgba = vec![0; (SIZE * SIZE * 4) as usize];
    for (quad, [r, g, b]) in model.quads().iter().zip(COLOURS.into_iter().cycle()) {
        let ends = |axis: usize| {
            let at = quad.uv.map(|uv| uv[axis] as usize);
            at.into_iter().min().unwrap_or(0)..at.into_iter().max().unwrap_or(0)
        };
        for y in ends(1) {
            for x in ends(0) {
                let at = (y * SIZE as usize + x) * 4;
                rgba[at..at + 4].copy_from_slice(&[r, g, b, 255]);
            }
        }
    }
    Image {
        width: SIZE,
        height: SIZE,
        rgba,
    }
}
