//! Item models whose faces stay on the GPU. Every place one is drawn in costs one record, and all
//! places of a model one draw; `vs_model` in entity_records.wgsl puts faces and records together.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use bytemuck::{Pod, Zeroable};
use glam::Mat4;
use mako_assets::{HeldQuad, TINT_NONE};

use crate::frame_arena::{ArenaSlice, FrameArena};
use crate::player_model::PartKind;
use crate::queue_gate::GatedQueue;
use crate::ui::Color;

/// Faces kept at most, 38 MB of them. Models that come after are drawn face by face.
const MAX_FACES: usize = 1 << 18;
/// A model not drawn for this many frames is let go, looked for every `SWEEP_EVERY` frames.
const KEPT_FRAMES: u32 = 1024;
const SWEEP_EVERY: u32 = 256;
const SMALLEST_BUFFER: u64 = 1 << 20;
pub(crate) const TINTS: usize = 5;

/// One place a model is drawn in, read by `vs_model`.
#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
pub(crate) struct ModelInstance {
    /// The columns of the matrix that takes the model to where it is.
    matrix: [[f32; 3]; 4],
    /// The light of the place; for a glint its whole colour.
    lamp: [f32; 3],
    hurt: f32,
    /// Added to a place in the item atlas: gives the place on the entity sheet.
    to_sheet: [f32; 2],
    /// Added to a place in the item atlas: gives the one the glint follows.
    shift: [f32; 2],
    tints: [u32; TINTS],
    glint: u32,
}

/// A corner of a face of a model.
#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
struct ModelVertex {
    pos: [f32; 3],
    uv: [f32; 2],
    normal: [f32; 3],
    /// Which of the tints, or `TINTS` for none.
    tint: u32,
}

const INSTANCE_SIZE: usize = std::mem::size_of::<ModelInstance>();
const VERTEX_SIZE: usize = std::mem::size_of::<ModelVertex>();
const FACE_SIZE: u64 = 4 * VERTEX_SIZE as u64;

const VERTEX_ATTRIBUTES: [wgpu::VertexAttribute; 4] = wgpu::vertex_attr_array![
    0 => Float32x3, 1 => Float32x2, 2 => Float32x3, 3 => Uint32
];
const INSTANCE_ATTRIBUTES: [wgpu::VertexAttribute; 8] = wgpu::vertex_attr_array![
    4 => Float32x3, 5 => Float32x3, 6 => Float32x3, 7 => Float32x3,
    8 => Float32x4, 9 => Float32x4, 10 => Uint32x4, 11 => Uint32x2
];

pub(crate) const MODEL_LAYOUTS: [wgpu::VertexBufferLayout<'static>; 2] = [
    wgpu::VertexBufferLayout {
        array_stride: VERTEX_SIZE as u64,
        step_mode: wgpu::VertexStepMode::Vertex,
        attributes: &VERTEX_ATTRIBUTES,
    },
    wgpu::VertexBufferLayout {
        array_stride: INSTANCE_SIZE as u64,
        step_mode: wgpu::VertexStepMode::Instance,
        attributes: &INSTANCE_ATTRIBUTES,
    },
];

/// The tints as four bytes each; `None` if that would change one of them.
pub(crate) fn packed_tints(tints: &[Color; TINTS]) -> Option<[u32; TINTS]> {
    let mut packed = [0; TINTS];
    for (packed, tint) in packed.iter_mut().zip(tints) {
        let bytes = tint.map(|c| (c * 255.0).round() as u8);
        if bytes.map(|byte| f32::from(byte) / 255.0) != *tint {
            return None;
        }
        *packed = u32::from_le_bytes(bytes);
    }
    Some(packed)
}

impl ModelInstance {
    pub(crate) fn new(
        m: &Mat4,
        (lamp, hurt): ([f32; 3], f32),
        to_sheet: [f32; 2],
        shift: [f32; 2],
        tints: [u32; TINTS],
    ) -> Self {
        Self {
            matrix: [m.x_axis, m.y_axis, m.z_axis, m.w_axis].map(|c| c.truncate().to_array()),
            lamp,
            hurt,
            to_sheet,
            shift,
            tints,
            glint: 0,
        }
    }

    /// The enchantment glint over this model.
    pub(crate) fn glint(&self, color: [f32; 3]) -> Self {
        Self {
            lamp: color,
            hurt: 0.0,
            glint: 1,
            ..*self
        }
    }
}

/// The faces of something worn, for each part of the body they hang on, in the order of `PARTS`.
pub(crate) type PartFaces = [Arc<[HeldQuad]>; 6];

pub(crate) fn part_faces(quads: impl Iterator<Item = (PartKind, HeldQuad)>) -> PartFaces {
    let mut parts: [Vec<HeldQuad>; 6] = Default::default();
    for (part, quad) in quads {
        parts[part as usize].push(quad);
    }
    parts.map(Arc::from)
}

/// Where a model's faces lie in the client's memory, and how many there are.
type Key = (usize, usize);

fn key(quads: &[HeldQuad]) -> Key {
    (quads.as_ptr().addr(), quads.len())
}

#[derive(Debug)]
struct Model {
    id: u32,
    quads: Arc<[HeldQuad]>,
    /// Whether `quads` is the client's own memory, which then cannot hold anything else.
    shared: bool,
    rows: [f32; 2],
    /// The last frame it was drawn in, and compared with the client's.
    seen: AtomicU32,
}

impl Model {
    fn vertices(&self) -> Vec<ModelVertex> {
        let corners = |quad: &HeldQuad| {
            let tint = match quad.tint {
                TINT_NONE => TINTS,
                tint => usize::from(tint).min(TINTS - 1),
            } as u32;
            let (corners, uv, normal) = (quad.corners, quad.uv, quad.normal);
            (0..4).map(move |i| ModelVertex {
                pos: corners[i],
                uv: uv[i],
                normal,
                tint,
            })
        };
        self.quads.iter().flat_map(corners).collect()
    }
}

/// The models known so far.
#[derive(Debug, Default)]
struct Store {
    models: HashMap<Key, Model>,
    faces: usize,
    frame: u32,
    next_id: u32,
}

impl Store {
    fn find(&self, quads: &[HeldQuad]) -> Option<&Model> {
        let model = self.models.get(&key(quads))?;
        if model.seen.load(Ordering::Relaxed) != self.frame {
            // Its memory may hold another model by now, after a change of resource packs.
            if !model.shared && *model.quads != *quads {
                return None;
            }
            model.seen.store(self.frame, Ordering::Relaxed);
        }
        Some(model)
    }

    fn has_room(&self, faces: usize) -> bool {
        self.faces + faces <= MAX_FACES
    }

    fn add(&mut self, Wanted { key, quads, shared }: Wanted) {
        if let Some(old) = self.models.get(&key) {
            if old.shared == shared && old.quads == quads {
                return;
            }
            self.faces -= old.quads.len();
            self.models.remove(&key);
        }
        if !self.has_room(quads.len()) {
            return;
        }
        self.faces += quads.len();
        let rows = quads.iter().flat_map(|quad| quad.uv).map(|[_, v]| v);
        let rows = rows.fold([f32::INFINITY, f32::NEG_INFINITY], |[low, high], v| {
            [low.min(v), high.max(v)]
        });
        let model = Model {
            id: self.next_id,
            quads,
            shared,
            rows,
            seen: AtomicU32::new(self.frame.wrapping_sub(1)),
        };
        self.next_id = self.next_id.wrapping_add(1);
        self.models.insert(key, model);
    }

    fn next_frame(&mut self) {
        self.frame = self.frame.wrapping_add(1);
        if self.frame.is_multiple_of(SWEEP_EVERY) {
            let frame = self.frame;
            self.models
                .retain(|_, model| frame.wrapping_sub(*model.seen.get_mut()) <= KEPT_FRAMES);
            self.faces = self.models.values().map(|model| model.quads.len()).sum();
        }
    }
}

/// A model met for the first time.
#[derive(Debug, Clone)]
struct Wanted {
    key: Key,
    quads: Arc<[HeldQuad]>,
    shared: bool,
}

#[derive(Debug, Clone, Copy)]
struct Record {
    id: u32,
    faces: u32,
    instance: ModelInstance,
}

/// A model that is known, as `find` gives it.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Known {
    id: u32,
    faces: u32,
    /// The highest and the lowest place in the item atlas its faces use.
    pub(crate) rows: [f32; 2],
}

/// The models drawn in a mesh.
#[derive(Debug, Default)]
pub(crate) struct HeldModels {
    /// `None` for a mesh whose models are drawn face by face.
    store: Option<Arc<Store>>,
    records: Vec<Record>,
    /// Models met for the first time this frame.
    wanted: Vec<Wanted>,
}

impl HeldModels {
    pub(crate) fn kept() -> Self {
        Self {
            store: Some(Arc::default()),
            ..Self::default()
        }
    }

    /// The model with these faces, if they are known already. If not, they are in the next frame.
    pub(crate) fn find(&mut self, quads: &[HeldQuad]) -> Option<Known> {
        self.look_up(quads, || (Arc::from(quads), false))
    }

    /// The same for faces that never change, which are kept without a copy.
    pub(crate) fn find_shared(&mut self, quads: &Arc<[HeldQuad]>) -> Option<Known> {
        self.look_up(quads, || (quads.clone(), true))
    }

    fn look_up(
        &mut self,
        quads: &[HeldQuad],
        keep: impl FnOnce() -> (Arc<[HeldQuad]>, bool),
    ) -> Option<Known> {
        let store = self.store.as_deref()?;
        if let Some(model) = store.find(quads) {
            return Some(Known {
                id: model.id,
                faces: model.quads.len() as u32,
                rows: model.rows,
            });
        }
        let key = key(quads);
        if !quads.is_empty()
            && store.has_room(quads.len())
            && self.wanted.iter().all(|wanted| wanted.key != key)
        {
            let (quads, shared) = keep();
            self.wanted.push(Wanted { key, quads, shared });
        }
        None
    }

    pub(crate) fn push(&mut self, model: Known, instance: ModelInstance) {
        self.records.push(Record {
            id: model.id,
            faces: model.faces,
            instance,
        });
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.records.is_empty()
    }

    pub(crate) fn quads(&self) -> usize {
        self.records.iter().map(|r| r.faces as usize).sum()
    }

    /// Empties this mesh and learns the models that it and the meshes built for it have missed.
    pub(crate) fn next_frame<'a>(&mut self, parts: impl Iterator<Item = &'a Self>) {
        self.records.clear();
        if let Some(store) = self.store.as_mut().and_then(Arc::get_mut) {
            store.next_frame();
            let missed = parts.flat_map(|part| part.wanted.iter().cloned());
            for wanted in self.wanted.drain(..).chain(missed) {
                store.add(wanted);
            }
        }
        self.wanted.clear();
    }

    /// Lets a mesh built on another thread use the models of `of`, until `release`.
    pub(crate) fn share(&mut self, of: &Self) {
        self.store.clone_from(&of.store);
    }

    pub(crate) fn release(&mut self) {
        self.store = None;
    }
}

/// One draw: all places of a model.
#[derive(Debug, Clone, Copy)]
struct ModelDraw {
    glint: bool,
    id: u32,
    faces: u32,
    /// Its first vertex in the buffer of faces.
    base: i32,
    first: u32,
    count: u32,
}

/// The faces of models on the GPU and the draws of a frame.
#[derive(Clone, Default)]
pub(crate) struct ModelGeometry {
    faces: Option<wgpu::Buffer>,
    filled: u64,
    /// The first vertex of every model in `faces`.
    places: HashMap<u32, i32>,
    instances: Option<ArenaSlice>,
    draws: Vec<ModelDraw>,
    /// The records of a frame as they came, and as they are drawn; kept for their memory.
    gathered: Vec<Record>,
    order: Vec<(bool, u32, u32)>,
}

impl ModelGeometry {
    pub(crate) fn is_empty(&self) -> bool {
        self.draws.is_empty()
    }

    pub(crate) fn clear(&mut self) {
        self.instances = None;
        self.draws.clear();
    }

    /// Takes the models of `own` and of the meshes built for it. Returns the most quads any one
    /// draw takes from the index buffer.
    pub(crate) fn upload<'a>(
        &mut self,
        (device, queue): (&wgpu::Device, &GatedQueue),
        arena: &mut FrameArena,
        own: &HeldModels,
        parts: impl Iterator<Item = &'a HeldModels>,
    ) -> u32 {
        self.clear();
        let Some(store) = &own.store else { return 0 };
        self.gathered.clear();
        self.gathered.extend_from_slice(&own.records);
        for part in parts {
            self.gathered.extend_from_slice(&part.records);
        }
        if self.gathered.is_empty() {
            return 0;
        }
        self.order.clear();
        self.order.extend(
            (0u32..)
                .zip(&self.gathered)
                .map(|(index, record)| (record.instance.glint != 0, record.id, index)),
        );
        self.order.sort_unstable();
        let Some(slice) = arena.reserve((self.order.len() * INSTANCE_SIZE) as u64) else {
            return 0;
        };
        for (at, &(glint, id, index)) in self.order.iter().enumerate() {
            let record = &self.gathered[index as usize];
            let bytes = bytemuck::bytes_of(&record.instance);
            arena.write(&slice, (at * INSTANCE_SIZE) as u64, bytes);
            match self.draws.last_mut() {
                Some(draw) if (draw.glint, draw.id) == (glint, id) => draw.count += 1,
                _ => self.draws.push(ModelDraw {
                    glint,
                    id,
                    faces: record.faces,
                    base: 0,
                    first: at as u32,
                    count: 1,
                }),
            }
        }
        self.instances = Some(slice);
        if !self.place(device, queue, store) {
            self.clear();
        }
        self.draws.iter().map(|draw| draw.faces).max().unwrap_or(0)
    }

    /// Sends the faces of the models drawn now that are not on the GPU yet.
    fn place(&mut self, device: &wgpu::Device, queue: &GatedQueue, store: &Store) -> bool {
        let size = |draw: &ModelDraw| u64::from(draw.faces) * FACE_SIZE;
        let new = self
            .draws
            .iter()
            .filter(|d| !self.places.contains_key(&d.id));
        let missing: u64 = new.map(size).sum();
        let room = self.faces.as_ref().map_or(0, wgpu::Buffer::size);
        if self.filled + missing > room {
            // A new buffer, as frames on their way still read the old one.
            let all: u64 = self.draws.iter().map(size).sum();
            let most = device.limits().max_buffer_size;
            if all > most {
                return false;
            }
            let size = (all * 2).max(SMALLEST_BUFFER).next_power_of_two();
            self.faces = Some(device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("item model faces"),
                size: size.min(most),
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }));
            self.filled = 0;
            self.places.clear();
        }
        let Some(buffer) = &self.faces else {
            return self.draws.is_empty();
        };
        for draw in &mut self.draws {
            if let Some(&base) = self.places.get(&draw.id) {
                draw.base = base;
                continue;
            }
            let Some(model) = store.models.values().find(|model| model.id == draw.id) else {
                draw.count = 0;
                continue;
            };
            let vertices = model.vertices();
            let bytes: &[u8] = bytemuck::cast_slice(&vertices);
            queue.write_buffer(buffer, self.filled, bytes);
            draw.base = (self.filled / VERTEX_SIZE as u64) as i32;
            self.filled += bytes.len() as u64;
            self.places.insert(draw.id, draw.base);
        }
        true
    }

    /// Draws the models or the glints over them. The index buffer is bound already.
    pub(crate) fn draw(
        &self,
        glint: bool,
        pipeline: &wgpu::RenderPipeline,
        pass: &mut wgpu::RenderPass<'_>,
    ) {
        let (Some(faces), Some(instances)) = (&self.faces, &self.instances) else {
            return;
        };
        let mut bound = false;
        for draw in self
            .draws
            .iter()
            .filter(|draw| draw.glint == glint && draw.count > 0)
        {
            if !bound {
                pass.set_pipeline(pipeline);
                pass.set_vertex_buffer(0, faces.slice(..));
                pass.set_vertex_buffer(1, instances.slice());
                bound = true;
            }
            let places = draw.first..draw.first + draw.count;
            pass.draw_indexed(0..draw.faces * 6, draw.base, places);
        }
    }
}

#[cfg(test)]
mod testing {
    use glam::{Mat3, Vec3};

    use super::*;
    use crate::entities::{EntityVertex, GLINT_TEXELS_PER_TILE, SHEET_HEIGHT, SHEET_WIDTH};
    use crate::player_model::{entity_lights, lit};

    impl HeldModels {
        pub(crate) fn len(&self) -> usize {
            self.records.len()
        }

        /// The quads `vs_model` makes of the records, one after the other. A mesh built for
        /// another one no longer has the models itself, so they are taken from `of`.
        pub(crate) fn vertices(&self, of: &Self, glint: bool) -> Vec<EntityVertex> {
            let store = of.store.as_ref();
            let mut out = Vec::new();
            for record in &self.records {
                if (record.instance.glint != 0) != glint {
                    continue;
                }
                let mut models = store.unwrap().models.values();
                let model = models.find(|m| m.id == record.id).unwrap();
                let vertices = model.vertices();
                assert_eq!(vertices.len(), record.faces as usize * 4);
                out.extend(vertices.iter().map(|v| record.instance.vertex(v)));
            }
            out
        }
    }

    impl ModelInstance {
        /// What `vs_model` does, step for step.
        fn vertex(&self, v: &ModelVertex) -> EntityVertex {
            let [x, y, z, at] = self.matrix.map(Vec3::from);
            let m = Mat4::from_cols(x.extend(0.0), y.extend(0.0), z.extend(0.0), at.extend(1.0));
            let [across, down] = v.uv;
            let on_sheet = [
                (across + self.to_sheet[0]) / SHEET_WIDTH as f32,
                (down + self.to_sheet[1]) / SHEET_HEIGHT as f32,
            ];
            let (uv, color, extra) = if self.glint != 0 {
                let texel = [across + self.shift[0], down + self.shift[1]];
                let [r, g, b] = self.lamp;
                let uv = texel.map(|c| c / GLINT_TEXELS_PER_TILE);
                (uv, [r, g, b, 1.0], on_sheet)
            } else {
                let tint = self.tints.get(v.tint as usize).map_or([1.0; 4], |tint| {
                    tint.to_le_bytes().map(|byte| f32::from(byte) / 255.0)
                });
                let (light, _) = entity_lights(Mat3::from_mat4(m) * Vec3::from(v.normal));
                (on_sheet, lit(tint, light, self.lamp), [1.0, self.hurt])
            };
            EntityVertex {
                pos: m.transform_point3(Vec3::from(v.pos)).to_array(),
                uv,
                color,
                extra,
            }
        }
    }

    impl ModelGeometry {
        pub(crate) fn draws_and_bytes(&self) -> (usize, u64) {
            (self.draws.len(), self.filled)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn quads(z: f32) -> Vec<HeldQuad> {
        vec![HeldQuad {
            corners: [[0.0, 1.0, z], [1.0, 1.0, z], [1.0, 0.0, z], [0.0, 0.0, z]],
            uv: [[10.0, 20.0], [26.0, 20.0], [26.0, 36.0], [10.0, 36.0]],
            normal: [0.0, 0.0, 1.0],
            tint: TINT_NONE,
        }]
    }

    fn frame(models: &mut HeldModels) {
        models.next_frame(std::iter::empty());
    }

    #[test]
    fn the_layouts_cover_the_whole_records() {
        for layout in MODEL_LAYOUTS {
            let last = layout.attributes.last().unwrap();
            assert_eq!(last.offset + last.format.size(), layout.array_stride);
        }
        let shader = include_str!("entity_records.wgsl");
        assert!(shader.contains(&format!("array<u32, {TINTS}>")));
        assert!(shader.contains(&format!("v.tint < {TINTS}u")));
        let tile = crate::entities::GLINT_TEXELS_PER_TILE;
        assert!(shader.contains(&format!("const GLINT_TILE: f32 = {tile:.1};")));
    }

    #[test]
    fn a_model_is_known_from_the_frame_after_it_was_met() {
        let mut models = HeldModels::kept();
        let sword = quads(0.5);
        frame(&mut models);
        assert!(models.find(&sword).is_none());
        assert!(models.find(&sword).is_none());
        assert_eq!(models.wanted.len(), 1);
        frame(&mut models);
        let known = models.find(&sword).unwrap();
        assert_eq!((known.faces, known.rows), (1, [20.0, 36.0]));
        assert!(models.find(&[]).is_none());
        assert!(models.wanted.is_empty());
    }

    #[test]
    fn another_model_in_the_same_memory_is_not_taken_for_the_old_one() {
        let mut models = HeldModels::kept();
        let mut memory = quads(0.5);
        models.find(&memory);
        frame(&mut models);
        let old = models.find(&memory).unwrap();
        frame(&mut models);
        memory.copy_from_slice(&quads(0.7));
        assert!(models.find(&memory).is_none());
        frame(&mut models);
        assert_ne!(models.find(&memory).unwrap().id, old.id);
    }

    #[test]
    fn a_model_no_longer_drawn_is_let_go() {
        let mut models = HeldModels::kept();
        let (sword, bow) = (quads(0.5), quads(0.7));
        models.find(&sword);
        models.find(&bow);
        for _ in 0..KEPT_FRAMES + 2 * SWEEP_EVERY {
            frame(&mut models);
            models.find(&sword);
        }
        let store = models.store.as_ref().unwrap();
        assert_eq!((store.models.len(), store.faces), (1, 1));
        assert!(store.models.contains_key(&key(&sword)));
    }

    #[test]
    fn a_mesh_on_another_thread_reports_what_it_missed() {
        let mut models = HeldModels::kept();
        let sword = quads(0.5);
        let mut part = HeldModels::default();
        assert!(part.find(&sword).is_none() && part.wanted.is_empty());
        part.share(&models);
        assert!(part.find(&sword).is_none());
        part.release();
        models.next_frame([&part].into_iter());
        assert!(models.find(&sword).is_some());
    }

    #[test]
    fn faces_that_never_change_are_kept_without_a_copy() {
        let head = quads(0.5).into_iter().map(|quad| (PartKind::Head, quad));
        let arm = quads(0.7).into_iter().map(|quad| (PartKind::LeftArm, quad));
        let parts = part_faces(head.chain(arm));
        assert_eq!(parts.each_ref().map(|part| part.len()), [1, 0, 0, 1, 0, 0]);
        let mut models = HeldModels::kept();
        assert!(models.find_shared(&parts[0]).is_none());
        frame(&mut models);
        assert!(models.find_shared(&parts[0]).is_some());
        assert_eq!(Arc::strong_count(&parts[0]), 2);
    }

    #[test]
    fn only_tints_that_fit_four_bytes_are_packed() {
        let exact = [0.2, 0.4, 0.6, 1.0];
        let packed = packed_tints(&[exact; TINTS]).unwrap();
        assert_eq!(packed[0].to_le_bytes(), [51, 102, 153, 255]);
        let mut tints = [exact; TINTS];
        tints[3][1] = 0.5;
        assert_eq!(packed_tints(&tints), None);
        tints[3][1] = f32::NAN;
        assert_eq!(packed_tints(&tints), None);
        tints[3][1] = 1.5;
        assert_eq!(packed_tints(&tints), None);
    }
}
