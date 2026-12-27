use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError, sync_channel};
use std::time::Instant;

use glam::IVec3;
use mako_assets::{Image, SheetRect, UnicodeFont};
use mako_world::World;

use crate::tile_mesh::{StaticMesh, TileBuilder, TileSnapshot};

/// So few block entities are meshed in `start` itself: a helper thread would only add a frame of
/// delay.
const INLINE_TILES: usize = 64;
/// Looking through the world for a new mesh takes at most one part in this many of the time.
const SNAPSHOT_SHARE: u32 = 20;

struct Built {
    mesh: StaticMesh,
    glyphs: Vec<(SheetRect, Image)>,
}

/// Builds the static mesh of the block entities on a helper thread. The last mesh stays in use
/// until the new one is ready, so nothing is missing in between.
pub struct TileMesher {
    builder: Arc<TileBuilder>,
    mesh: Arc<StaticMesh>,
    job: Option<Receiver<Built>>,
    next: Option<Instant>,
    /// The most block entities that `start` meshes itself.
    inline: usize,
}

impl TileMesher {
    /// `MAKO_TILE_HELPER=0` builds every mesh in `start`.
    pub fn new(builder: TileBuilder) -> Self {
        let helper = std::env::var_os("MAKO_TILE_HELPER").is_none_or(|value| value != "0");
        Self {
            builder: Arc::new(builder),
            mesh: Arc::default(),
            job: None,
            next: None,
            inline: if helper { INLINE_TILES } else { usize::MAX },
        }
    }

    /// Has every mesh ready when `start` returns, for a single picture.
    pub fn build_at_once(&mut self) {
        self.inline = usize::MAX;
    }

    pub fn builder(&self) -> &Arc<TileBuilder> {
        &self.builder
    }

    /// The mesh to draw. Only `finish` changes it.
    pub fn mesh(&self) -> &StaticMesh {
        &self.mesh
    }

    /// Whether a new mesh may be started: none is under way, and the last look through the world
    /// was long enough ago for what it cost.
    pub fn ready(&self, now: Instant) -> bool {
        self.job.is_none() && self.next.is_none_or(|next| now >= next)
    }

    /// Takes what a mesh around `eye` needs from the world and starts to build it, with vertices
    /// relative to `origin` or to a place near it (`StaticMesh::origin`). Does nothing while
    /// another mesh is under way. `banner_slot` is asked at once, for every banner, while the old
    /// mesh is still drawn: a slot that is used again must get its new picture only with `finish`.
    pub fn start(
        &mut self,
        world: &World,
        (eye, origin): ([f32; 3], IVec3),
        unicode: Option<&Arc<UnicodeFont>>,
        banner_slot: impl FnMut(u8, &[(String, u8)]) -> Option<usize>,
    ) {
        if self.job.is_some() {
            return;
        }
        let begun = Instant::now();
        let font = unicode.map(|font| &**font);
        let snapshot = TileSnapshot::take(world, (eye, origin), font, banner_slot);
        let few = snapshot.count() <= self.inline;
        let (sender, receiver) = sync_channel(1);
        let builder = Arc::clone(&self.builder);
        let last = Arc::clone(&self.mesh);
        let unicode = unicode.cloned();
        let job = move || {
            let mut glyphs = Vec::new();
            let mut keep = |rect: SheetRect, image: &Image| {
                glyphs.push((rect, image.clone()));
                true
            };
            let mut mesh = builder.assemble(snapshot, &last, unicode.as_deref(), &mut keep);
            mesh.find_clusters();
            // Nobody waits for it any more when the textures were loaded anew meanwhile.
            let _ = sender.send(Built { mesh, glyphs });
        };
        if few {
            job();
        } else {
            rayon::spawn(job);
        }
        self.job = Some(receiver);
        self.next = Some(begun + begun.elapsed() * SNAPSHOT_SHARE);
    }

    /// Takes over a mesh that is ready. `true` when `mesh` is a new one, which then has to be
    /// uploaded in the same frame. `glyph` copies a glyph of sign text into the sheet.
    pub fn finish(&mut self, mut glyph: impl FnMut(SheetRect, &Image) -> bool) -> bool {
        let Some(job) = &self.job else {
            return false;
        };
        let built = job.try_recv();
        if matches!(built, Err(TryRecvError::Empty)) {
            return false;
        }
        self.job = None;
        let Ok(built) = built else {
            return false;
        };
        for (rect, image) in &built.glyphs {
            glyph(*rect, image);
        }
        self.mesh = Arc::new(built.mesh);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mako_assets::TileSheet;
    use mako_world::{BlockState, Column, ColumnPos, Section, TileData};
    use std::time::Duration;

    fn world_with_signs(count: i32) -> World {
        let mut world = World::new();
        let mut column = Column::empty();
        for section in &mut column.sections {
            *section = Some(Section::empty());
        }
        world.insert_column(ColumnPos { x: 0, z: 0 }, column);
        for index in 0..count {
            let at = [index % 16, 5 + index / 256, index / 16 % 16];
            world.set_block(at[0], at[1], at[2], BlockState::new(63, 0));
            let lines = [
                format!("n{index}"),
                "ok".into(),
                String::new(),
                String::new(),
            ];
            world.tiles.set_data(at, TileData::Sign { lines });
        }
        world
    }

    fn builder() -> TileBuilder {
        let rect = |x| SheetRect {
            x,
            y: 0,
            width: 128,
            height: 128,
        };
        TileBuilder::new(TileSheet {
            image: Image {
                width: 1,
                height: 1,
                rgba: vec![0; 4],
            },
            rects: [("font".to_string(), rect(0)), ("sign".into(), rect(128))].into(),
            font_widths: [5; 256],
        })
    }

    const EYE: [f32; 3] = [8.0, 5.0, 8.0];

    fn start(mesher: &mut TileMesher, world: &World) {
        mesher.start(world, (EYE, IVec3::ZERO), None, |_, _| None);
    }

    fn wait(mesher: &mut TileMesher) {
        let begun = Instant::now();
        while !mesher.finish(|_, _| true) {
            assert!(begun.elapsed() < Duration::from_secs(60), "no mesh came");
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    fn built_here(world: &World) -> StaticMesh {
        let mut mesh = StaticMesh::default();
        let glyphs = |_: SheetRect, _: &Image| true;
        builder().build_static(
            world,
            &mut mesh,
            (EYE, IVec3::ZERO),
            (None, glyphs),
            |_, _| None,
        );
        mesh
    }

    #[test]
    fn a_few_signs_are_ready_at_once() {
        let world = world_with_signs(INLINE_TILES as i32);
        let mut mesher = TileMesher::new(builder());
        assert!(!mesher.finish(|_, _| true));
        start(&mut mesher, &world);
        assert!(mesher.finish(|_, _| true));
        assert_eq!(mesher.mesh().opaque, built_here(&world).opaque);
        assert!(!mesher.finish(|_, _| true));
    }

    #[test]
    fn the_helper_builds_the_same_mesh_and_the_old_one_stays_until_then() {
        let mut world = world_with_signs(300);
        let mut mesher = TileMesher::new(builder());
        mesher.inline = INLINE_TILES;
        start(&mut mesher, &world);
        assert!(!mesher.ready(Instant::now()));
        assert!(mesher.mesh().opaque.is_empty());
        wait(&mut mesher);
        let before = built_here(&world).opaque;
        assert_eq!(mesher.mesh().opaque, before);
        assert!(!mesher.mesh().clusters.is_empty());

        world.set_block(3, 5, 0, BlockState::AIR);
        start(&mut mesher, &world);
        assert_eq!(mesher.mesh().opaque, before);
        wait(&mut mesher);
        assert_eq!(mesher.mesh().opaque, built_here(&world).opaque);
        assert!(mesher.mesh().opaque.len() < before.len());

        mesher.build_at_once();
        world.set_block(4, 5, 0, BlockState::AIR);
        start(&mut mesher, &world);
        assert!(mesher.finish(|_, _| true));
        assert_eq!(mesher.mesh().opaque, built_here(&world).opaque);
    }

    #[test]
    fn looks_through_the_world_are_spaced_by_what_they_cost() {
        let world = world_with_signs(1);
        let mut mesher = TileMesher::new(builder());
        let begun = Instant::now();
        assert!(mesher.ready(begun));
        start(&mut mesher, &world);
        assert!(mesher.finish(|_, _| true));
        assert!(!mesher.ready(begun));
        assert!(mesher.ready(Instant::now() + Duration::from_secs(60)));
    }
}
