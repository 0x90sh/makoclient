//! Which conduits are active, how long they have been, and what is drawn of them. The client
//! works the frame of prismarine out by itself, as no packet says it.

use glam::{DVec3, Vec3};
use mako_assets::Image;
use mako_render::v774::conduit::{self, PICTURE};
use mako_render::v774::{EntityMeshV774, MobQuad};
use mako_world_v774::{BlockRegistry, World};
use rustc_hash::FxHashMap;

use super::picture;

/// A conduit looks at the blocks around it once in this many ticks.
const LOOK_EVERY: u32 = 40;
/// Blocks of its frame that wake a conduit, and those that open its eye (Minecraft Wiki, Conduit).
const FRAME_ACTIVE: usize = 16;
const FRAME_WHOLE: usize = 42;
/// Conduits kept in mind at once.
const MAX_KNOWN: usize = 1024;
const TEXTURES: &str = "assets/minecraft/textures/entity/conduit";

#[derive(Debug, Default, Clone, Copy)]
struct Conduit {
    /// Ticks since the client saw it, and how many of them it was active.
    age: u32,
    turning: u32,
    frame: usize,
}

impl Conduit {
    fn active(&self) -> bool {
        self.frame >= FRAME_ACTIVE
    }
}

/// The textures of the jar and the pictures of the wind last put into the cell.
struct Pictures {
    still: Image,
    wind: [Image; 2],
    shown: Option<u32>,
}

#[derive(Default)]
pub struct Conduits {
    known: FxHashMap<[i32; 3], Conduit>,
    ticks: u32,
    /// Read on first use. What can't be read stays `Some(None)` until the packs change.
    pictures: Option<Option<Pictures>>,
}

/// Where and when a frame is drawn.
pub struct View {
    /// The camera's directions right and up.
    pub camera: [Vec3; 2],
    pub eye: DVec3,
    pub partial: f32,
    pub game_ticks: f64,
}

impl Conduits {
    /// The resource packs have changed: the pictures are read again.
    pub fn forget_pictures(&mut self) {
        self.pictures = None;
    }

    pub fn tick(&mut self, world: &World, registry: &BlockRegistry) {
        self.ticks = (self.ticks + 1) % LOOK_EVERY;
        let look = self.ticks == 0;
        self.known.retain(|&at, conduit| {
            if name_at(world, registry, at) != Some("conduit") {
                return false;
            }
            conduit.age += 1;
            if look {
                conduit.frame = frame_blocks(world, registry, at);
            }
            conduit.turning += u32::from(conduit.active());
            true
        });
    }

    /// Draws the conduit at `at` if it is active; `false` leaves its shell to the caller.
    /// `cell` is where its pictures go, `light` the sky and block light of its block.
    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &mut self,
        at: [i32; 3],
        corner: Vec3,
        view: &View,
        cell: u16,
        light: [u8; 2],
        quads: &mut Vec<MobQuad>,
        mesh: &mut EntityMeshV774,
        uploads: &mut Vec<picture::Upload>,
        read: &mut dyn FnMut(&str) -> Option<Vec<u8>>,
    ) -> bool {
        if self.known.len() >= MAX_KNOWN && !self.known.contains_key(&at) {
            return false;
        }
        let conduit = *self.known.entry(at).or_default();
        if !conduit.active() {
            return false;
        }
        let pictures = self.pictures.get_or_insert_with(|| Pictures::load(read));
        let Some(pictures) = pictures else {
            return false;
        };
        uploads.extend(
            pictures
                .turn_to(view.game_ticks)
                .map(|image| (cell, image, None)),
        );
        let middle = corner + Vec3::splat(0.5);
        let age = conduit.age as f32 + view.partial;
        quads.clear();
        conduit::cage(middle, age, conduit.turning as f32 + view.partial, quads);
        conduit::wind(middle, conduit.age, quads);
        let open = conduit.frame >= FRAME_WHOLE;
        conduit::eye(middle, age, open, view.camera, quads);
        mesh.push_in_cell(quads, cell, [PICTURE; 2], light);
        true
    }
}

impl Pictures {
    fn load(read: &mut dyn FnMut(&str) -> Option<Vec<u8>>) -> Option<Self> {
        let mut load = |name: &str, size: [u32; 2]| {
            picture::load(&format!("{TEXTURES}/{name}.png"), size, read)
        };
        let mut still = Image {
            width: PICTURE,
            height: PICTURE,
            rgba: vec![0; (PICTURE * PICTURE * 4) as usize],
        };
        for (name, size, to) in [
            ("base", [32, 16], conduit::SHELL_AT),
            ("cage", [32, 16], conduit::CAGE_AT),
            ("open_eye", [16, 16], conduit::OPEN_EYE_AT),
            ("closed_eye", [16, 16], conduit::CLOSED_EYE_AT),
        ] {
            copy(&load(name, size)?, 0, size, &mut still, to);
        }
        let [width, height] = conduit::WIND_FRAME;
        let strip = [width, height * conduit::WIND_FRAMES];
        Some(Self {
            still,
            wind: [load("wind", strip)?, load("wind_vertical", strip)?],
            shown: None,
        })
    }

    /// The whole cell with the wind's pictures of this moment, if they are not those last given.
    fn turn_to(&mut self, game_ticks: f64) -> Option<Image> {
        let frame = (game_ticks / conduit::WIND_FRAME_TICKS)
            .rem_euclid(f64::from(conduit::WIND_FRAMES)) as u32
            % conduit::WIND_FRAMES;
        if self.shown == Some(frame) {
            return None;
        }
        self.shown = Some(frame);
        let size = conduit::WIND_FRAME;
        for (from, at) in self.wind.iter().zip(conduit::WIND_AT) {
            copy(from, frame * size[1], size, &mut self.still, at);
        }
        Some(self.still.clone())
    }
}

/// Copies `size` pixels from row `from_row` of `from` to `at` in `to`.
fn copy(from: &Image, from_row: u32, size: [u32; 2], to: &mut Image, at: [u32; 2]) {
    let bytes = size[0] as usize * 4;
    for row in 0..size[1] {
        let start = ((from_row + row) * from.width) as usize * 4;
        let end = (((at[1] + row) * to.width + at[0]) * 4) as usize;
        to.rgba[end..end + bytes].copy_from_slice(&from.rgba[start..start + bytes]);
    }
}

fn name_at<'a>(world: &World, registry: &'a BlockRegistry, [x, y, z]: [i32; 3]) -> Option<&'a str> {
    registry.short_name(world.block(x, y, z)?)
}

/// The frame's blocks around the conduit at `at`: three rings of 5 by 5 blocks. None count while
/// one of the 27 blocks around it holds no water (Minecraft Wiki, Conduit).
fn frame_blocks(world: &World, registry: &BlockRegistry, at: [i32; 3]) -> usize {
    let cube = |reach: i32| {
        (-reach..=reach).flat_map(move |x| {
            (-reach..=reach).flat_map(move |y| (-reach..=reach).map(move |z| [x, y, z]))
        })
    };
    let to = |offset: [i32; 3]| [0, 1, 2].map(|i| at[i] + offset[i]);
    if !cube(1).all(|offset| holds_water(world, registry, to(offset))) {
        return 0;
    }
    cube(2)
        .filter(|offset| {
            let far = offset.map(i32::abs);
            far.contains(&0) && far.contains(&2)
        })
        .filter(|&offset| {
            matches!(
                name_at(world, registry, to(offset)),
                Some("prismarine" | "prismarine_bricks" | "dark_prismarine" | "sea_lantern")
            )
        })
        .count()
}

fn holds_water(world: &World, registry: &BlockRegistry, [x, y, z]: [i32; 3]) -> bool {
    let Some(state) = world.block(x, y, z) else {
        return false;
    };
    matches!(
        registry.short_name(state),
        Some("water" | "bubble_column" | "kelp" | "kelp_plant" | "seagrass" | "tall_seagrass")
    ) || registry.state(state).is_some_and(|info| {
        info.properties
            .iter()
            .any(|(key, value)| key.as_ref() == "waterlogged" && value.as_ref() == "true")
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn the_frame_has_42_places() {
        let places = (-2i32..=2)
            .flat_map(|x| (-2i32..=2).flat_map(move |y| (-2i32..=2).map(move |z| [x, y, z])))
            .filter(|offset| {
                let far = offset.map(i32::abs);
                far.contains(&0) && far.contains(&2)
            })
            .count();
        assert_eq!(places, FRAME_WHOLE);
    }

    const REPORT: &[u8] = br#"{
        "minecraft:air": {"states": [{"id": 0, "default": true}]},
        "minecraft:water": {"states": [{"id": 1, "default": true, "properties": {"level": "0"}}]},
        "minecraft:prismarine": {"states": [{"id": 2, "default": true}]},
        "minecraft:conduit": {"states": [
            {"id": 3, "default": true, "properties": {"waterlogged": "true"}}
        ]}
    }"#;

    #[test]
    fn a_conduit_wakes_in_water_and_a_frame_and_sleeps_without() {
        let registry = BlockRegistry::from_blocks_report(REPORT).unwrap();
        let dimension = mako_world_v774::Dimension::OVERWORLD;
        let mut world = World::new(dimension);
        world.insert_column(
            0,
            0,
            mako_world_v774::Column {
                sections: vec![mako_world_v774::Section::Uniform(1); dimension.sections()],
                biomes: Vec::new(),
                sky_light: Vec::new(),
                block_light: Vec::new(),
                block_entities: Default::default(),
            },
        );
        let at = [8, 60, 8];
        world.set_block(8, 60, 8, 3);
        for a in -2..=2i32 {
            for b in -2..=2i32 {
                if a.abs().max(b.abs()) == 2 {
                    world.set_block(8 + a, 60 + b, 8, 2);
                    world.set_block(8 + a, 60, 8 + b, 2);
                    world.set_block(8, 60 + a, 8 + b, 2);
                }
            }
        }
        let mut conduits = Conduits::default();
        conduits.known.insert(at, Conduit::default());
        for _ in 0..LOOK_EVERY {
            assert!(!conduits.known[&at].active());
            conduits.tick(&world, &registry);
        }
        assert_eq!(conduits.known[&at].frame, FRAME_WHOLE);
        world.set_block(9, 60, 8, 0);
        for _ in 0..LOOK_EVERY {
            conduits.tick(&world, &registry);
        }
        assert!(!conduits.known[&at].active());
        assert_eq!(conduits.known[&at].turning, LOOK_EVERY);
        world.set_block(8, 60, 8, 1);
        conduits.tick(&world, &registry);
        assert!(conduits.known.is_empty());
    }

    #[test]
    fn a_broken_picture_is_read_once_until_the_packs_change() {
        let at = [0; 3];
        let mut conduits = Conduits::default();
        let awake = Conduit {
            frame: FRAME_WHOLE,
            ..Conduit::default()
        };
        conduits.known.insert(at, awake);
        let view = View {
            camera: [Vec3::X, Vec3::Y],
            eye: DVec3::ZERO,
            partial: 0.0,
            game_ticks: 0.0,
        };
        let mut reads = 0;
        for changes in 1..=2 {
            for _frame in 0..3 {
                let (mut quads, mut uploads) = (Vec::new(), Vec::new());
                let mut read = |_: &str| {
                    reads += 1;
                    Some(vec![1, 2, 3])
                };
                assert!(!conduits.draw(
                    at,
                    Vec3::ZERO,
                    &view,
                    0,
                    [15, 0],
                    &mut quads,
                    &mut EntityMeshV774::default(),
                    &mut uploads,
                    &mut read,
                ));
                assert!(uploads.is_empty());
            }
            assert_eq!(reads, changes);
            conduits.forget_pictures();
        }
    }

    #[test]
    fn the_wind_moves_on_every_three_ticks() {
        let image = |width, height, value| Image {
            width,
            height,
            rgba: vec![value; (width * height * 4) as usize],
        };
        let [width, height] = conduit::WIND_FRAME;
        let strip = |value| image(width, height * conduit::WIND_FRAMES, value);
        let mut pictures = Pictures {
            still: image(PICTURE, PICTURE, 0),
            wind: [strip(1), strip(2)],
            shown: None,
        };
        let first = pictures.turn_to(0.0).map(|image| image.rgba);
        let at = conduit::WIND_AT.map(|[x, y]| ((y * PICTURE + x) * 4) as usize);
        assert_eq!(
            first.map(|rgba| (rgba[at[0]], rgba[at[1]], rgba[0])),
            Some((1, 2, 0))
        );
        assert!(pictures.turn_to(2.9).is_none());
        assert!(pictures.turn_to(3.0).is_some());
        assert!(pictures.turn_to(66.0 + 3.0).is_none());
    }
}
