//! Item icons for the 1.21.11 HUD, built at runtime from the player's own jar.
//!
//! An item resolves through `items/<name>.json` to a model. Flat models
//! (`item/generated`) composite their `layerN` textures, block models with a
//! full cube draw an isometric cube, and anything else falls back to its
//! `particle` texture. Icons are 64x64 and live in the UI icon atlas.

use std::collections::{HashMap, VecDeque};
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::{Duration, Instant};

use mako_assets::{
    Image, MISSING_MODEL, decode_png, is_model_texture, look_parts, missing_texture,
};
use mako_render::ui::{GLINT_MAPS, ICON_SIZE, ICON_SLOTS};
use mako_render::v774::block_entities::{
    DOWN, DRAGON_TEXTURE, EAST, NORTH, SOUTH, ShapeQuad, UP, WEST, banner_item_quads, shape_of,
    skull_of, worn_dragon_quads, worn_skull_quads,
};
use mako_render::v774::block_things::{
    POT_FACING, POT_OPPOSITE, POT_TILE, pot_base_quads, pot_wall_quad,
};
use mako_render::v774::entities::{ENTITY_GLINT_SCALE, ITEM_GLINT_SCALE};
use mako_render::v774::{GlintSprites, IconGlint, MobQuad, SpritePlace, golem_statue};
use serde_json::Value;

use crate::v774_special_items::{CLOTH, Special};

const SIZE: usize = ICON_SIZE as usize;
const MAX_PARENTS: usize = 16;
const POT_BASE_TEXTURE: f32 = 32.0;
const WHITE: u32 = 0xff_ffff;
const DEFAULT_GRASS: u32 = 0x7c_bd6b;
const DEFAULT_FOLIAGE: u32 = 0x59_ae30;
pub type Reader = Box<dyn FnMut(&str) -> Option<Vec<u8>> + Send>;

struct Canvas {
    rgba: Vec<u8>,
}

impl Canvas {
    fn new() -> Self {
        Self {
            rgba: vec![0; SIZE * SIZE * 4],
        }
    }

    fn over(&mut self, x: usize, y: usize, src: [u8; 4]) {
        let at = (y * SIZE + x) * 4;
        let alpha = f32::from(src[3]) / 255.0;
        let dst_alpha = f32::from(self.rgba[at + 3]) / 255.0;
        let out = alpha + dst_alpha * (1.0 - alpha);
        if out <= 0.0 {
            return;
        }
        for (offset, value) in src.iter().take(3).enumerate() {
            let below = f32::from(self.rgba[at + offset]) * dst_alpha * (1.0 - alpha);
            let blended = f32::from(*value) * alpha + below;
            self.rgba[at + offset] = (blended / out).round() as u8;
        }
        self.rgba[at + 3] = (out * 255.0).round() as u8;
    }

    /// Lays a finished icon over what is there.
    fn lay(&mut self, icon: &Image) {
        for (index, pixel) in icon.rgba.as_chunks::<4>().0.iter().enumerate() {
            self.over(index % SIZE, index / SIZE, *pixel);
        }
    }

    fn into_image(self) -> Image {
        Image {
            width: ICON_SIZE,
            height: ICON_SIZE,
            rgba: self.rgba,
        }
    }
}

fn asset_path(id: &str, folder: &str, extension: &str) -> String {
    let (namespace, path) = id.split_once(':').unwrap_or(("minecraft", id));
    format!("assets/{namespace}/{folder}/{path}.{extension}")
}

fn read_json(read: &mut Reader, path: &str) -> Option<Value> {
    serde_json::from_slice(&read(path)?).ok()
}

pub(crate) fn strip_namespace(id: &str) -> &str {
    id.strip_prefix("minecraft:").unwrap_or(id)
}

/// Picks one model of an item definition: the model itself, or the first
/// plausible branch of a conditional, select, range or composite node.
fn pick_model(node: &Value) -> Option<(String, Vec<Value>)> {
    if node
        .get("type")
        .and_then(Value::as_str)
        .map(strip_namespace)
        == Some("model")
    {
        let tints = node
            .get("tints")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        return Some((node.get("model")?.as_str()?.to_string(), tints));
    }
    if let Some(base) = node.get("base").and_then(Value::as_str) {
        return Some((base.to_string(), Vec::new()));
    }
    if let Some(found) = gui_case(node).and_then(pick_model) {
        return Some(found);
    }
    for key in ["fallback", "on_false", "on_true"] {
        if let Some(found) = node.get(key).and_then(pick_model) {
            return Some(found);
        }
    }
    for key in ["entries", "cases", "models"] {
        for entry in node
            .get(key)
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            if let Some(found) = pick_model(entry.get("model").unwrap_or(entry)) {
                return Some(found);
            }
        }
    }
    None
}

/// The case of a select on `display_context` that applies to a slot.
fn gui_case(node: &Value) -> Option<&Value> {
    let property = node.get("property")?.as_str()?;
    if strip_namespace(property) != "display_context" {
        return None;
    }
    let is_gui = |when: &Value| match when {
        Value::Array(values) => values.iter().any(|value| value == "gui"),
        value => value == "gui",
    };
    node.get("cases")?
        .as_array()?
        .iter()
        .find(|case| case.get("when").is_some_and(is_gui))?
        .get("model")
}

fn json_color(value: &Value) -> Option<u32> {
    if let Some(number) = value.as_i64() {
        return Some(number as u32 & WHITE);
    }
    let channels = value.as_array()?;
    let mut color = 0;
    for channel in channels.iter().take(3) {
        let byte = (channel.as_f64()?.clamp(0.0, 1.0) * 255.0).round() as u32;
        color = (color << 8) | byte;
    }
    (channels.len() >= 3).then_some(color)
}

fn tint_color(tint: &Value) -> u32 {
    let kind = tint
        .get("type")
        .and_then(Value::as_str)
        .map_or("", strip_namespace);
    let found = match kind {
        "constant" => tint.get("value").and_then(json_color),
        "grass" => Some(DEFAULT_GRASS),
        "foliage" => Some(DEFAULT_FOLIAGE),
        _ => tint.get("default").and_then(json_color),
    };
    found.unwrap_or(WHITE)
}

struct Model {
    textures: HashMap<String, String>,
    elements: Vec<Value>,
    generated: bool,
    /// The `display.gui` transform: rotation, translation (sixteenths) and scale.
    gui: Option<Gui>,
    /// `gui_light` is `front`: flat lighting instead of the side lights of block items.
    front_light: bool,
}

#[derive(Clone, Copy)]
struct Gui {
    rotation: [f32; 3],
    translation: [f32; 3],
    scale: [f32; 3],
}

/// What `block/block` gives every block item: the usual isometric view.
const BLOCK_GUI: Gui = Gui {
    rotation: [30.0, 225.0, 0.0],
    translation: [0.0; 3],
    scale: [0.625; 3],
};

/// The place of a model without a `display.gui`: as large as the slot, seen from the front.
const FRONT_GUI: Gui = Gui {
    rotation: [0.0; 3],
    translation: [0.0; 3],
    scale: [1.0; 3],
};

fn vec3(value: Option<&Value>, default: [f32; 3]) -> [f32; 3] {
    let Some(values) = value.and_then(Value::as_array) else {
        return default;
    };
    let mut out = default;
    for (slot, v) in out.iter_mut().zip(values) {
        *slot = v.as_f64().map_or(*slot, |v| v as f32);
    }
    out
}

fn resolve_model(read: &mut Reader, id: &str, depth: usize) -> Option<Model> {
    let id = strip_namespace(id);
    if matches!(id, "builtin/generated" | "item/generated") {
        return Some(Model {
            textures: HashMap::new(),
            elements: Vec::new(),
            generated: true,
            gui: None,
            front_light: false,
        });
    }
    if id.starts_with("builtin/") || depth > MAX_PARENTS {
        return None;
    }
    let json = read_json(read, &asset_path(id, "models", "json"))?;
    let mut model = match json.get("parent").and_then(Value::as_str) {
        Some(parent) => resolve_model(read, parent, depth + 1).unwrap_or(Model {
            textures: HashMap::new(),
            elements: Vec::new(),
            generated: false,
            gui: None,
            front_light: false,
        }),
        None => Model {
            textures: HashMap::new(),
            elements: Vec::new(),
            generated: false,
            gui: None,
            front_light: false,
        },
    };
    if let Some(textures) = json.get("textures").and_then(Value::as_object) {
        for (key, value) in textures {
            if let Some(value) = value.as_str() {
                model.textures.insert(key.clone(), value.to_string());
            }
        }
    }
    if let Some(elements) = json.get("elements").and_then(Value::as_array) {
        model.elements = elements.clone();
    }
    if let Some(gui) = json.get("display").and_then(|d| d.get("gui")) {
        model.gui = Some(Gui {
            rotation: vec3(gui.get("rotation"), [0.0; 3]),
            translation: vec3(gui.get("translation"), [0.0; 3]),
            scale: vec3(gui.get("scale"), [1.0; 3]),
        });
    }
    if let Some(light) = json.get("gui_light").and_then(Value::as_str) {
        model.front_light = light == "front";
    }
    Some(model)
}

impl Model {
    /// Makes the layers of a flat model faces, so that its `display.gui` applies to them.
    fn stand_up(&mut self) {
        let layer = |index: usize| {
            let name = format!("layer{index}");
            self.textures.contains_key(&name).then(|| {
                let front = 8.5 + index as f32 / 64.0;
                serde_json::json!({
                    "from": [0, 0, 7.5], "to": [16, 16, front],
                    "faces": {"south": {"texture": format!("#{name}"), "tintindex": index}},
                })
            })
        };
        self.elements = (0..).map_while(layer).collect();
        self.generated = false;
        self.front_light = true;
    }

    /// Takes away the faces whose colour hides them.
    fn hide(&mut self, tints: &[Option<u32>]) {
        for element in &mut self.elements {
            if let Some(faces) = element.get_mut("faces").and_then(Value::as_object_mut) {
                faces.retain(|_, face| {
                    let index = face.get("tintindex").and_then(Value::as_u64);
                    index.and_then(|index| tints.get(index as usize)) != Some(&None)
                });
            }
        }
    }

    fn texture<'a>(&'a self, reference: &'a str) -> Option<&'a str> {
        let mut current = reference;
        for _ in 0..MAX_PARENTS {
            match current.strip_prefix('#') {
                Some(key) => current = self.textures.get(key)?,
                None => return Some(current),
            }
        }
        None
    }
}

/// What a texture that is not there is called in a model.
const MISSING_TEXTURE: &str = "minecraft:block/builtin_missing";

/// A block with the missing texture on every side, seen from the front.
fn missing_model() -> Model {
    let face = || serde_json::json!({"texture": MISSING_TEXTURE});
    let faces = ["down", "up", "north", "south", "west", "east"].map(|side| (side.into(), face()));
    let block = serde_json::json!({
        "from": [0, 0, 0], "to": [16, 16, 16],
        "faces": Value::Object(faces.into_iter().collect()),
    });
    Model {
        textures: HashMap::new(),
        elements: vec![block],
        generated: false,
        gui: None,
        front_light: false,
    }
}

fn load_texture(read: &mut Reader, id: &str) -> Option<Image> {
    if id == MISSING_TEXTURE {
        return Some(missing_texture());
    }
    let image = decode_png(&read(&asset_path(id, "textures", "png"))?).ok()?;
    if image.height <= image.width {
        return Some(image);
    }
    let frame = (image.width as usize) * (image.width as usize) * 4;
    Some(Image {
        width: image.width,
        height: image.width,
        rgba: image.rgba[..frame].to_vec(),
    })
}

fn sample(image: &Image, u: f32, v: f32) -> [u8; 4] {
    let x = ((u * image.width as f32) as usize).min(image.width as usize - 1);
    let y = ((v * image.height as f32) as usize).min(image.height as usize - 1);
    let at = (y * image.width as usize + x) * 4;
    [
        image.rgba[at],
        image.rgba[at + 1],
        image.rgba[at + 2],
        image.rgba[at + 3],
    ]
}

fn modulate(pixel: [u8; 4], tint: u32, shade: f32) -> [u8; 4] {
    let scale = |value: u8, tint: u32| {
        (f32::from(value) * (tint & 0xff) as f32 / 255.0 * shade).round() as u8
    };
    [
        scale(pixel[0], tint >> 16),
        scale(pixel[1], tint >> 8),
        scale(pixel[2], tint),
        pixel[3],
    ]
}

fn draw_flat(canvas: &mut Canvas, image: &Image, tint: u32) {
    for y in 0..SIZE {
        for x in 0..SIZE {
            let pixel = sample(
                image,
                (x as f32 + 0.5) / SIZE as f32,
                (y as f32 + 0.5) / SIZE as f32,
            );
            canvas.over(x, y, modulate(pixel, tint, 1.0));
        }
    }
}

type Vec3 = [f32; 3];

fn rotate_x(v: Vec3, degrees: f32) -> Vec3 {
    let (s, c) = degrees.to_radians().sin_cos();
    [v[0], c * v[1] - s * v[2], s * v[1] + c * v[2]]
}

fn rotate_y(v: Vec3, degrees: f32) -> Vec3 {
    let (s, c) = degrees.to_radians().sin_cos();
    [c * v[0] + s * v[2], v[1], -s * v[0] + c * v[2]]
}

fn rotate_z(v: Vec3, degrees: f32) -> Vec3 {
    let (s, c) = degrees.to_radians().sin_cos();
    [c * v[0] - s * v[1], s * v[0] + c * v[1], v[2]]
}

/// The corner of a face and its texture directions inside an element box: the point where
/// the texture's top left is, and the steps along u and v.
pub(crate) fn face_frame(name: &str, from: Vec3, to: Vec3) -> Option<(Vec3, Vec3, Vec3)> {
    let (dx, dy, dz) = (to[0] - from[0], to[1] - from[1], to[2] - from[2]);
    Some(match name {
        "north" => ([to[0], to[1], from[2]], [-dx, 0.0, 0.0], [0.0, -dy, 0.0]),
        "south" => ([from[0], to[1], to[2]], [dx, 0.0, 0.0], [0.0, -dy, 0.0]),
        "east" => ([to[0], to[1], to[2]], [0.0, 0.0, -dz], [0.0, -dy, 0.0]),
        "west" => ([from[0], to[1], from[2]], [0.0, 0.0, dz], [0.0, -dy, 0.0]),
        "up" => ([from[0], to[1], from[2]], [dx, 0.0, 0.0], [0.0, 0.0, dz]),
        "down" => ([from[0], from[1], to[2]], [dx, 0.0, 0.0], [0.0, 0.0, -dz]),
        _ => return None,
    })
}

/// The texture rectangle a face shows when the model gives no `uv`.
fn default_uv(name: &str, from: Vec3, to: Vec3) -> [f32; 4] {
    match name {
        "north" => [16.0 - to[0], 16.0 - to[1], 16.0 - from[0], 16.0 - from[1]],
        "south" => [from[0], 16.0 - to[1], to[0], 16.0 - from[1]],
        "east" => [16.0 - to[2], 16.0 - to[1], 16.0 - from[2], 16.0 - from[1]],
        "west" => [from[2], 16.0 - to[1], to[2], 16.0 - from[1]],
        "up" => [from[0], from[2], to[0], to[2]],
        _ => [from[0], 16.0 - to[2], to[0], 16.0 - from[2]],
    }
}

/// The brightest white the real client shows in a slot: 252 of 255.
const SLOT_WHITE: f32 = 252.0 / 255.0;

/// How bright a face is in a slot: a base and two lamps. Measured on 154 faces of white cubes in 36
/// turns, for both values of a model's `gui_light` (`1.21.11-item-shade`, oracle run 52183692552).
fn slot_shade(normal: Vec3, front_light: bool) -> f32 {
    let lamps = if front_light {
        [[-0.2184, 0.1662, 0.9616], [-0.2203, 0.9711, 0.0918]]
    } else {
        [[-0.9331, 0.2597, -0.2487], [-0.1081, 0.9766, 0.1862]]
    };
    let lit = |lamp: Vec3| {
        let facing: f32 = lamp.iter().zip(normal).map(|(a, b)| a * b).sum();
        0.6 * facing.max(0.0)
    };
    SLOT_WHITE * (0.4 + lit(lamps[0]) + lit(lamps[1])).min(1.0)
}

/// A textured parallelogram in icon pixels with a depth.
struct Patch {
    origin: [f32; 3],
    u: [f32; 3],
    v: [f32; 3],
    uv: [f32; 4],
    /// Clockwise quarter turns of the texture on the face (the face's `rotation` / 90).
    turns: u8,
    /// The texture's name.
    texture: String,
    image: Image,
    tint: u32,
    shade: f32,
}

/// Where in the uv rectangle (0..1 on both axes) a face point `(s, t)` samples when the
/// texture is turned clockwise by `turns` quarter turns. A turn swaps the axes, so it
/// cannot be expressed by reordering the uv corners (that only mirrors).
fn turn_st(turns: u8, s: f32, t: f32) -> (f32, f32) {
    match turns % 4 {
        1 => (t, 1.0 - s),
        2 => (1.0 - s, 1.0 - t),
        3 => (1.0 - t, s),
        _ => (s, t),
    }
}

impl Patch {
    /// The icon's pixels whose middle lies on the face: their index, the depth there and what the
    /// texture shows there, 0 to 1 over it.
    fn pixels(&self, mut each: impl FnMut(usize, f32, [f32; 2])) {
        let ([ox, oy, oz], u, v) = (self.origin, self.u, self.v);
        let det = u[0] * v[1] - u[1] * v[0];
        if det.abs() < 1e-4 {
            return;
        }
        let reach = |axis: usize| {
            let ends = [0.0, u[axis], v[axis], u[axis] + v[axis]].map(|d| self.origin[axis] + d);
            let first = ends.into_iter().fold(f32::MAX, f32::min).floor().max(0.0);
            let last = ends.into_iter().fold(f32::MIN, f32::max).ceil();
            first as usize..=last.min(SIZE as f32 - 1.0) as usize
        };
        for y in reach(1) {
            for x in reach(0) {
                let (px, py) = (x as f32 + 0.5 - ox, y as f32 + 0.5 - oy);
                let s = (px * v[1] - py * v[0]) / det;
                let t = (u[0] * py - u[1] * px) / det;
                if !(0.0..1.0).contains(&s) || !(0.0..1.0).contains(&t) {
                    continue;
                }
                let (ts, tt) = turn_st(self.turns, s, t);
                let [u0, v0, u1, v1] = self.uv;
                let at = [(u0 + ts * (u1 - u0)) / 16.0, (v0 + tt * (v1 - v0)) / 16.0];
                let z = oz + s * u[2] + t * v[2];
                each(y * SIZE + x, z, at.map(|c| c.clamp(0.0, 0.999)));
            }
        }
    }
}

fn fill_patch(canvas: &mut Canvas, depth: &mut [f32], patch: &Patch) {
    patch.pixels(|at, z, [u, v]| {
        if z < depth[at] {
            return;
        }
        let pixel = sample(&patch.image, u, v);
        if pixel[3] < 26 {
            return;
        }
        depth[at] = z;
        if pixel[3] == 255 {
            canvas.rgba[at * 4..at * 4 + 4].fill(0);
        }
        let shown = modulate(pixel, patch.tint, patch.shade);
        canvas.over(at % SIZE, at / SIZE, shown);
    });
}

/// How far two faces may lie apart, in blocks, and still both show their glint.
const SAME_DEPTH: f32 = 1e-4;

/// Where the glint lies on each pixel of a block model's icon ([`IconGlint::Faces`]). It follows the
/// face's texture in the block atlas. Clear pixels show none, but where a face is drawn, every other
/// face at the same depth adds its own, even with a clear pixel: the side of a grass block shows the
/// glint of the dirt and of the green on it (oracle run 52348848430).
/// `tiles` is how often the glint fits in the textures' atlas.
fn glint_maps(
    patches: &[Patch],
    tiles: f32,
    place: impl Fn(&str) -> Option<SpritePlace>,
) -> Vec<Image> {
    let (mut canvas, mut depth) = (Canvas::new(), vec![f32::MIN; SIZE * SIZE]);
    for patch in patches {
        fill_patch(&mut canvas, &mut depth, patch);
    }
    let mut maps: Vec<Canvas> = Vec::new();
    let mut shown = vec![0; SIZE * SIZE];
    for patch in patches {
        let Some(place) = place(&patch.texture) else {
            continue;
        };
        patch.pixels(|at, z, point| {
            if (z - depth[at]).abs() > SAME_DEPTH || shown[at] == GLINT_MAPS {
                return;
            }
            if maps.len() == shown[at] {
                maps.push(Canvas::new());
            }
            maps[shown[at]].rgba[at * 4..at * 4 + 4]
                .copy_from_slice(&place.map_texel(point, tiles));
            shown[at] += 1;
        });
    }
    maps.into_iter().map(Canvas::into_image).collect()
}

/// Draws the model's elements the way the GUI does: the `display.gui` turn, an orthographic
/// view and a depth buffer, so slabs, carpets, stairs and fences look like their blocks.
fn draw_elements(
    canvas: &mut Canvas,
    read: &mut Reader,
    model: &Model,
    tints: &[Value],
    skin: Option<&Image>,
) -> Option<()> {
    let patches = faces(read, model, tints, skin);
    let mut depth = vec![f32::MIN; SIZE * SIZE];
    for patch in &patches {
        fill_patch(canvas, &mut depth, patch);
    }
    (!patches.is_empty()).then_some(())
}

/// The faces that [`draw_elements`] draws, in their order.
fn faces(
    read: &mut Reader,
    model: &Model,
    tints: &[Value],
    // Takes the place of every texture: a head's own skin, the cloth of a banner or shield.
    skin: Option<&Image>,
) -> Vec<Patch> {
    let gui = model.gui.unwrap_or(BLOCK_GUI);
    let to_view = |p: Vec3| -> Vec3 {
        // Model units to blocks around the middle, then the display transform.
        let mut v = [
            (p[0] - 8.0) / 16.0 * gui.scale[0],
            (p[1] - 8.0) / 16.0 * gui.scale[1],
            (p[2] - 8.0) / 16.0 * gui.scale[2],
        ];
        v = rotate_z(v, gui.rotation[2]);
        v = rotate_y(v, gui.rotation[1]);
        v = rotate_x(v, gui.rotation[0]);
        [
            v[0] + gui.translation[0] / 16.0,
            v[1] + gui.translation[1] / 16.0,
            v[2] + gui.translation[2] / 16.0,
        ]
    };
    let normal_to_view = |n: Vec3| -> Vec3 {
        let v = rotate_z(n, gui.rotation[2]);
        let v = rotate_y(v, gui.rotation[1]);
        rotate_x(v, gui.rotation[0])
    };
    let mut patches = Vec::new();
    for element in &model.elements {
        let corner = |key: &str| -> Option<Vec3> {
            let values = element.get(key)?.as_array()?;
            Some([
                values.first()?.as_f64()? as f32,
                values.get(1)?.as_f64()? as f32,
                values.get(2)?.as_f64()? as f32,
            ])
        };
        let (Some(from), Some(to)) = (corner("from"), corner("to")) else {
            continue;
        };
        let turn = element.get("rotation").and_then(|r| {
            let origin = vec3(r.get("origin"), [8.0; 3]);
            let angle = r.get("angle")?.as_f64()? as f32;
            let axis = r.get("axis")?.as_str()?.to_string();
            Some((origin, angle, axis))
        });
        let turned = |p: Vec3| -> Vec3 {
            let Some((origin, angle, axis)) = &turn else {
                return p;
            };
            let local = [p[0] - origin[0], p[1] - origin[1], p[2] - origin[2]];
            let r = match axis.as_str() {
                "x" => rotate_x(local, *angle),
                "y" => rotate_y(local, *angle),
                _ => rotate_z(local, *angle),
            };
            [r[0] + origin[0], r[1] + origin[1], r[2] + origin[2]]
        };
        let Some(faces) = element.get("faces").and_then(Value::as_object) else {
            continue;
        };
        for (name, face) in faces {
            let frame = face
                .get("frame")
                .and_then(Value::as_array)
                .and_then(|values| {
                    let values: Vec<f32> = values
                        .iter()
                        .filter_map(Value::as_f64)
                        .map(|v| v as f32)
                        .collect();
                    (values.len() == 9).then(|| {
                        (
                            [values[0], values[1], values[2]],
                            [values[3], values[4], values[5]],
                            [values[6], values[7], values[8]],
                        )
                    })
                });
            let Some((corner0, u_step, v_step)) = frame.or_else(|| face_frame(name, from, to))
            else {
                continue;
            };
            let Some(texture) = face
                .get("texture")
                .and_then(Value::as_str)
                .and_then(|t| model.texture(t))
            else {
                continue;
            };
            let loaded = skin.cloned().or_else(|| load_texture(read, texture));
            let Some(image) = loaded else {
                continue;
            };
            let uv = face
                .get("uv")
                .and_then(Value::as_array)
                .and_then(|values| {
                    let values: Vec<f32> = values
                        .iter()
                        .filter_map(Value::as_f64)
                        .map(|v| v as f32)
                        .collect();
                    <[f32; 4]>::try_from(values).ok()
                })
                .unwrap_or_else(|| default_uv(name, from, to));
            // Face `rotation` turns the texture clockwise in steps of 90 degrees.
            let turns = face
                .get("rotation")
                .and_then(Value::as_i64)
                .map_or(0, |degrees| (degrees.rem_euclid(360) / 90) as u8);
            let tint = match face.get("tintindex").and_then(Value::as_u64) {
                Some(index) => tints.get(index as usize).map_or(WHITE, tint_color),
                None => WHITE,
            };
            let add = |a: Vec3, b: Vec3| [a[0] + b[0], a[1] + b[1], a[2] + b[2]];
            let p0 = turned(corner0);
            let pu = turned(add(corner0, u_step));
            let pv = turned(add(corner0, v_step));
            let (a, b, c) = (to_view(p0), to_view(pu), to_view(pv));
            let outward = match name.as_str() {
                "north" => [0.0, 0.0, -1.0],
                "south" => [0.0, 0.0, 1.0],
                "east" => [1.0, 0.0, 0.0],
                "west" => [-1.0, 0.0, 0.0],
                "up" => [0.0, 1.0, 0.0],
                _ => [0.0, -1.0, 0.0],
            };
            let outward = normal_to_view(outward);
            let shade = slot_shade(outward, model.front_light);
            // Screen: x right, y down, z toward the viewer.
            let screen = |p: Vec3| [32.5 + SIZE as f32 * p[0], 32.5 - SIZE as f32 * p[1], p[2]];
            let (sa, sb, sc) = (screen(a), screen(b), screen(c));
            let patch = Patch {
                origin: sa,
                u: [sb[0] - sa[0], sb[1] - sa[1], sb[2] - sa[2]],
                v: [sc[0] - sa[0], sc[1] - sa[1], sc[2] - sa[2]],
                uv,
                turns,
                texture: named(texture),
                image,
                tint,
                shade,
            };
            if outward[2] <= 0.0 && !model.front_light {
                continue;
            }
            patches.push(patch);
        }
    }
    // The inner cube of slime and honey shows through the outer one: the far faces come first.
    let glassy = |patch: &Patch| {
        let mut alphas = patch.image.rgba.iter().skip(3).step_by(4);
        alphas.any(|alpha| (26..255).contains(alpha))
    };
    if patches.iter().any(glassy) {
        let middle = |patch: &Patch| patch.origin[2] + (patch.u[2] + patch.v[2]) / 2.0;
        patches.sort_by(|a, b| middle(a).total_cmp(&middle(b)));
    }
    patches
}

fn draw_layers(
    canvas: &mut Canvas,
    read: &mut Reader,
    model: &Model,
    tints: &[Value],
) -> Option<()> {
    let mut drawn = false;
    for index in 0.. {
        let Some(texture) = model.textures.get(&format!("layer{index}")) else {
            break;
        };
        let image = load_texture(read, model.texture(texture)?)?;
        let tint = tints.get(index).map_or(WHITE, tint_color);
        draw_flat(canvas, &image, tint);
        drawn = true;
    }
    drawn.then_some(())
}

/// A box of an entity model as chests and conduits have it, its net upside down: the sides stand
/// on their heads, and the top and the underside begin at the south. All visible texels of the
/// real icons of the chest, the ender chest, the copper chest and the conduit are the same (run
/// 52185731957).
fn hanging_box(
    from: Vec3,
    to: Vec3,
    [u, v]: [f32; 2],
    texture: &str,
    (width, height): (f32, f32),
) -> Value {
    let ([x0, y0, z0], [x1, y1, z1]) = (from, to);
    let (w, h, d) = (x1 - x0, y1 - y0, z1 - z0);
    let (across, up) = ([w, 0.0, 0.0], [0.0, h, 0.0]);
    let (back, forth) = ([0.0, 0.0, -d], [0.0, 0.0, d]);
    // Where the texture's top left is, the steps along u and v, and the place in the net.
    let faces = [
        ("down", [x0, y0, z1], across, back, [u + d, v, w, d]),
        ("up", [x0, y1, z1], across, back, [u + d + w, v, w, d]),
        ("west", [x0, y0, z1], back, up, [u, v + d, d, h]),
        ("north", [x0, y0, z0], across, up, [u + d, v + d, w, h]),
        ("east", [x1, y0, z0], forth, up, [u + d + w, v + d, d, h]),
        (
            "south",
            [x1, y0, z1],
            [-w, 0.0, 0.0],
            up,
            [u + d + w + d, v + d, w, h],
        ),
    ];
    let faces: serde_json::Map<String, Value> = faces
        .into_iter()
        .map(|(name, o, a, b, [u, v, w, h])| {
            let face = serde_json::json!({
                "texture": texture,
                "uv": [
                    u * 16.0 / width,
                    v * 16.0 / height,
                    (u + w) * 16.0 / width,
                    (v + h) * 16.0 / height,
                ],
                "frame": [o[0], o[1], o[2], a[0], a[1], a[2], b[0], b[1], b[2]],
            });
            (name.to_string(), face)
        })
        .collect();
    serde_json::json!({"from": from, "to": to, "faces": faces})
}

/// A box of an entity model laid out like `ModelPart.Cube` for a texture `tex_height` pixels high:
/// `offset` is the texture offset, the faces are the six regions of its net. The model is drawn
/// turned half a turn about its x axis (the shield's entity model is drawn upside down and back to
/// front): north and south, up and down swap their regions.
fn net_box_in(from: Vec3, to: Vec3, offset: [f32; 2], texture: &str, tex_height: f32) -> Value {
    let size = [to[0] - from[0], to[1] - from[1], to[2] - from[2]];
    let (w, h, d) = (size[0], size[1], size[2]);
    let [u, v] = offset;
    let region = |x: f32, y: f32, rw: f32, rh: f32| {
        serde_json::json!({
            "texture": texture,
            "uv": [x * 0.25, y * 16.0 / tex_height, (x + rw) * 0.25, (y + rh) * 16.0 / tex_height],
        })
    };
    let (up, down) = (region(u + d, v, w, d), region(u + d + w, v, w, d));
    let (south, north) = (
        region(u + d, v + d, w, h),
        region(u + d + w + d, v + d, w, h),
    );
    serde_json::json!({
        "from": from,
        "to": to,
        "faces": {
            "down": down,
            "up": up,
            "west": region(u, v + d, d, h),
            "north": north,
            "east": region(u + d + w, v + d, d, h),
            "south": south,
        }
    })
}

/// A bed as its two blocks, with the pillow at the far end of the slot.
fn bed_elements(texture: &str) -> Option<Vec<Value>> {
    let mut elements = Vec::new();
    for (part, z) in [("head", 0.0), ("foot", -16.0)] {
        let state = [("facing", "south"), ("part", part)];
        let state = state.map(|(key, value)| (Box::from(key), Box::from(value)));
        for mut quad in shape_of("red_bed", &state)?.quads {
            for corner in &mut quad.corners {
                corner[2] += z;
            }
            elements.extend(quad_element(&quad, texture, (64.0, 64.0)));
        }
    }
    Some(elements)
}

const DRAGON_REST_JAW: f32 = 0.2;
const DRAGON_ITEM_DROP: f32 = 2.0;

/// A skull item: the head as it is worn (front at plus z), which fills the real client's icon to
/// the pixel. The piglin's ears and snout and the dragon's snout and jaw come with the model.
fn head_elements(kind: &str) -> Option<Vec<Value>> {
    let skull = skull_of(&format!("{kind}_head"))?;
    let (width, height) = match kind {
        "dragon" => (DRAGON_TEXTURE, DRAGON_TEXTURE),
        "skeleton" | "wither_skeleton" | "creeper" => (64.0, 32.0),
        _ => (64.0, 64.0),
    };
    let quads = if kind == "dragon" {
        // The jaw is opened by the angle measured for the worn head (`worn_head.rs`), not
        // measured on the icon. The item sits a pixel below the worn head's frame (real
        // icon, run 50592945578).
        let mut quads = worn_dragon_quads(DRAGON_REST_JAW);
        for quad in &mut quads {
            quad.corners = quad.corners.map(|[x, y, z]| [x, y - DRAGON_ITEM_DROP, z]);
        }
        quads
    } else {
        worn_skull_quads(skull, kind == "player")
    };
    Some(
        quads
            .iter()
            .filter_map(|quad| quad_element(quad, skull.tile, (width, height)))
            .collect(),
    )
}

/// A quad of an entity model as a one face element: its corners by texture coordinate.
fn quad_element(quad: &ShapeQuad, texture: &str, size: (f32, f32)) -> Option<Value> {
    let us = quad.uvs.map(|uv| uv[0]);
    let vs = quad.uvs.map(|uv| uv[1]);
    let low = |all: [f32; 4]| all.into_iter().fold(f32::MAX, f32::min);
    let high = |all: [f32; 4]| all.into_iter().fold(f32::MIN, f32::max);
    let (u0, u1, v0, v1) = (low(us), high(us), low(vs), high(vs));
    let corner = |u: f32, v: f32| {
        quad.uvs
            .iter()
            .position(|uv| (uv[0] - u).abs() < 0.01 && (uv[1] - v).abs() < 0.01)
            .map(|at| quad.corners[at])
    };
    let (origin, right, below) = (corner(u0, v0)?, corner(u1, v0)?, corner(u0, v1)?);
    let name = match quad.direction {
        UP => "up",
        DOWN => "down",
        NORTH => "north",
        SOUTH => "south",
        EAST => "east",
        _ => "west",
    };
    let step = |to: [f32; 3]| [to[0] - origin[0], to[1] - origin[1], to[2] - origin[2]];
    let (across, down) = (step(right), step(below));
    let mut face = serde_json::json!({
        "texture": texture,
        "uv": [u0 * 16.0 / size.0, v0 * 16.0 / size.1, u1 * 16.0 / size.0, v1 * 16.0 / size.1],
        "frame": [
            origin[0], origin[1], origin[2],
            across[0], across[1], across[2],
            down[0], down[1], down[2],
        ],
    });
    let mut faces = serde_json::Map::new();
    faces.insert(name.to_string(), face.take());
    Some(serde_json::json!({"from": [0.0, 0.0, 0.0], "to": [16.0, 16.0, 16.0], "faces": faces}))
}

/// The boxes of a special item model (the entity models the GUI draws itself), with the
/// texture they use, or `None` for kinds that are not drawn yet.
pub(crate) fn special_elements(kind: &str, node: &Value) -> Option<Vec<Value>> {
    let named = |folder: &str| -> Option<String> {
        let name = strip_namespace(node.get("texture")?.as_str()?).to_string();
        Some(format!("{folder}/{name}"))
    };
    match kind {
        "chest" => {
            let t = named("entity/chest")?;
            let size = (64.0, 64.0);
            Some(vec![
                hanging_box([1.0, 0.0, 1.0], [15.0, 10.0, 15.0], [0.0, 19.0], &t, size),
                hanging_box([1.0, 9.0, 1.0], [15.0, 14.0, 15.0], [0.0, 0.0], &t, size),
                hanging_box([7.0, 7.0, 15.0], [9.0, 11.0, 16.0], [0.0, 0.0], &t, size),
            ])
        }
        "bed" => bed_elements(&named("entity/bed")?),
        "head" | "player_head" => {
            let kind = if kind == "player_head" {
                "player"
            } else {
                strip_namespace(node.get("kind")?.as_str()?)
            };
            head_elements(kind)
        }
        "shield" => {
            // The shield model's plate (12 x 22 x 1) and handle (2 x 6 x 6) as the item renderer
            // places them: y and z turned over, the model's origin on the block's (0, 0, 0). The
            // boxes were checked against the net of `shield_base_nopattern` (every opaque texel
            // lies in them).
            let t = CLOTH;
            Some(vec![
                net_box_in([-6.0, -11.0, 1.0], [6.0, 11.0, 2.0], [0.0, 0.0], t, 64.0),
                net_box_in([-1.0, -3.0, -5.0], [1.0, 3.0, 1.0], [26.0, 0.0], t, 64.0),
            ])
        }
        "decorated_pot" => {
            let folder = "entity/decorated_pot/decorated_pot";
            let base = (POT_BASE_TEXTURE, POT_BASE_TEXTURE);
            let mut elements: Vec<Value> = pot_base_quads("north")
                .iter()
                .filter_map(|quad| quad_element(quad, &format!("{folder}_base"), base))
                .collect();
            let side = format!("{folder}_side");
            elements.extend((POT_FACING..=POT_OPPOSITE).filter_map(|wall| {
                quad_element(&pot_wall_quad(wall, "north"), &side, (POT_TILE, POT_TILE))
            }));
            Some(elements)
        }
        "shulker_box" => {
            let t = named("entity/shulker")?;
            let quads = shape_of("shulker_box", &[])?.quads;
            let faces = quads
                .iter()
                .filter_map(|quad| quad_element(quad, &t, (64.0, 64.0)));
            Some(faces.collect())
        }
        "conduit" => {
            let t = "entity/conduit/base";
            let (from, to) = ([5.0; 3], [11.0; 3]);
            Some(vec![hanging_box(from, to, [0.0; 2], t, (32.0, 16.0))])
        }
        "banner" => {
            let quads = banner_item_quads();
            let size = (64.0, 64.0);
            let faces = quads
                .iter()
                .filter_map(|quad| quad_element(quad, CLOTH, size));
            Some(faces.collect())
        }
        "copper_golem_statue" => {
            let texture = node.get("texture")?.as_str()?;
            let texture = strip_namespace(texture)
                .strip_prefix("textures/")?
                .strip_suffix(".png")?;
            let pose = node.get("pose").and_then(Value::as_str);
            let mut quads = Vec::new();
            let pose = pose.unwrap_or("standing");
            golem_statue::quads(pose, "north", 0, glam::Vec3::ZERO, &mut quads);
            Some(
                quads
                    .iter()
                    .filter_map(|quad| statue_element(quad, texture))
                    .collect(),
            )
        }
        _ => None,
    }
}

/// A face of the statue as an item. The item holds the golem upside down, and the displays of
/// `template_copper_golem_statue` turn it round.
fn statue_element(quad: &MobQuad, texture: &str) -> Option<Value> {
    let turned = |[x, y, z]: [f32; 3]| [x * 16.0, 24.0 - y * 16.0, 16.0 - z * 16.0];
    let normal = quad.normal;
    let away = normal.abs();
    let direction = if away.y >= away.x && away.y >= away.z {
        if normal.y > 0.0 { DOWN } else { UP }
    } else if away.x >= away.z {
        if normal.x > 0.0 { EAST } else { WEST }
    } else if normal.z > 0.0 {
        NORTH
    } else {
        SOUTH
    };
    let shape = ShapeQuad {
        corners: quad.corners.map(|corner| turned(corner.to_array())),
        uvs: quad
            .uvs
            .map(|uv| uv.map(|c| c * golem_statue::PICTURE as f32)),
        direction,
    };
    let side = golem_statue::TEXTURE as f32;
    quad_element(&shape, texture, (side, side))
}

/// Gives the wall `wall` of a pot (back, left, right, front) another picture.
pub(crate) fn set_pot_wall(elements: &mut [Value], wall: usize, texture: &str) {
    let first = elements.len().saturating_sub(4);
    let faces = elements
        .get_mut(first + wall)
        .and_then(|element| element["faces"].as_object_mut());
    for face in faces.into_iter().flat_map(|faces| faces.values_mut()) {
        face["texture"] = texture.into();
    }
}

/// The flat icon of one texture of the jar (a frame of the clock or the compass).
pub fn build_frame_icon(read: &mut Reader, texture: &str) -> Option<Image> {
    let mut model = Model {
        textures: HashMap::new(),
        elements: Vec::new(),
        generated: true,
        gui: None,
        front_light: false,
    };
    model
        .textures
        .insert("layer0".to_string(), texture.to_string());
    let mut canvas = Canvas::new();
    draw_layers(&mut canvas, read, &model, &[])?;
    Some(canvas.into_image())
}

/// The icon of a bundle with a picked item: the open bag's back, the item and
/// the bag's front, as the item definition composes them. `bundle` and `item`
/// are registry names.
pub fn build_open_bundle_icon(read: &mut Reader, bundle: &str, item: &str) -> Option<Image> {
    let bag = strip_namespace(bundle);
    let (item, tint) = match item.split_once("|tint:") {
        Some((item, tint)) => (item, u32::from_str_radix(tint, 16).ok()),
        None => (item, None),
    };
    let mut canvas = Canvas::new();
    for layer in [
        build_frame_icon(read, &format!("item/{bag}_open_back")),
        build_icon_tinted(read, item, tint),
        build_frame_icon(read, &format!("item/{bag}_open_front")),
    ]
    .into_iter()
    .flatten()
    {
        for (index, pixel) in layer.rgba.as_chunks::<4>().0.iter().enumerate() {
            let (x, y) = (index % layer.width as usize, index / layer.width as usize);
            canvas.over(x, y, [pixel[0], pixel[1], pixel[2], pixel[3]]);
        }
    }
    Some(canvas.into_image())
}

/// The item `item` that has no model file of its own, with its boxes as a model.
fn special_shape(read: &mut Reader, item: &str) -> Option<(Model, Special)> {
    let mut special = crate::v774_special_items::special(&mut |path| read(path), item)?;
    let mut model = resolve_model(read, &special.base, 0)?;
    model.elements = std::mem::take(&mut special.elements);
    model.generated = false;
    Some((model, special))
}

fn special_icon(read: &mut Reader, special: Special, skin: Option<&Image>) -> Option<Image> {
    let mut model = resolve_model(read, &special.base, 0)?;
    model.elements = special.elements;
    model.generated = false;
    let mut canvas = Canvas::new();
    let picture = skin.or(special.cloth.as_ref());
    draw_elements(&mut canvas, read, &model, &[], picture)?;
    Some(canvas.into_image())
}

/// The icon of a player head whose profile names a texture of the packs or the game, magenta when
/// there is none (oracle run 52172422578, `heads_both`).
pub fn build_textured_head_icon(read: &mut Reader, texture: &str) -> Option<Image> {
    let plain = |c: char| matches!(c, 'a'..='z' | '0'..='9' | '_' | '-' | '.' | '/' | ':');
    let safe = texture.chars().all(plain) && !texture.contains("..");
    let skin = safe.then(|| load_texture(read, texture)).flatten();
    let skin = skin.unwrap_or_else(|| Image {
        width: 1,
        height: 1,
        rgba: vec![248, 0, 248, 255],
    });
    build_head_icon(read, &skin)
}

/// The icon of a player head that wears `skin`.
pub fn build_head_icon(read: &mut Reader, skin: &Image) -> Option<Image> {
    let special = crate::v774_special_items::special(&mut |path| read(path), "player_head")?;
    special_icon(read, special, Some(skin))
}

/// Builds the 64x64 icon of an item (`minecraft:apple`), or `None` when its
/// definition or textures are missing from the jar.
pub fn build_icon(read: &mut Reader, item: &str) -> Option<Image> {
    if let Some(parts) = look_parts(item) {
        return build_look_icon(read, parts);
    }
    if let Some((item, state)) = item.split_once("|state:") {
        return build_state_icon(read, item, state.split_once('=')?);
    }
    if item.contains('|') && !crate::v774_special_items::has_state(item) {
        return None;
    }
    build_icon_tinted(read, item, None)
}

/// The icon of a look: the models it lists, each over the one before.
fn build_look_icon<'a>(
    read: &mut Reader,
    parts: impl Iterator<Item = (&'a str, Vec<Option<u32>>)>,
) -> Option<Image> {
    let mut canvas = Canvas::new();
    for (model, tints) in parts {
        if let Some(item) = model.strip_prefix('=') {
            if let Some(layer) = build_icon(read, item) {
                canvas.lay(&layer);
            }
            continue;
        }
        let resolved = (model != MISSING_MODEL)
            .then(|| resolve_model(read, model, 0))
            .flatten()
            .filter(|model| model.generated || !model.elements.is_empty());
        let mut resolved = resolved.unwrap_or_else(missing_model);
        resolved.gui.get_or_insert(FRONT_GUI);
        for texture in resolved.textures.values_mut() {
            let there = texture.starts_with('#')
                || is_model_texture(texture) && load_texture(read, texture).is_some();
            if !there {
                *texture = MISSING_TEXTURE.to_string();
            }
        }
        if resolved.generated {
            resolved.stand_up();
        }
        resolved.hide(&tints);
        let tints: Vec<Value> = tints
            .into_iter()
            .map(|tint| serde_json::json!({"type": "constant", "value": tint}))
            .collect();
        if let Some(layer) = draw_resolved(read, &resolved, &tints) {
            canvas.lay(&layer);
        }
    }
    Some(canvas.into_image())
}

/// The icon of an item whose definition looks at a block state of the stack (a light's level).
fn build_state_icon(read: &mut Reader, item: &str, (key, value): (&str, &str)) -> Option<Image> {
    let definition = read_json(read, &asset_path(item, "items", "json"))?;
    let node = definition.get("model")?;
    let looks_at = |name: &str| node.get(name).and_then(Value::as_str);
    if looks_at("property").map(strip_namespace) != Some("block_state")
        || looks_at("block_state_property") != Some(key)
    {
        return build_icon_tinted(read, item, None);
    }
    let case = node
        .get("cases")?
        .as_array()?
        .iter()
        .find(|case| match case.get("when") {
            Some(Value::Array(values)) => values.iter().any(|when| when == value),
            Some(when) => when == value,
            None => false,
        });
    let chosen = case
        .and_then(|case| case.get("model"))
        .or(node.get("fallback"))?;
    let (model, tints) = pick_model(chosen)?;
    draw_model(read, &model, &tints)
}

/// What the icon `item` is made of. `item` may be the key of an icon drawn in another way: a texture
/// of its own (`item/clock_05`) or an item with something after a `|`.
fn parts_of(read: &mut Reader, item: &str) -> Parts {
    if item.starts_with("item/") {
        return Parts::Flat(vec![format!("minecraft:{item}")]);
    }
    let models = match look_parts(item) {
        Some(parts) => parts.map(|(model, _)| model.to_string()).collect(),
        None => match model_of(read, item) {
            Some(model) => vec![model],
            None if strip_namespace(item).starts_with("shield") => return Parts::Shield,
            None => return Parts::Special,
        },
    };
    let layers: Vec<_> = models.iter().flat_map(|id| layers_of(read, id)).collect();
    if layers.is_empty() {
        Parts::Models(models)
    } else {
        Parts::Flat(layers)
    }
}

/// The model of an item, `None` for one that is drawn like a block entity.
fn model_of(read: &mut Reader, item: &str) -> Option<String> {
    let item = item.split('|').next().unwrap_or(item);
    let definition = read_json(read, &asset_path(item, "items", "json"));
    let node = definition.as_ref().and_then(|json| json.get("model"));
    if crate::v774_special_items::special(&mut |path| read(path), item).is_some() {
        return None;
    }
    let id = node.and_then(pick_model).map_or_else(
        || {
            format!(
                "item/{}",
                item.split_once(':').map_or(item, |(_, path)| path)
            )
        },
        |(id, _)| id,
    );
    Some(id)
}

/// A texture's name with its namespace, as the atlases list it.
fn named(texture: &str) -> String {
    if texture.contains(':') {
        texture.to_string()
    } else {
        format!("minecraft:{texture}")
    }
}

/// The textures of a flat model, bottom one first; none for another one.
fn layers_of(read: &mut Reader, model: &str) -> Vec<String> {
    let Some(model) = resolve_model(read, model, 0).filter(|model| model.generated) else {
        return Vec::new();
    };
    (0..)
        .map_while(|index| model.texture(model.textures.get(&format!("layer{index}"))?))
        .map(named)
        .collect()
}

fn with_layers(
    read: &mut Reader,
    item: &str,
    make: impl FnOnce(&mut Reader) -> Option<Image>,
) -> Option<Built> {
    let image = make(read)?;
    Some((image, parts_of(read, item)))
}

/// [`build_icon`] with the first tint replaced by `tint` (a potion's liquid colour).
pub fn build_icon_tinted(read: &mut Reader, item: &str, tint: Option<u32>) -> Option<Image> {
    if let Some(special) = crate::v774_special_items::special(&mut |path| read(path), item) {
        return special_icon(read, special, None);
    }
    let (item, trim) = match item.split_once("|trim:") {
        Some((item, trim)) => (item, Some(trim)),
        None => (item, None),
    };
    let definition = if item == "minecraft:wolf_armor_dyed" {
        read_json(read, &asset_path("minecraft:wolf_armor", "items", "json")).map(|json| {
            let dyed = mako_assets::dyed_case(&json);
            dyed.map(|case| serde_json::json!({"model": case}))
                .unwrap_or(json)
        })
    } else {
        read_json(read, &asset_path(item, "items", "json"))
    };
    let definition = definition.map(|json| {
        let trimmed = trim.and_then(|trim| mako_assets::trimmed_case(&json, trim));
        trimmed.cloned().unwrap_or(json)
    });
    let (model_id, tints) = match definition
        .as_ref()
        .and_then(|json| pick_model(json.get("model")?))
    {
        Some(found) => found,
        None => (
            format!(
                "{}/{}",
                "item",
                item.split_once(':').map_or(item, |(_, path)| path)
            ),
            Vec::new(),
        ),
    };
    let mut tints = tints;
    if let Some(tint) = tint {
        let constant = serde_json::json!({"type": "minecraft:constant", "value": tint});
        // The first layer of dyed wolf armour has a white tint of its own.
        let own = |tint: &&mut Value| {
            tint.get("type")
                .and_then(Value::as_str)
                .map(strip_namespace)
                != Some("constant")
        };
        match tints.iter_mut().find(own) {
            Some(first) => *first = constant,
            None => tints.push(constant),
        }
    }
    draw_model(read, &model_id, &tints)
}

fn draw_model(read: &mut Reader, id: &str, tints: &[Value]) -> Option<Image> {
    let model = resolve_model(read, id, 0)?;
    draw_resolved(read, &model, tints)
}

fn draw_resolved(read: &mut Reader, model: &Model, tints: &[Value]) -> Option<Image> {
    let mut canvas = Canvas::new();
    if model.generated {
        draw_layers(&mut canvas, read, model, tints)?;
    } else if draw_elements(&mut canvas, read, model, tints, None).is_none() {
        let particle = model.texture("#particle")?.to_string();
        draw_flat(&mut canvas, &load_texture(read, &particle)?, WHITE);
    }
    Some(canvas.into_image())
}

fn quarters_of(image: &Image) -> Option<[[f32; 3]; 4]> {
    let (w, h) = (image.width as usize, image.height as usize);
    let mut sums = [[0.0f32; 3]; 4];
    let mut counts = [0.0f32; 4];
    for y in 0..h {
        for x in 0..w {
            let at = (y * w + x) * 4;
            let Some(pixel) = image.rgba.get(at..at + 4) else {
                continue;
            };
            if pixel[3] < 128 {
                continue;
            }
            let quarter = usize::from(x >= w / 2) + 2 * usize::from(y >= h / 2);
            for c in 0..3 {
                sums[quarter][c] += f32::from(pixel[c]) / 255.0;
            }
            counts[quarter] += 1.0;
        }
    }
    // A quarter with no visible pixel takes the mean of the others.
    let total: f32 = counts.iter().sum();
    if total == 0.0 {
        return None;
    }
    let mean: [f32; 3] = std::array::from_fn(|c| sums.iter().map(|s| s[c]).sum::<f32>() / total);
    Some(std::array::from_fn(|q| {
        if counts[q] == 0.0 {
            mean
        } else {
            sums[q].map(|v| v / counts[q])
        }
    }))
}

enum Entry {
    Slot(u16),
    Missing,
}

/// The icon building time a frame may take before the rest goes to the thread.
const FRAME_BUDGET: Duration = Duration::from_millis(2);
/// Icons the thread may have before it. What is asked for beyond them is ordered later.
const MAX_PENDING: usize = 256;
/// Plain icons a frame paints for looks that wait, whatever it has spent.
const STAND_INS: usize = 8;

/// What an icon is made of, for its glint.
enum Parts {
    /// The textures (`minecraft:item/apple`) of a flat icon, bottom one first.
    Flat(Vec<String>),
    /// Block models.
    Models(Vec<String>),
    /// A chest, a bed, a head: something the game draws like a block entity.
    Special,
    /// The shield, the only one of those that shows the glint.
    Shield,
}

/// An icon and what it is made of ([`parts_of`]).
type Built = (Image, Parts);

/// Paints an icon from the game's files, on the thread or in the frame.
pub type Painter = Box<dyn FnOnce(&mut Reader) -> Option<Image> + Send>;

/// Where an icon is shown: the window and its slot.
pub type Place = (i32, usize);

/// What a request for an icon finds.
enum Asked {
    /// Its atlas slot; `None` when it cannot be shown.
    Is(Option<u16>),
    /// The thread has to paint it first.
    Waits,
}

#[derive(Default)]
struct Orders {
    waiting: Mutex<Waiting>,
    wake: Condvar,
}

#[derive(Default)]
struct Waiting {
    orders: VecDeque<(String, Painter)>,
    closed: bool,
}

impl Orders {
    fn change<T>(&self, change: impl FnOnce(&mut Waiting) -> T) -> T {
        let mut waiting = self.waiting.lock().unwrap_or_else(PoisonError::into_inner);
        let changed = change(&mut waiting);
        drop(waiting);
        self.wake.notify_one();
        changed
    }

    /// The next order; `None` once nobody will ask for icons any more.
    fn next(&self) -> Option<(String, Painter)> {
        let mut waiting = self.waiting.lock().unwrap_or_else(PoisonError::into_inner);
        loop {
            if waiting.closed {
                return None;
            }
            if let Some(order) = waiting.orders.pop_front() {
                return Some(order);
            }
            waiting = self
                .wake
                .wait(waiting)
                .unwrap_or_else(PoisonError::into_inner);
        }
    }
}

struct Spread {
    orders: Arc<Orders>,
    done: Receiver<(String, Option<Built>)>,
    /// What the thread has before it or in work, with the frame that last asked for it.
    pending: HashMap<String, u64>,
    /// What it painted, with the frame it came in.
    ready: HashMap<String, (u64, Option<Built>)>,
    spent: Duration,
    stand_ins: usize,
}

impl Drop for Spread {
    fn drop(&mut self) {
        self.orders.change(|waiting| waiting.closed = true);
    }
}

/// The item of an icon's key, without its look.
fn plain(item: &str) -> &str {
    item.split_once('|').map_or(item, |(plain, _)| plain)
}

/// Item icons by name, uploaded lazily into the UI icon atlas. When the atlas
/// is full the least recently drawn icon that was not used this frame goes.
pub struct ItemIcons {
    read: Reader,
    /// Makes a reader for the thread, so that the frame never waits for an icon it paints.
    another_reader: Box<dyn Fn() -> Reader + Send>,
    spread: Option<Spread>,
    quarters: HashMap<String, Option<[[f32; 3]; 4]>>,
    entries: HashMap<String, Entry>,
    owners: Vec<Option<String>>,
    last_used: Vec<u64>,
    frame: u64,
    /// The look each place showed last, and when.
    shown: HashMap<Place, (String, u64)>,
    glint: Arc<GlintSprites>,
    /// Atlas slots filled since the last frame, with what their icon shows of the glint.
    pub placed: Vec<(u16, IconGlint)>,
}

impl ItemIcons {
    pub fn new(read: impl FnMut(&str) -> Option<Vec<u8>> + Clone + Send + 'static) -> Self {
        Self::with_capacity(read, ICON_SLOTS)
    }

    fn with_capacity(
        read: impl FnMut(&str) -> Option<Vec<u8>> + Clone + Send + 'static,
        slots: u16,
    ) -> Self {
        Self {
            read: Box::new(read.clone()),
            another_reader: Box::new(move || Box::new(read.clone())),
            spread: None,
            quarters: HashMap::new(),
            entries: HashMap::new(),
            owners: vec![None; usize::from(slots)],
            last_used: vec![0; usize::from(slots)],
            frame: 1,
            shown: HashMap::new(),
            glint: Arc::default(),
            placed: Vec::new(),
        }
    }

    /// Forgets which cell of the icon atlas holds what, for when somebody else drew into them.
    pub fn forget_cells(&mut self) {
        self.entries.clear();
        self.owners.fill(None);
        self.last_used.fill(0);
    }

    pub fn with_glint(mut self, glint: Arc<GlintSprites>) -> Self {
        self.glint = glint;
        self
    }

    /// The average colour of each quarter of the item's icon (top left, top right, bottom left,
    /// bottom right) over its visible pixels, for item crack particles. Cached per item.
    pub fn quarter_colours(&mut self, item: &str) -> Option<[[f32; 3]; 4]> {
        if let Some(known) = self.quarters.get(item) {
            return *known;
        }
        let colours = build_icon(&mut self.read, item).and_then(|image| quarters_of(&image));
        self.quarters.insert(item.to_string(), colours);
        colours
    }

    /// From now on [`Self::slot`] and [`Self::slot_later`] stop building once a frame has spent
    /// [`FRAME_BUDGET`] on icons, and hand the rest to a thread: they answer `None` until the
    /// icon is ready, so callers must ask again. `MAKO_ICON_THREAD=0` keeps every build on the
    /// frame.
    pub fn spread_builds(&mut self) {
        if std::env::var_os("MAKO_ICON_THREAD").is_some_and(|value| value == "0") {
            return;
        }
        let orders = Arc::<Orders>::default();
        let queue = Arc::clone(&orders);
        let (ready, done) = channel();
        let mut read = (self.another_reader)();
        let spawned = std::thread::Builder::new()
            .name("item-icons".into())
            .spawn(move || {
                while let Some((item, paint)) = queue.next() {
                    let built = with_layers(&mut read, &item, paint);
                    if ready.send((item, built)).is_err() {
                        break;
                    }
                }
            });
        if spawned.is_ok() {
            self.spread = Some(Spread {
                orders,
                done,
                pending: HashMap::new(),
                ready: HashMap::new(),
                spent: Duration::ZERO,
                stand_ins: 0,
            });
        }
    }

    pub fn begin_frame(&mut self) {
        self.frame += 1;
        let frame = self.frame;
        self.shown.retain(|_, (_, seen)| *seen + 1 >= frame);
        let Some(spread) = &mut self.spread else {
            return;
        };
        spread.spent = Duration::ZERO;
        spread.stand_ins = 0;
        loop {
            match spread.done.try_recv() {
                Ok((item, built)) => {
                    spread.pending.remove(&item);
                    spread.ready.insert(item, (frame, built));
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    self.spread = None;
                    return;
                }
            }
        }
        // What the last frame did not ask for, nobody waits for any more: a colour of armour that
        // changes with every tick. It is painted again if it is ever wanted.
        spread.ready.retain(|_, (came, _)| *came + 2 >= frame);
        let pending = &mut spread.pending;
        if pending.values().any(|wanted| wanted + 1 < frame) {
            spread.orders.change(|waiting| {
                waiting.orders.retain(|(item, _)| {
                    let wanted = pending.get(item).is_some_and(|wanted| wanted + 1 >= frame);
                    if !wanted {
                        pending.remove(item);
                    }
                    wanted
                });
            });
        }
    }

    /// The atlas slot of the item's icon, uploading it with `upload` first
    /// when needed. `None` keeps the colored square fallback.
    pub fn slot(&mut self, item: &str, upload: &mut dyn FnMut(u16, &Image) -> bool) -> Option<u16> {
        self.slot_later(item, upload, || {
            let item = item.to_string();
            Box::new(move |read| build_icon(read, &item))
        })
    }

    /// Like `slot`, for the icon `painter` paints under the key `item`. It is asked only for one
    /// that is not there yet.
    pub fn slot_later(
        &mut self,
        item: &str,
        upload: &mut dyn FnMut(u16, &Image) -> bool,
        painter: impl FnOnce() -> Painter,
    ) -> Option<u16> {
        match self.ask(item, upload, painter) {
            Asked::Is(slot) => slot,
            Asked::Waits => None,
        }
    }

    /// Like `slot_later`, for an item with a look of its own (a trim, a dye, a head). While the
    /// thread paints it, its place keeps the look it showed last, if that was the same item's.
    /// Otherwise `stand_in` says what to show.
    pub fn slot_of_look(
        &mut self,
        item: &str,
        place: Option<Place>,
        upload: &mut dyn FnMut(u16, &Image) -> bool,
        painter: impl FnOnce() -> Painter,
        stand_in: impl FnOnce(&mut Self, &mut dyn FnMut(u16, &Image) -> bool) -> Option<u16>,
    ) -> Option<u16> {
        match self.ask(item, upload, painter) {
            Asked::Is(slot) => {
                if let (Some(place), Some(_)) = (place, slot) {
                    let (shown, seen) = self.shown.entry(place).or_default();
                    if shown != item {
                        item.clone_into(shown);
                    }
                    *seen = self.frame;
                }
                slot
            }
            Asked::Waits => match self.shown_last(item, place) {
                Some(slot) => Some(slot),
                None => stand_in(self, upload),
            },
        }
    }

    fn shown_last(&mut self, item: &str, place: Option<Place>) -> Option<u16> {
        let (shown, seen) = self.shown.get_mut(&place?)?;
        let Some(Entry::Slot(slot)) = self.entries.get(shown.as_str()) else {
            return None;
        };
        if plain(shown) != plain(item) {
            return None;
        }
        *seen = self.frame;
        self.last_used[usize::from(*slot)] = self.frame;
        Some(*slot)
    }

    /// The icon of the item without its look, for as long as the look waits.
    pub fn without_look(
        &mut self,
        item: &str,
        upload: &mut dyn FnMut(u16, &Image) -> bool,
    ) -> Option<u16> {
        let item = plain(item);
        self.stand_in(item, upload, || {
            let item = item.to_string();
            Box::new(move |read| build_icon(read, &item))
        })
    }

    /// Like `slot_later`, but the frame paints the first few itself, so that something is there.
    pub fn stand_in(
        &mut self,
        item: &str,
        upload: &mut dyn FnMut(u16, &Image) -> bool,
        painter: impl FnOnce() -> Painter,
    ) -> Option<u16> {
        if !self.entries.contains_key(item)
            && let Some(spread) = &mut self.spread
            && !spread.ready.contains_key(item)
            && spread.stand_ins < STAND_INS
        {
            spread.stand_ins += 1;
            return self.slot_with(item, upload, |read| painter()(read));
        }
        self.slot_later(item, upload, painter)
    }

    fn ask(
        &mut self,
        item: &str,
        upload: &mut dyn FnMut(u16, &Image) -> bool,
        painter: impl FnOnce() -> Painter,
    ) -> Asked {
        if !self.entries.contains_key(item)
            && let Some(spread) = &mut self.spread
        {
            if let Some((_, built)) = spread.ready.remove(item) {
                return Asked::Is(self.place(item, upload, |_| built));
            }
            if let Some(wanted) = spread.pending.get_mut(item) {
                *wanted = self.frame;
                return Asked::Waits;
            }
            if spread.spent >= FRAME_BUDGET || !spread.pending.is_empty() {
                if spread.pending.len() < MAX_PENDING {
                    spread.pending.insert(item.to_string(), self.frame);
                    let order = (item.to_string(), painter());
                    spread
                        .orders
                        .change(|waiting| waiting.orders.push_back(order));
                }
                return Asked::Waits;
            }
        }
        Asked::Is(self.slot_with(item, upload, |read| painter()(read)))
    }

    /// Like `slot`, for an icon `make` draws itself (a banner with its patterns) under `item`,
    /// always in this frame.
    pub fn slot_with(
        &mut self,
        item: &str,
        upload: &mut dyn FnMut(u16, &Image) -> bool,
        make: impl FnOnce(&mut Reader) -> Option<Image>,
    ) -> Option<u16> {
        self.place(item, upload, |read| with_layers(read, item, make))
    }

    fn place(
        &mut self,
        item: &str,
        upload: &mut dyn FnMut(u16, &Image) -> bool,
        make: impl FnOnce(&mut Reader) -> Option<Built>,
    ) -> Option<u16> {
        match self.entries.get(item) {
            Some(Entry::Slot(slot)) => {
                self.last_used[usize::from(*slot)] = self.frame;
                return Some(*slot);
            }
            Some(Entry::Missing) => return None,
            None => {}
        }
        let start = self.spread.is_some().then(Instant::now);
        let made = make(&mut self.read);
        if let (Some(start), Some(spread)) = (start, &mut self.spread) {
            spread.spent += start.elapsed();
        }
        let Some((image, parts)) = made else {
            self.entries.insert(item.to_string(), Entry::Missing);
            return None;
        };
        let slot = self.claim()?;
        if !upload(slot, &image) {
            self.entries.insert(item.to_string(), Entry::Missing);
            return None;
        }
        let glint = match parts {
            Parts::Flat(layers) => {
                let places = layers.iter().filter_map(|name| self.glint.place(name));
                IconGlint::Flat(places.collect())
            }
            Parts::Models(_) | Parts::Shield => IconGlint::Faces(0),
            Parts::Special => IconGlint::None,
        };
        self.placed.push((slot, glint));
        self.owners[usize::from(slot)] = Some(item.to_string());
        self.last_used[usize::from(slot)] = self.frame;
        self.entries.insert(item.to_string(), Entry::Slot(slot));
        Some(slot)
    }

    /// The glint maps of the block model or shield whose icon is in `slot` ([`IconGlint::Faces`]).
    pub fn glint_maps(&mut self, slot: u16) -> Vec<Image> {
        let Some(Some(item)) = self.owners.get(usize::from(slot)) else {
            return Vec::new();
        };
        let models = match parts_of(&mut self.read, item) {
            Parts::Models(models) => models,
            Parts::Shield => {
                let shape = special_shape(&mut self.read, item);
                let place = shape.and_then(|(model, special)| {
                    let patches = faces(&mut self.read, &model, &[], special.cloth.as_ref());
                    let ground = if item.contains('|') {
                        "minecraft:entity/shield_base"
                    } else {
                        "minecraft:entity/shield_base_nopattern"
                    };
                    Some((patches, self.glint.place(ground)?))
                });
                return place.map_or_else(Vec::new, |(patches, place)| {
                    glint_maps(&patches, ENTITY_GLINT_SCALE, |_| Some(place))
                });
            }
            Parts::Flat(_) | Parts::Special => return Vec::new(),
        };
        let mut patches = Vec::new();
        for id in &models {
            if let Some(model) = resolve_model(&mut self.read, id, 0) {
                patches.extend(faces(&mut self.read, &model, &[], None));
            }
        }
        glint_maps(&patches, ITEM_GLINT_SCALE, |texture| {
            self.glint.place(texture)
        })
    }

    fn claim(&mut self) -> Option<u16> {
        let free = self.owners.iter().position(Option::is_none);
        let index = free.or_else(|| {
            (0..self.owners.len())
                .filter(|&slot| self.last_used[slot] < self.frame)
                .min_by_key(|&slot| self.last_used[slot])
        })?;
        if let Some(previous) = self.owners[index].take() {
            self.entries.remove(&previous);
        }
        u16::try_from(index).ok()
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::collections::HashMap;
    use std::rc::Rc;

    use super::*;

    #[test]
    fn face_rotation_turns_the_texture_instead_of_mirroring_it() {
        // The texture's top-left corner lands top-right after 90, bottom-right after 180
        // and bottom-left after 270 degrees clockwise.
        assert_eq!(turn_st(1, 1.0, 0.0), (0.0, 0.0));
        assert_eq!(turn_st(2, 1.0, 1.0), (0.0, 0.0));
        assert_eq!(turn_st(3, 0.0, 1.0), (0.0, 0.0));
        // A quarter turn swaps the axes: moving along the face's s moves along the texture's v.
        assert_eq!(turn_st(1, 0.25, 0.0), (0.0, 0.75));
        assert_eq!(turn_st(0, 0.25, 0.5), (0.25, 0.5));
        assert_eq!(turn_st(4, 0.25, 0.5), (0.25, 0.5));
    }

    /// Where the four corners of a face's picture lie: texel, then place.
    type Corners = Vec<[i32; 5]>;

    fn corners(all: impl IntoIterator<Item = ([f32; 2], Vec3)>) -> Corners {
        let tenth = |value: f32| (value * 10.0).round() as i32;
        let mut corners: Corners = all
            .into_iter()
            .map(|([u, v], [x, y, z])| [u, v, x, y, z].map(tenth))
            .collect();
        corners.sort_unstable();
        corners
    }

    fn corners_of_an_item(elements: &[Value], (width, height): (f32, f32)) -> Vec<Corners> {
        let three = |value: &Value, at: usize| -> Vec3 {
            [0, 1, 2].map(|i| value[at + i].as_f64().unwrap() as f32)
        };
        let mut all = Vec::new();
        for element in elements {
            let (from, to) = (three(&element["from"], 0), three(&element["to"], 0));
            for (name, face) in element["faces"].as_object().unwrap() {
                let frame = &face["frame"];
                let (o, a, b) = if frame.is_null() {
                    face_frame(name, from, to).unwrap()
                } else {
                    (three(frame, 0), three(frame, 3), three(frame, 6))
                };
                let uv = [0, 1, 2, 3].map(|i| face["uv"][i].as_f64().unwrap() as f32 / 16.0);
                let steps = [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)];
                all.push(corners(steps.map(|(s, t)| {
                    let texel = [
                        (uv[0] + s * (uv[2] - uv[0])) * width,
                        (uv[1] + t * (uv[3] - uv[1])) * height,
                    ];
                    (texel, [0, 1, 2].map(|i| o[i] + s * a[i] + t * b[i]))
                })));
            }
        }
        all
    }

    /// Both come from the same model, but are built in different places.
    #[test]
    fn special_items_have_the_sides_of_their_blocks() {
        use mako_render::v774::block_things::conduit_shell_quads;

        let block = |name: &str, state: &[(&str, &str)]| {
            let state: Vec<_> = state
                .iter()
                .map(|(key, value)| (Box::from(*key), Box::from(*value)))
                .collect();
            shape_of(name, &state).unwrap().quads
        };
        let mut bed = block("red_bed", &[("part", "head"), ("facing", "south")]);
        let foot = block("red_bed", &[("part", "foot"), ("facing", "south")]);
        bed.extend(foot.into_iter().map(|quad| ShapeQuad {
            corners: quad.corners.map(|[x, y, z]| [x, y, z - 16.0]),
            ..quad
        }));
        let square = (64.0, 64.0);
        let mut wrong = Vec::new();
        for (kind, node, size, middle, quads) in [
            (
                "chest",
                serde_json::json!({"texture": "normal"}),
                square,
                8.0,
                block("chest", &[("type", "single")]),
            ),
            (
                "shulker_box",
                serde_json::json!({"texture": "shulker"}),
                square,
                8.0,
                block("shulker_box", &[("facing", "up")]),
            ),
            (
                "bed",
                serde_json::json!({"texture": "red"}),
                square,
                0.0,
                bed,
            ),
            (
                "conduit",
                serde_json::json!({}),
                (32.0, 16.0),
                8.0,
                conduit_shell_quads(),
            ),
        ] {
            let item = corners_of_an_item(&special_elements(kind, &node).unwrap(), size);
            // The item may be turned about the upright line through its middle.
            let missing = |turns: usize| {
                let turned = |mut at: Vec3| {
                    for _ in 0..turns {
                        at = [8.0 - (at[2] - middle), at[1], middle + (at[0] - 8.0)];
                    }
                    at
                };
                let block: Vec<Corners> = quads
                    .iter()
                    .map(|quad| corners((0..4).map(|i| (quad.uvs[i], turned(quad.corners[i])))))
                    .collect();
                let mut missing = item.clone();
                missing.retain(|face| !block.contains(face));
                missing
            };
            let best = (0..4).map(missing).min_by_key(Vec::len).unwrap();
            if !best.is_empty() {
                wrong.push((kind, best));
            }
        }
        assert!(wrong.is_empty(), "{wrong:?}");
    }

    fn png(width: u32, height: u32, rgba: [u8; 4]) -> Vec<u8> {
        let image = Image {
            width,
            height,
            rgba: rgba.repeat((width * height) as usize),
        };
        mako_assets::encode_png(&image).unwrap()
    }

    fn files(entries: &[(&str, Vec<u8>)]) -> Reader {
        let map: HashMap<String, Vec<u8>> = entries
            .iter()
            .map(|(path, bytes)| (path.to_string(), bytes.clone()))
            .collect();
        Box::new(move |path| map.get(path).cloned())
    }

    fn at(image: &Image, x: usize, y: usize) -> [u8; 4] {
        let at = (y * SIZE + x) * 4;
        [
            image.rgba[at],
            image.rgba[at + 1],
            image.rgba[at + 2],
            image.rgba[at + 3],
        ]
    }

    fn model_item(name: &str, model: &str) -> (String, Vec<u8>) {
        (
            format!("assets/minecraft/items/{name}.json"),
            format!(r#"{{"model":{{"type":"minecraft:model","model":"minecraft:{model}"}}}}"#)
                .into_bytes(),
        )
    }

    fn fixture() -> Vec<(String, Vec<u8>)> {
        let mut files = vec![
            model_item("apple", "item/apple"),
            (
                "assets/minecraft/models/item/apple.json".into(),
                br#"{"parent":"minecraft:item/generated","textures":{"layer0":"minecraft:item/apple"}}"#.to_vec(),
            ),
            ("assets/minecraft/textures/item/apple.png".into(), png(16, 16, [200, 0, 0, 255])),
            model_item("stone", "block/stone"),
            (
                "assets/minecraft/models/block/stone.json".into(),
                br##"{"parent":"minecraft:block/cube_all","textures":{"all":"minecraft:block/stone"}}"##.to_vec(),
            ),
            (
                "assets/minecraft/models/block/cube_all.json".into(),
                br##"{"parent":"minecraft:block/cube","textures":{"particle":"#all","down":"#all","up":"#all","north":"#all","east":"#all","south":"#all","west":"#all"}}"##.to_vec(),
            ),
            (
                "assets/minecraft/models/block/cube.json".into(),
                br##"{"elements":[{"from":[0,0,0],"to":[16,16,16],"faces":{"down":{"texture":"#down"},"up":{"texture":"#up"},"north":{"texture":"#north"},"east":{"texture":"#east"},"south":{"texture":"#south"},"west":{"texture":"#west"}}}]}"##.to_vec(),
            ),
            ("assets/minecraft/textures/block/stone.png".into(), png(16, 16, [100, 100, 100, 255])),
        ];
        files.push(model_item("torch", "block/torch"));
        files.push((
            "assets/minecraft/models/block/torch.json".into(),
            br##"{"textures":{"particle":"minecraft:block/torch"},"elements":[{"from":[7,0,7],"to":[9,10,9],"faces":{}}]}"##.to_vec(),
        ));
        files.push((
            "assets/minecraft/textures/block/torch.png".into(),
            png(16, 32, [0, 200, 0, 255]),
        ));
        files
    }

    fn reader() -> Reader {
        let entries = fixture();
        let borrowed: Vec<(&str, Vec<u8>)> = entries
            .iter()
            .map(|(path, bytes)| (path.as_str(), bytes.clone()))
            .collect();
        files(&borrowed)
    }

    /// Writes the icons of the given items (env `ICON_ITEMS`, comma separated) from the player's
    /// jar to `/tmp/icon-<n>.rgba` for a look; not part of the suite.
    #[test]
    #[ignore]
    fn dump_icons() {
        let items = std::env::var("ICON_ITEMS").unwrap_or_default();
        let dir = mako_assets::MinecraftDir::locate().unwrap();
        let mut jar = dir.version("1.21.11").unwrap();
        let mut read: Reader = Box::new(move |path: &str| jar.read(path).ok());
        for item in items.split(',').filter(|item| !item.is_empty()) {
            let icon = build_icon(&mut read, item).unwrap();
            let name = item.replace(':', "_");
            std::fs::write(format!("/tmp/icon-{name}.rgba"), &icon.rgba).unwrap();
        }
    }

    #[test]
    fn shields_and_heads_have_boxes_and_unknown_heads_none() {
        let shield = special_elements("shield", &serde_json::json!({})).unwrap();
        assert_eq!(shield.len(), 2);
        // One element a face: the six of the head, and six more for the player's hat.
        for kind in ["skeleton", "wither_skeleton", "zombie", "creeper"] {
            let node = serde_json::json!({"type": "minecraft:head", "kind": kind});
            assert_eq!(special_elements("head", &node).unwrap().len(), 6, "{kind}");
        }
        let player = serde_json::json!({"type": "minecraft:player_head"});
        assert_eq!(special_elements("player_head", &player).unwrap().len(), 12);
        for kind in ["piglin", "dragon"] {
            let node = serde_json::json!({"type": "minecraft:head", "kind": kind});
            assert!(special_elements("head", &node).unwrap().len() > 6, "{kind}");
        }
        let unknown = serde_json::json!({"type": "minecraft:head", "kind": "pumpkin"});
        assert!(special_elements("head", &unknown).is_none());
    }

    #[test]
    fn the_shield_plate_is_centred_the_way_the_item_renderer_puts_it() {
        let shield = special_elements("shield", &serde_json::json!({})).unwrap();
        assert_eq!(shield[0]["from"], serde_json::json!([-6.0, -11.0, 1.0]));
        assert_eq!(shield[0]["to"], serde_json::json!([6.0, 11.0, 2.0]));
    }

    #[test]
    fn flat_items_fill_the_icon_with_their_texture() {
        let icon = build_icon(&mut reader(), "minecraft:apple").unwrap();
        assert_eq!((icon.width, icon.height), (ICON_SIZE, ICON_SIZE));
        assert_eq!(at(&icon, 0, 0), [200, 0, 0, 255]);
        assert_eq!(at(&icon, 63, 63), [200, 0, 0, 255]);
    }

    #[test]
    fn faces_in_a_slot_are_as_bright_as_the_real_ones() {
        let shown = |normal: Vec3, front| (slot_shade(normal, front) * 255.0).round() as i32;
        // The top, the left and the right side of a block, and a face seen straight on.
        let block = |[x, y, z]: Vec3| rotate_x(rotate_y([x, y, z], 225.0), 30.0);
        assert!((shown(block([0.0, 1.0, 0.0]), false) - 252).abs() <= 1);
        assert!((shown(block([1.0, 0.0, 0.0]), false) - 164).abs() <= 1);
        assert!((shown(block([0.0, 0.0, -1.0]), false) - 101).abs() <= 1);
        assert!((shown([0.0, 0.0, 1.0], false) - 130).abs() <= 2);
        assert_eq!(shown([0.0, 0.0, 1.0], true), 252);
    }

    #[test]
    fn cube_items_draw_three_shaded_faces_inside_the_hexagon() {
        let icon = build_icon(&mut reader(), "minecraft:stone").unwrap();
        assert_eq!(at(&icon, 32, 20), [99, 99, 99, 255], "top is 0.988");
        assert_eq!(at(&icon, 12, 40), [64, 64, 64, 255], "left face is 0.643");
        assert_eq!(at(&icon, 52, 40), [40, 40, 40, 255], "right face is 0.396");
        assert_eq!(at(&icon, 2, 2)[3], 0, "corners stay transparent");
        assert_eq!(at(&icon, 61, 61)[3], 0);
    }

    #[test]
    fn non_cube_models_fall_back_to_the_particle_texture_frame() {
        let icon = build_icon(&mut reader(), "minecraft:torch").unwrap();
        assert_eq!(at(&icon, 32, 32), [0, 200, 0, 255]);
        assert_eq!(
            at(&icon, 0, 0),
            [0, 200, 0, 255],
            "an animated strip uses its first frame"
        );
    }

    #[test]
    fn missing_definitions_and_textures_build_nothing() {
        assert!(build_icon(&mut reader(), "minecraft:nothing").is_none());
    }

    #[test]
    fn layers_are_tinted_and_stacked() {
        let mut read = files(&[
            (
                "assets/minecraft/items/boots.json",
                br#"{"model":{"type":"minecraft:model","model":"minecraft:item/boots","tints":[{"type":"minecraft:dye","default":-16776961}]}}"#.to_vec(),
            ),
            (
                "assets/minecraft/models/item/boots.json",
                br#"{"parent":"item/generated","textures":{"layer0":"item/base","layer1":"item/overlay"}}"#.to_vec(),
            ),
            ("assets/minecraft/textures/item/base.png", png(16, 16, [255, 255, 255, 255])),
            ("assets/minecraft/textures/item/overlay.png", png(16, 16, [0, 0, 0, 0])),
        ]);
        let icon = build_icon(&mut read, "minecraft:boots").unwrap();
        assert_eq!(
            at(&icon, 10, 10),
            [0, 0, 255, 255],
            "dye default 0xff0000ff tints layer0"
        );
    }

    #[test]
    fn tints_read_constants_arrays_and_defaults() {
        let constant: Value =
            serde_json::from_str(r#"{"type":"minecraft:constant","value":[1.0,0.0,0.5]}"#).unwrap();
        assert_eq!(tint_color(&constant), 0xff0080);
        let potion: Value =
            serde_json::from_str(r#"{"type":"minecraft:potion","default":-13083194}"#).unwrap();
        assert_eq!(tint_color(&potion), 0x385dc6);
        let grass: Value = serde_json::from_str(r#"{"type":"minecraft:grass"}"#).unwrap();
        assert_eq!(tint_color(&grass), DEFAULT_GRASS);
    }

    #[test]
    fn composite_definitions_use_their_first_model() {
        let node: Value = serde_json::from_str(
            r#"{"type":"minecraft:condition","on_false":{"type":"minecraft:model","model":"minecraft:item/a"},"on_true":{"type":"minecraft:model","model":"minecraft:item/b"}}"#,
        )
        .unwrap();
        assert_eq!(pick_model(&node).unwrap().0, "minecraft:item/a");
        let select: Value = serde_json::from_str(
            r#"{"type":"minecraft:select","cases":[{"model":{"type":"minecraft:model","model":"minecraft:item/c"}}]}"#,
        )
        .unwrap();
        assert_eq!(pick_model(&select).unwrap().0, "minecraft:item/c");
    }

    #[test]
    fn a_slot_shows_the_gui_case_of_a_display_context_select() {
        let spear: Value = serde_json::from_str(
            r#"{"type":"minecraft:select","property":"minecraft:display_context","cases":[{"when":["gui","ground"],"model":{"type":"minecraft:model","model":"minecraft:item/spear"}}],"fallback":{"type":"minecraft:model","model":"minecraft:item/spear_in_hand"}}"#,
        )
        .unwrap();
        assert_eq!(pick_model(&spear).unwrap().0, "minecraft:item/spear");
    }

    /// Oracle run 52348848430: every face shows the glint of its own place in the atlas, the side of a
    /// grass block that of both its textures, and a hole none.
    #[test]
    fn a_block_icon_knows_where_the_glint_lies_on_each_face() {
        let clear = png(16, 16, [0; 4]);
        let mut read = files(&[
            (
                "assets/minecraft/models/block/test.json",
                br##"{"textures":{"a":"minecraft:block/a","b":"block/b","hole":"block/hole"},
                "elements":[{"from":[0,0,0],"to":[16,16,16],"faces":{"up":{"texture":"#a"},
                "north":{"texture":"#a"},"east":{"texture":"#hole"},"south":{"texture":"#hole"},
                "west":{"texture":"#hole"}}},
                {"from":[0,0,0],"to":[16,16,16],"faces":{"north":{"texture":"#b"}}}]}"##
                    .to_vec(),
            ),
            (
                "assets/minecraft/textures/block/a.png",
                png(16, 16, [90, 90, 90, 255]),
            ),
            ("assets/minecraft/textures/block/b.png", clear.clone()),
            ("assets/minecraft/textures/block/hole.png", clear),
        ]);
        let model = resolve_model(&mut read, "minecraft:block/test", 0).unwrap();
        let patches = faces(&mut read, &model, &[], None);
        let place = |texture: &str| {
            let at = match texture {
                "minecraft:block/a" => [32.0, 16.0],
                "minecraft:block/b" => [96.0, 64.0],
                "minecraft:block/hole" => [160.0, 112.0],
                _ => return None,
            };
            Some(SpritePlace {
                at,
                size: [16.0; 2],
                atlas: [1024.0; 2],
            })
        };
        let maps = glint_maps(&patches, ITEM_GLINT_SCALE, place);
        let marked = |map: &Image| {
            let texels = map.rgba.as_chunks::<4>().0.iter();
            let steps = texels.map(|&[a, b, c, d]| [[a, b], [c, d]].map(u16::from_le_bytes));
            steps.filter(|at| *at != [0; 2]).collect::<Vec<_>>()
        };
        let [first, second] = &maps[..] else {
            panic!("{} maps", maps.len());
        };
        let (first, second) = (marked(first), marked(second));
        // 8 tiles of 8192 steps over 1024 texels: 64 steps for each texel.
        let within = |seen: &[[u16; 2]], at: [u16; 2]| {
            seen.iter()
                .all(|step| (0..2).all(|i| (at[i] * 64..(at[i] + 16) * 64).contains(&step[i])))
        };
        assert!(within(&first, [32, 16]) && within(&second, [96, 64]));
        // A cube 40 pixels wide seen from above by 30 degrees: 800 pixels of its top, 980 of a side.
        let [top, side] = [first.len() - second.len(), second.len()];
        assert!(
            top.abs_diff(800) < 30 && side.abs_diff(980) < 30,
            "{top} {side}"
        );

        let shield = SpritePlace {
            at: [579.0, 133.0],
            size: [64.0; 2],
            atlas: [1024.0, 512.0],
        };
        let [a, b, c, d] = shield.map_texel([0.0; 2], ENTITY_GLINT_SCALE);
        let steps = [[a, b], [c, d]].map(u16::from_le_bytes);
        assert_eq!(steps, [579 * 4, 133 * 8]);
    }

    fn icons_with_slots(slots: u16) -> (ItemIcons, Rc<RefCell<Vec<u16>>>) {
        let entries = fixture();
        let map: HashMap<String, Vec<u8>> = entries.into_iter().collect();
        (
            ItemIcons::with_capacity(move |path| map.get(path).cloned(), slots),
            Rc::new(RefCell::new(Vec::new())),
        )
    }

    #[test]
    fn icons_upload_once_and_missing_items_are_remembered() {
        let (mut icons, uploads) = icons_with_slots(4);
        let log = uploads.clone();
        let mut upload = move |slot: u16, _: &Image| {
            log.borrow_mut().push(slot);
            true
        };
        let apple = icons.slot("minecraft:apple", &mut upload).unwrap();
        assert_eq!(icons.slot("minecraft:apple", &mut upload), Some(apple));
        assert_eq!(icons.slot("minecraft:nothing", &mut upload), None);
        assert_eq!(icons.slot("minecraft:nothing", &mut upload), None);
        assert_eq!(*uploads.borrow(), vec![apple]);
    }

    #[test]
    fn forgotten_cells_are_drawn_again() {
        let (mut icons, uploads) = icons_with_slots(4);
        let log = uploads.clone();
        let mut upload = move |slot: u16, _: &Image| {
            log.borrow_mut().push(slot);
            true
        };
        let stone = icons.slot("minecraft:stone", &mut upload).unwrap();
        let apple = icons.slot("minecraft:apple", &mut upload).unwrap();
        assert_ne!(stone, apple);
        icons.forget_cells();
        assert_eq!(icons.slot("minecraft:apple", &mut upload), Some(stone));
        assert_eq!(*uploads.borrow(), [stone, apple, stone]);
    }

    #[test]
    fn a_full_atlas_evicts_only_icons_not_used_this_frame() {
        let (mut icons, _) = icons_with_slots(2);
        let mut upload = |_: u16, _: &Image| true;
        let apple = icons.slot("minecraft:apple", &mut upload).unwrap();
        let stone = icons.slot("minecraft:stone", &mut upload).unwrap();
        assert_ne!(apple, stone);
        assert_eq!(
            icons.slot("minecraft:torch", &mut upload),
            None,
            "both slots were drawn this frame"
        );
        icons.begin_frame();
        icons.slot("minecraft:stone", &mut upload);
        let torch = icons.slot("minecraft:torch", &mut upload);
        assert_eq!(torch, Some(apple), "the older icon is evicted");
        assert!(!icons.entries.contains_key("minecraft:apple"));
    }

    #[test]
    fn a_failed_upload_keeps_the_fallback() {
        let (mut icons, _) = icons_with_slots(2);
        assert_eq!(icons.slot("minecraft:apple", &mut |_, _| false), None);
        assert_eq!(icons.slot("minecraft:apple", &mut |_, _| true), None);
    }

    #[test]
    fn a_spent_frame_leaves_the_icon_to_the_thread() {
        let entries = fixture();
        let map: HashMap<String, Vec<u8>> = entries.into_iter().collect();
        let mut icons = ItemIcons::new(move |path| map.get(path).cloned());
        icons.spread_builds();
        icons.spread.as_mut().unwrap().spent = FRAME_BUDGET;
        let mut upload = |_: u16, _: &Image| true;
        assert_eq!(icons.slot("minecraft:apple", &mut upload), None);
        let ready = (0..1000).find_map(|_| {
            std::thread::sleep(Duration::from_millis(5));
            icons.begin_frame();
            icons.slot("minecraft:apple", &mut upload)
        });
        assert!(ready.is_some());
    }

    fn shade_painter(shade: u8, takes: Duration) -> Painter {
        Box::new(move |_| {
            std::thread::sleep(takes);
            Some(Image {
                width: 1,
                height: 1,
                rgba: vec![shade; 4],
            })
        })
    }

    #[test]
    fn a_look_is_painted_on_the_thread_and_shown_only_under_its_own_name() {
        let mut icons = ItemIcons::new(|_| None);
        icons.spread_builds();
        icons.spread.as_mut().unwrap().spent = FRAME_BUDGET;
        let drawn = RefCell::new(Vec::new());
        let mut upload = |slot: u16, image: &Image| {
            drawn.borrow_mut().push((slot, image.rgba[0]));
            true
        };
        let looks = [("boots|trim:a", 1), ("boots|trim:b", 2)];
        for (look, shade) in looks {
            let painter = || shade_painter(shade, Duration::from_millis(20));
            assert_eq!(icons.slot_later(look, &mut upload, painter), None);
        }
        let mut slots = [None; 2];
        for _ in 0..1000 {
            std::thread::sleep(Duration::from_millis(5));
            icons.begin_frame();
            // Asked for again, it is neither ordered nor painted a second time.
            slots = looks.map(|(look, _)| {
                icons.slot_later(look, &mut upload, || unreachable!("{look} is on its way"))
            });
            if slots.iter().all(Option::is_some) {
                break;
            }
        }
        let expected = [(slots[0].unwrap(), 1), (slots[1].unwrap(), 2)];
        assert_eq!(*drawn.borrow(), expected);
    }

    /// A menu whose 27 pieces of armour a server gives another colour every tick.
    #[test]
    fn looks_that_change_every_tick_never_leave_a_slot_without_its_item() {
        const ITEMS: [&str; 3] = ["minecraft:apple", "minecraft:stone", "minecraft:torch"];
        const TICKS: usize = 200;
        let map: HashMap<String, Vec<u8>> = fixture().into_iter().collect();
        let mut icons = ItemIcons::with_capacity(move |path| map.get(path).cloned(), 64);
        icons.spread_builds();
        let look = |slot: usize, tick: usize| {
            let item = ITEMS[slot % ITEMS.len()];
            format!("{item}|tint:{:06x}", slot << 16 | tick)
        };
        let mut upload = |_: u16, _: &Image| true;
        // The tick whose colour each slot shows.
        let mut show = |icons: &mut ItemIcons, tick: usize| -> Vec<Option<usize>> {
            icons.begin_frame();
            let slots = (0..27).map(|slot| {
                let name = look(slot, tick);
                let painter = || shade_painter(1, Duration::from_micros(300));
                let shown = icons.slot_of_look(
                    &name,
                    Some((7, slot)),
                    &mut upload,
                    painter,
                    |icons, upload| icons.without_look(&name, upload),
                );
                let cell = shown.unwrap_or_else(|| panic!("slot {slot} is empty in tick {tick}"));
                let key = icons.owners[usize::from(cell)].as_deref().unwrap();
                if key == ITEMS[slot % ITEMS.len()] {
                    return None;
                }
                let shown = (0..=tick).rev().find(|&tick| key == look(slot, tick));
                assert!(shown.is_some(), "slot {slot} shows {key} in tick {tick}");
                shown
            });
            slots.collect()
        };
        let mut before = vec![None; 27];
        for tick in 0..TICKS {
            for _ in 0..3 {
                let shown = show(&mut icons, tick);
                for (old, new) in before.iter().zip(&shown) {
                    assert!(new >= old, "a slot went back from {old:?} to {new:?}");
                }
                before = shown;
                std::thread::sleep(Duration::from_millis(2));
            }
            assert!(icons.spread.as_ref().unwrap().pending.len() <= 2 * 27);
        }
        let last = Some(TICKS - 1);
        let arrived = (0..1000).any(|_| {
            std::thread::sleep(Duration::from_millis(5));
            show(&mut icons, TICKS - 1).iter().all(|tick| *tick == last)
        });
        assert!(arrived, "the newest colours are not there");
    }

    #[test]
    fn the_queue_has_an_end_and_forgets_what_nobody_waits_for() {
        let mut icons = ItemIcons::new(|_| None);
        icons.spread_builds();
        let mut upload = |_: u16, _: &Image| true;
        let (go, wait) = channel::<()>();
        icons.spread.as_mut().unwrap().spent = FRAME_BUDGET;
        let blocked = || -> Painter {
            Box::new(move |_| {
                let _ = wait.recv();
                None
            })
        };
        assert_eq!(icons.slot_later("first", &mut upload, blocked), None);
        let queued = |icons: &ItemIcons| {
            let orders = &icons.spread.as_ref().unwrap().orders;
            orders.change(|waiting| waiting.orders.len())
        };
        while queued(&icons) > 0 {
            std::thread::yield_now();
        }
        for n in 0..2 * MAX_PENDING {
            let painter = || shade_painter(1, Duration::ZERO);
            icons.slot_later(&format!("look {n}"), &mut upload, painter);
        }
        assert_eq!(queued(&icons), MAX_PENDING - 1);
        icons.begin_frame();
        assert_eq!(queued(&icons), MAX_PENDING - 1);
        // This frame wants one of them.
        icons.slot_later("look 3", &mut upload, || unreachable!());
        icons.begin_frame();
        assert_eq!(queued(&icons), 1);
        let pending = &icons.spread.as_ref().unwrap().pending;
        assert!(pending.contains_key("look 3") && pending.contains_key("first"));
        assert_eq!(pending.len(), 2);
        drop(go);
    }
}
