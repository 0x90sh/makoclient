//! Item icons for the 1.21.11 HUD, built at runtime from the player's own jar.
//!
//! An item resolves through `items/<name>.json` to a model. Flat models
//! (`item/generated`) composite their `layerN` textures, block models with a
//! full cube draw an isometric cube, and anything else falls back to its
//! `particle` texture. Icons are 64x64 and live in the UI icon atlas.

use std::collections::HashMap;

use mako_assets::{Image, decode_png};
use mako_render::ui::{ICON_SIZE, ICON_SLOTS};
use serde_json::Value;

const SIZE: usize = ICON_SIZE as usize;
const MAX_PARENTS: usize = 16;
const WHITE: u32 = 0xff_ffff;
const DEFAULT_GRASS: u32 = 0x7c_bd6b;
const DEFAULT_FOLIAGE: u32 = 0x59_ae30;
const SHADE_TOP: f32 = 1.0;
const SHADE_LEFT: f32 = 0.8;
const SHADE_RIGHT: f32 = 0.6;

type Reader = Box<dyn FnMut(&str) -> Option<Vec<u8>> + Send>;

/// A cube face as a parallelogram on the icon: `origin + s * u + t * v`.
struct Quad {
    origin: (f32, f32),
    u: (f32, f32),
    v: (f32, f32),
    shade: f32,
}

// The cube seen from the north-west: the top, the north face on the left and
// the west face on the right.
const TOP: Quad = Quad {
    origin: (32.0, 32.0),
    u: (-30.0, -15.0),
    v: (30.0, -15.0),
    shade: SHADE_TOP,
};
const LEFT: Quad = Quad {
    origin: (2.0, 17.0),
    u: (30.0, 15.0),
    v: (0.0, 30.0),
    shade: SHADE_LEFT,
};
const RIGHT: Quad = Quad {
    origin: (32.0, 32.0),
    u: (30.0, -15.0),
    v: (0.0, 30.0),
    shade: SHADE_RIGHT,
};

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

fn strip_namespace(id: &str) -> &str {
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
}

fn resolve_model(read: &mut Reader, id: &str, depth: usize) -> Option<Model> {
    let id = strip_namespace(id);
    if matches!(id, "builtin/generated" | "item/generated") {
        return Some(Model {
            textures: HashMap::new(),
            elements: Vec::new(),
            generated: true,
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
        }),
        None => Model {
            textures: HashMap::new(),
            elements: Vec::new(),
            generated: false,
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
    Some(model)
}

impl Model {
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

fn load_texture(read: &mut Reader, id: &str) -> Option<Image> {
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

struct Face {
    image: Image,
    uv: [f32; 4],
    tint: u32,
}

fn draw_quad(canvas: &mut Canvas, quad: &Quad, face: &Face) {
    let det = quad.u.0 * quad.v.1 - quad.u.1 * quad.v.0;
    for y in 0..SIZE {
        for x in 0..SIZE {
            let px = x as f32 + 0.5 - quad.origin.0;
            let py = y as f32 + 0.5 - quad.origin.1;
            let s = (px * quad.v.1 - py * quad.v.0) / det;
            let t = (quad.u.0 * py - quad.u.1 * px) / det;
            if !(0.0..1.0).contains(&s) || !(0.0..1.0).contains(&t) {
                continue;
            }
            let u = (face.uv[0] + s * (face.uv[2] - face.uv[0])) / 16.0;
            let v = (face.uv[1] + t * (face.uv[3] - face.uv[1])) / 16.0;
            let pixel = sample(&face.image, u.clamp(0.0, 0.999), v.clamp(0.0, 0.999));
            canvas.over(x, y, modulate(pixel, face.tint, quad.shade));
        }
    }
}

fn is_full_cube(element: &Value) -> bool {
    let corner = |key: &str| -> Option<Vec<f64>> {
        element
            .get(key)?
            .as_array()?
            .iter()
            .map(Value::as_f64)
            .collect()
    };
    corner("from").is_some_and(|from| from == [0.0; 3])
        && corner("to").is_some_and(|to| to == [16.0; 3])
}

fn load_face(
    read: &mut Reader,
    model: &Model,
    element: &Value,
    names: &[&str],
    tints: &[Value],
) -> Option<Face> {
    let face = names
        .iter()
        .find_map(|name| element.get("faces")?.get(name))?;
    let texture = model.texture(face.get("texture")?.as_str()?)?;
    let uv = face
        .get("uv")
        .and_then(Value::as_array)
        .and_then(|values| {
            let values: Vec<f32> = values
                .iter()
                .filter_map(|v| v.as_f64())
                .map(|v| v as f32)
                .collect();
            <[f32; 4]>::try_from(values).ok()
        })
        .unwrap_or([0.0, 0.0, 16.0, 16.0]);
    let tint = match face.get("tintindex").and_then(Value::as_u64) {
        Some(index) => tints.get(index as usize).map_or(DEFAULT_GRASS, tint_color),
        None => WHITE,
    };
    Some(Face {
        image: load_texture(read, texture)?,
        uv,
        tint,
    })
}

fn draw_cube(canvas: &mut Canvas, read: &mut Reader, model: &Model, tints: &[Value]) -> Option<()> {
    let element = model
        .elements
        .iter()
        .find(|element| is_full_cube(element))?;
    let top = load_face(read, model, element, &["up"], tints)?;
    let left = load_face(read, model, element, &["north", "south"], tints)?;
    let right = load_face(read, model, element, &["west", "east"], tints)?;
    draw_quad(canvas, &TOP, &top);
    draw_quad(canvas, &LEFT, &left);
    draw_quad(canvas, &RIGHT, &right);
    Some(())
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

/// Builds the 64x64 icon of an item (`minecraft:apple`), or `None` when its
/// definition or textures are missing from the jar.
pub fn build_icon(read: &mut Reader, item: &str) -> Option<Image> {
    let (model_id, tints) = match read_json(read, &asset_path(item, "items", "json"))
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
    let model = resolve_model(read, &model_id, 0)?;
    let mut canvas = Canvas::new();
    if model.generated {
        draw_layers(&mut canvas, read, &model, &tints)?;
    } else if draw_cube(&mut canvas, read, &model, &tints).is_none() {
        let particle = model.texture("#particle")?.to_string();
        draw_flat(&mut canvas, &load_texture(read, &particle)?, WHITE);
    }
    Some(canvas.into_image())
}

enum Entry {
    Slot(u16),
    Missing,
}

/// Item icons by name, uploaded lazily into the UI icon atlas. When the atlas
/// is full the least recently drawn icon that was not used this frame goes.
pub struct ItemIcons {
    read: Reader,
    entries: HashMap<String, Entry>,
    owners: Vec<Option<String>>,
    last_used: Vec<u64>,
    frame: u64,
}

impl ItemIcons {
    pub fn new(read: impl FnMut(&str) -> Option<Vec<u8>> + Send + 'static) -> Self {
        Self::with_capacity(read, ICON_SLOTS)
    }

    fn with_capacity(
        read: impl FnMut(&str) -> Option<Vec<u8>> + Send + 'static,
        slots: u16,
    ) -> Self {
        Self {
            read: Box::new(read),
            entries: HashMap::new(),
            owners: vec![None; usize::from(slots)],
            last_used: vec![0; usize::from(slots)],
            frame: 1,
        }
    }

    pub fn begin_frame(&mut self) {
        self.frame += 1;
    }

    /// The atlas slot of the item's icon, uploading it with `upload` first
    /// when needed. `None` keeps the colored square fallback.
    pub fn slot(&mut self, item: &str, upload: &mut dyn FnMut(u16, &Image) -> bool) -> Option<u16> {
        match self.entries.get(item) {
            Some(Entry::Slot(slot)) => {
                self.last_used[usize::from(*slot)] = self.frame;
                return Some(*slot);
            }
            Some(Entry::Missing) => return None,
            None => {}
        }
        let Some(image) = build_icon(&mut self.read, item) else {
            self.entries.insert(item.to_string(), Entry::Missing);
            return None;
        };
        let slot = self.claim()?;
        if !upload(slot, &image) {
            self.entries.insert(item.to_string(), Entry::Missing);
            return None;
        }
        self.owners[usize::from(slot)] = Some(item.to_string());
        self.last_used[usize::from(slot)] = self.frame;
        self.entries.insert(item.to_string(), Entry::Slot(slot));
        Some(slot)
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

    #[test]
    fn flat_items_fill_the_icon_with_their_texture() {
        let icon = build_icon(&mut reader(), "minecraft:apple").unwrap();
        assert_eq!((icon.width, icon.height), (ICON_SIZE, ICON_SIZE));
        assert_eq!(at(&icon, 0, 0), [200, 0, 0, 255]);
        assert_eq!(at(&icon, 63, 63), [200, 0, 0, 255]);
    }

    #[test]
    fn cube_items_draw_three_shaded_faces_inside_the_hexagon() {
        let icon = build_icon(&mut reader(), "minecraft:stone").unwrap();
        assert_eq!(at(&icon, 32, 20), [100, 100, 100, 255], "top is unshaded");
        assert_eq!(at(&icon, 12, 40), [80, 80, 80, 255], "left face is 0.8");
        assert_eq!(at(&icon, 52, 40), [60, 60, 60, 255], "right face is 0.6");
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
}
