use std::borrow::Cow;
use std::collections::HashMap;

use mako_assets::{BlockAtlas, Image, TileUpdate, UvRect};
use mako_world::blocks::render_tables;
use rayon::prelude::*;
use wgpu::util::DeviceExt;

const TILE: u32 = 16;
const CELL: u32 = 4;

#[derive(Clone, Copy)]
enum Style {
    Opaque,
    Cutout,
    Translucent(u8),
}

fn hash(name: &str) -> u32 {
    name.bytes().fold(0x811C_9DC5u32, |h, b| {
        (h ^ u32::from(b)).wrapping_mul(0x0100_0193)
    })
}

fn is_grey(name: &str) -> bool {
    name == "grass_top"
        || name == "water_still"
        || name == "water_flow"
        || name == "tallgrass"
        || name == "fern"
        || name == "reeds"
        || name.starts_with("leaves_")
        || name.starts_with("double_plant_grass")
        || name.starts_with("double_plant_fern")
}

fn style(name: &str) -> Style {
    if name == "water_still" || name == "water_flow" {
        Style::Translucent(170)
    } else if name == "ice" || name == "slime" || name.starts_with("glass_") {
        Style::Translucent(140)
    } else if name.starts_with("leaves_")
        || name.starts_with("sapling_")
        || name.starts_with("flower_")
        || name.starts_with("double_plant_")
        || (name.starts_with("mushroom_") && !name.starts_with("mushroom_block"))
        || matches!(
            name,
            "glass"
                | "web"
                | "tallgrass"
                | "fern"
                | "deadbush"
                | "reeds"
                | "mob_spawner"
                | "beacon"
        )
    {
        Style::Cutout
    } else {
        Style::Opaque
    }
}

fn base_color(name: &str) -> [u8; 3] {
    if is_grey(name) {
        return [200, 200, 200];
    }
    let h = hash(name);
    [
        64 + (h & 0x7F) as u8 + ((h >> 21) & 0x1F) as u8,
        64 + ((h >> 7) & 0x7F) as u8,
        64 + ((h >> 14) & 0x7F) as u8,
    ]
}

fn pixel(name: &str, x: u32, y: u32) -> [u8; 4] {
    let alt = ((x / CELL) + (y / CELL)).is_multiple_of(2);
    if name == "grass_side_overlay" {
        return if y < CELL {
            [200, 200, 200, 255]
        } else {
            [0, 0, 0, 0]
        };
    }
    let mut c = base_color(name);
    if name == "grass_side" {
        c = [134, 96, 67];
    }
    if !alt {
        c = c.map(|v| (u16::from(v) * 4 / 5) as u8);
    }
    let alpha = match style(name) {
        Style::Opaque => 255,
        Style::Cutout if alt => 255,
        Style::Cutout => 0,
        Style::Translucent(a) => a,
    };
    [c[0], c[1], c[2], alpha]
}

fn cell_pixel(name: &str, x: u32, y: u32) -> [u8; 4] {
    if let Some(base) = name.strip_suffix("_opaque") {
        let mut p = pixel(base, x, y);
        p[3] = 255;
        p
    } else {
        pixel(name, x, y)
    }
}

pub fn checker_atlas() -> BlockAtlas {
    let mut names: Vec<String> = Vec::new();
    for name in render_tables().texture_names().iter().skip(1) {
        names.push(name.clone());
        if name.starts_with("leaves_") {
            names.push(format!("{name}_opaque"));
        }
    }
    let columns = (names.len() as f32).sqrt().ceil() as u32;
    let rows = (names.len() as u32).div_ceil(columns);
    let width = columns * TILE;
    let height = rows * TILE;
    let mut rgba = vec![0u8; (width * height * 4) as usize];
    for (i, name) in names.iter().enumerate() {
        let (cx, cy) = (i as u32 % columns, i as u32 / columns);
        for y in 0..TILE {
            for x in 0..TILE {
                let at = (((cy * TILE + y) * width + cx * TILE + x) * 4) as usize;
                rgba[at..at + 4].copy_from_slice(&cell_pixel(name, x, y));
            }
        }
    }
    let tiles = names
        .iter()
        .enumerate()
        .map(|(i, name)| {
            let (cx, cy) = (i as u32 % columns, i as u32 / columns);
            let rect = UvRect {
                u0: cx as f32 / columns as f32,
                v0: cy as f32 / rows as f32,
                u1: (cx + 1) as f32 / columns as f32,
                v1: (cy + 1) as f32 / rows as f32,
            };
            (name.clone(), rect)
        })
        .collect::<HashMap<_, _>>();
    BlockAtlas {
        image: Image {
            width,
            height,
            rgba,
        },
        tiles,
    }
}

/// The picture and its smaller copies. The first level is the picture itself, not a copy.
pub fn mip_chain(base: &Image, levels: u8) -> Vec<Cow<'_, Image>> {
    let mut chain = vec![Cow::Borrowed(base)];
    for _ in 0..levels {
        let next = match chain.last() {
            Some(last) if last.width > 1 || last.height > 1 => downsample(last),
            _ => break,
        };
        chain.push(Cow::Owned(next));
    }
    chain
}

/// The picture at half its size.
pub(crate) fn downsample(src: &Image) -> Image {
    let width = (src.width / 2).max(1);
    let height = (src.height / 2).max(1);
    let mut rgba = vec![0u8; (width * height * 4) as usize];
    downsample_into(&src.rgba, src.width, src.height, &mut rgba);
    Image {
        width,
        height,
        rgba,
    }
}

/// From this many texels on, the rows are shared between threads.
const PARALLEL_TEXELS: usize = 512 * 512;
const PARALLEL_ROWS: usize = 64;

fn downsample_into(src: &[u8], src_width: u32, src_height: u32, rgba: &mut [u8]) {
    let src = src.as_chunks::<4>().0;
    let out = rgba.as_chunks_mut::<4>().0;
    let size = (src_width as usize, src_height as usize);
    let width = (size.0 / 2).max(1);
    if out.len() >= PARALLEL_TEXELS {
        out.par_chunks_mut(width * PARALLEL_ROWS)
            .enumerate()
            .for_each(|(index, rows)| downsample_rows(src, size, index * PARALLEL_ROWS, rows));
    } else {
        downsample_rows(src, size, 0, out);
    }
}

fn downsample_rows(
    src: &[[u8; 4]],
    (src_width, src_height): (usize, usize),
    first: usize,
    out: &mut [[u8; 4]],
) {
    let width = (src_width / 2).max(1);
    let line = |y: usize| &src[y.min(src_height - 1) * src_width..][..src_width];
    for (y, row) in out.chunks_exact_mut(width).enumerate() {
        let y = 2 * (first + y);
        let (top, bottom) = (line(y), line(y + 1));
        if src_width == 1 {
            row[0] = average([top[0], top[0], bottom[0], bottom[0]]);
            continue;
        }
        let pairs = top.as_chunks::<2>().0.iter().zip(bottom.as_chunks::<2>().0);
        for (texel, (&[a, b], &[c, d])) in row.iter_mut().zip(pairs) {
            *texel = average([a, b, c, d]);
        }
    }
}

/// The mean colour weighted by alpha, so that clear texels do not darken an edge.
fn average(group: [[u8; 4]; 4]) -> [u8; 4] {
    let alpha = group[0][3];
    if group.iter().all(|texel| texel[3] == alpha) {
        return plain_average(group);
    }
    let sum_a: u32 = group.iter().map(|p| u32::from(p[3])).sum();
    let mut out = [0u8; 4];
    out[3] = ((sum_a + 2) / 4) as u8;
    for (c, slot) in out.iter_mut().enumerate().take(3) {
        let weighted: u32 = group
            .iter()
            .map(|p| u32::from(p[c]) * u32::from(p[3]))
            .sum();
        *slot = ((weighted + sum_a / 2) / sum_a) as u8;
    }
    out
}

/// With one alpha for all four texels the weights cancel out: the rounded mean of each channel,
/// two channels at a time.
fn plain_average(group: [[u8; 4]; 4]) -> [u8; 4] {
    const PAIR: u32 = 0x00FF_00FF;
    const HALF: u32 = 0x0002_0002;
    let texels = group.map(u32::from_le_bytes);
    let even = texels.iter().map(|t| t & PAIR).sum::<u32>() + HALF;
    let odd = texels.iter().map(|t| (t >> 8) & PAIR).sum::<u32>() + HALF;
    (((even >> 2) & PAIR) | (((odd >> 2) & PAIR) << 8)).to_le_bytes()
}

#[derive(Default)]
pub struct TileMips {
    buf: Vec<u8>,
}

impl TileMips {
    pub fn for_each_level(
        &mut self,
        base: &[u8],
        size: u32,
        levels: u32,
        mut each: impl FnMut(u32, u32, &[u8]),
    ) {
        let bytes = |side: u32| side as usize * side as usize * 4;
        let half = bytes(size / 2);
        if self.buf.len() < 2 * half {
            self.buf.resize(2 * half, 0);
        }
        let (mut dst, mut src) = self.buf.split_at_mut(half);
        let mut side = size;
        for level in 1..levels {
            if side < 2 {
                break;
            }
            let next = side / 2;
            let from = if level == 1 { base } else { &*src };
            downsample_into(&from[..bytes(side)], side, side, &mut dst[..bytes(next)]);
            each(level, next, &dst[..bytes(next)]);
            std::mem::swap(&mut dst, &mut src);
            side = next;
        }
    }
}

/// The smaller copies the atlas texture always holds: the most the mipmap setting offers.
const ATLAS_LEVELS: u8 = 4;
/// Direct3D 12 copies from such an offset directly, from any other through one more buffer.
const COPY_OFFSET_ALIGNMENT: usize = 512;

/// The block atlas on the graphics card. It holds every mip level whatever the setting is, so a
/// new setting only takes a new view and nobody has to keep the picture in memory. Animated tiles
/// go up together, in one buffer for all of them.
pub struct AtlasTexture {
    texture: wgpu::Texture,
    view: wgpu::TextureView,
    levels: u8,
    mips: TileMips,
    staged: Vec<u8>,
    tiles: Vec<StagedTile>,
}

struct StagedTile {
    x: u32,
    y: u32,
    size: u32,
    start: usize,
}

struct StagedLevel {
    level: u32,
    side: u32,
    row: u32,
    offset: usize,
}

impl StagedLevel {
    fn end(&self) -> usize {
        self.offset + (self.row * self.side) as usize
    }
}

/// How the levels of one tile follow each other in the upload buffer.
fn staged_levels(size: u32, levels: u32) -> impl Iterator<Item = StagedLevel> {
    let mut next = 0usize;
    (0..levels)
        .map(move |level| (level, size >> level))
        .take_while(|&(_, side)| side > 0)
        .map(move |(level, side)| {
            let place = StagedLevel {
                level,
                side,
                row: (side * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT),
                offset: next,
            };
            next = place.end().next_multiple_of(COPY_OFFSET_ALIGNMENT);
            place
        })
}

fn atlas_view(texture: &wgpu::Texture, levels: u8) -> wgpu::TextureView {
    texture.create_view(&wgpu::TextureViewDescriptor {
        label: Some("block atlas"),
        mip_level_count: Some(u32::from(levels) + 1),
        ..Default::default()
    })
}

impl AtlasTexture {
    /// `levels` is the mipmap setting: how many smaller copies the view offers.
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue, image: &Image, levels: u8) -> Self {
        let chain = mip_chain(image, ATLAS_LEVELS);
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("block atlas"),
            size: wgpu::Extent3d {
                width: image.width,
                height: image.height,
                depth_or_array_layers: 1,
            },
            mip_level_count: chain.len() as u32,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        for (level, picture) in chain.iter().enumerate() {
            queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &texture,
                    mip_level: level as u32,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                &picture.rgba,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(picture.width * 4),
                    rows_per_image: Some(picture.height),
                },
                wgpu::Extent3d {
                    width: picture.width,
                    height: picture.height,
                    depth_or_array_layers: 1,
                },
            );
        }
        let levels = levels.min(chain.len() as u8 - 1);
        Self {
            view: atlas_view(&texture, levels),
            texture,
            levels,
            mips: TileMips::default(),
            staged: Vec::new(),
            tiles: Vec::new(),
        }
    }

    pub fn view(&self) -> &wgpu::TextureView {
        &self.view
    }

    pub fn levels(&self) -> u8 {
        self.levels
    }

    /// Follows the mipmap setting. What binds `view` needs a new bind group when this is true.
    pub fn set_levels(&mut self, levels: u8) -> bool {
        let levels = levels.min(self.texture.mip_level_count() as u8 - 1);
        if levels == self.levels {
            return false;
        }
        self.levels = levels;
        self.view = atlas_view(&self.texture, levels);
        true
    }

    pub fn sampler(&self, device: &wgpu::Device) -> wgpu::Sampler {
        device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("block atlas"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Nearest,
            min_filter: wgpu::FilterMode::Nearest,
            mipmap_filter: if self.levels > 0 {
                wgpu::MipmapFilterMode::Linear
            } else {
                wgpu::MipmapFilterMode::Nearest
            },
            ..Default::default()
        })
    }

    /// Takes the next picture of an animated tile. Only the last one before `record` is uploaded.
    pub fn push(&mut self, update: &TileUpdate<'_>) {
        let TileUpdate { x, y, size, rgba } = *update;
        if x + size > self.texture.width() || y + size > self.texture.height() {
            return;
        }
        let levels = self.texture.mip_level_count();
        let known = self
            .tiles
            .iter()
            .find(|tile| (tile.x, tile.y, tile.size) == (x, y, size))
            .map(|tile| tile.start);
        let start = known.unwrap_or_else(|| {
            let start = self.staged.len().next_multiple_of(COPY_OFFSET_ALIGNMENT);
            let length = staged_levels(size, levels).last().map_or(0, |l| l.end());
            self.staged.resize(start + length, 0);
            self.tiles.push(StagedTile { x, y, size, start });
            start
        });
        let staged = &mut self.staged[start..];
        let mut places = staged_levels(size, levels);
        let mut put = |rgba: &[u8]| {
            let Some(place) = places.next() else {
                return;
            };
            let rows = rgba.chunks_exact(place.side as usize * 4);
            let lines = staged[place.offset..].chunks_mut(place.row as usize);
            for (row, line) in rows.zip(lines) {
                line[..row.len()].copy_from_slice(row);
            }
        };
        put(rgba);
        self.mips
            .for_each_level(rgba, size, levels, |_, _, rgba| put(rgba));
    }

    /// Copies the pushed tiles into the texture. Record it before the first pass that reads it.
    pub fn record(&mut self, device: &wgpu::Device, encoder: &mut wgpu::CommandEncoder) {
        if self.tiles.is_empty() {
            return;
        }
        let buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("animated tiles"),
            contents: &self.staged,
            usage: wgpu::BufferUsages::COPY_SRC,
        });
        for tile in self.tiles.drain(..) {
            for place in staged_levels(tile.size, self.texture.mip_level_count()) {
                encoder.copy_buffer_to_texture(
                    wgpu::TexelCopyBufferInfo {
                        buffer: &buffer,
                        layout: wgpu::TexelCopyBufferLayout {
                            offset: (tile.start + place.offset) as u64,
                            bytes_per_row: Some(place.row),
                            rows_per_image: Some(place.side),
                        },
                    },
                    wgpu::TexelCopyTextureInfo {
                        texture: &self.texture,
                        mip_level: place.level,
                        origin: wgpu::Origin3d {
                            x: tile.x >> place.level,
                            y: tile.y >> place.level,
                            z: 0,
                        },
                        aspect: wgpu::TextureAspect::All,
                    },
                    wgpu::Extent3d {
                        width: place.side,
                        height: place.side,
                        depth_or_array_layers: 1,
                    },
                );
            }
        }
        self.staged.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn noop_device() -> (wgpu::Device, wgpu::Queue) {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends: wgpu::Backends::NOOP,
            backend_options: wgpu::BackendOptions {
                noop: wgpu::NoopBackendOptions {
                    enable: true,
                    ..Default::default()
                },
                ..Default::default()
            },
            ..wgpu::InstanceDescriptor::new_without_display_handle()
        });
        let adapter = pollster::block_on(instance.request_adapter(&Default::default())).unwrap();
        pollster::block_on(adapter.request_device(&Default::default())).unwrap()
    }

    #[test]
    fn animated_tiles_go_up_in_one_buffer() {
        let (device, queue) = noop_device();
        let mut atlas = AtlasTexture::new(&device, &queue, &solid_image(64, [1, 2, 3, 255]), 4);
        let frame = |value: u8| vec![value; 16 * 16 * 4];
        let update = |atlas: &mut AtlasTexture, x: u32, rgba: &[u8]| {
            let (y, size) = (16, 16);
            atlas.push(&TileUpdate { x, y, size, rgba });
        };
        update(&mut atlas, 16, &frame(10));
        let one = atlas.staged.len();
        update(&mut atlas, 32, &frame(20));
        let two = atlas.staged.len();
        assert!(two > one);
        update(&mut atlas, 16, &frame(30));
        assert_eq!((atlas.staged.len(), atlas.tiles.len()), (two, 2));
        for (tile, value) in atlas.tiles.iter().zip([30, 20]) {
            let places: Vec<_> = staged_levels(16, 5).collect();
            assert_eq!(places.len(), 5);
            for place in places {
                let first = tile.start + place.offset;
                assert!(first.is_multiple_of(COPY_OFFSET_ALIGNMENT));
                for y in 0..place.side {
                    let row = &atlas.staged[first + (y * place.row) as usize..];
                    let texels = &row[..place.side as usize * 4];
                    assert!(texels.iter().all(|&v| v == value), "level {}", place.level);
                }
            }
        }
        let mut encoder = device.create_command_encoder(&Default::default());
        atlas.record(&device, &mut encoder);
        queue.submit([encoder.finish()]);
        assert!(atlas.staged.is_empty() && atlas.tiles.is_empty());
        update(&mut atlas, 64, &frame(40));
        assert!(atlas.tiles.is_empty(), "a tile outside the atlas");
    }

    #[test]
    fn a_new_mipmap_setting_keeps_the_texture() {
        let (device, queue) = noop_device();
        let mut atlas = AtlasTexture::new(&device, &queue, &solid_image(32, [5; 4]), 0);
        let texture = atlas.texture.clone();
        assert_eq!((atlas.levels(), texture.mip_level_count()), (0, 5));
        assert!(atlas.set_levels(4));
        assert!(!atlas.set_levels(4));
        assert!(atlas.texture == texture);
        let mut tiny = AtlasTexture::new(&device, &queue, &solid_image(2, [5; 4]), 4);
        assert_eq!(tiny.levels(), 1);
        assert!(!tiny.set_levels(3));
    }

    #[test]
    fn checker_atlas_is_consistent() {
        let atlas = checker_atlas();
        assert_eq!(
            atlas.image.rgba.len(),
            (atlas.image.width * atlas.image.height * 4) as usize
        );
        for name in render_tables().texture_names().iter().skip(1) {
            assert!(atlas.tiles.contains_key(name), "{name}");
        }
    }

    #[test]
    fn overlay_and_cutout_have_transparency() {
        assert_eq!(pixel("grass_side_overlay", 0, 8)[3], 0);
        assert_eq!(pixel("grass_side_overlay", 0, 0)[3], 255);
        assert_eq!(pixel("leaves_oak", CELL, 0)[3], 0);
        assert_eq!(pixel("stone", CELL, 0)[3], 255);
        assert_eq!(pixel("water_still", 0, 0)[3], 170);
    }

    #[test]
    fn checker_atlas_has_opaque_leaves() {
        let atlas = checker_atlas();
        assert!(atlas.tiles.contains_key("leaves_oak"));
        assert!(atlas.tiles.contains_key("leaves_oak_opaque"));
        for y in 0..TILE {
            for x in 0..TILE {
                assert_eq!(cell_pixel("leaves_oak_opaque", x, y)[3], 255);
            }
        }
        assert_eq!(cell_pixel("leaves_oak", CELL, 0)[3], 0);
    }

    fn solid_image(size: u32, rgba: [u8; 4]) -> Image {
        Image {
            width: size,
            height: size,
            rgba: rgba.repeat((size * size) as usize),
        }
    }

    #[test]
    fn tile_mips_match_the_atlas_chain() {
        let atlas = Image {
            width: 8,
            height: 8,
            rgba: (0..8 * 8 * 4).map(|i| (i * 37 % 251) as u8).collect(),
        };
        let mut tile = Vec::new();
        for y in 0..4 {
            for x in 0..4 {
                let i = ((y * 8 + x) * 4) as usize;
                tile.extend_from_slice(&atlas.rgba[i..i + 4]);
            }
        }
        let chain = mip_chain(&atlas, 3);
        let mut seen = Vec::new();
        TileMips::default().for_each_level(&tile, 4, 3, |level, size, rgba| {
            seen.push((level, size, rgba.to_vec()));
        });
        assert_eq!(seen.len(), 2);
        for (level, size, rgba) in seen {
            let expected = &chain[level as usize];
            for y in 0..size {
                for x in 0..size {
                    for c in 0..4 {
                        let got = rgba[((y * size + x) * 4 + c) as usize];
                        let want = expected.rgba[((y * expected.width + x) * 4 + c) as usize];
                        assert_eq!(got, want, "level {level} at {x},{y}");
                    }
                }
            }
        }
    }

    /// The rule the fast paths must match: weighted by alpha, or the plain mean when all is clear.
    fn reference(group: [[u8; 4]; 4]) -> [u8; 4] {
        let sum_a: u32 = group.iter().map(|p| u32::from(p[3])).sum();
        std::array::from_fn(|c| {
            if c == 3 {
                return ((sum_a + 2) / 4) as u8;
            }
            let sum = |weight: fn(&[u8; 4]) -> u32| -> u32 {
                group.iter().map(|p| u32::from(p[c]) * weight(p)).sum()
            };
            let value = (sum(|p| u32::from(p[3])) + sum_a / 2)
                .checked_div(sum_a)
                .unwrap_or((sum(|_| 1) + 2) / 4);
            value as u8
        })
    }

    #[test]
    fn averages_match_the_weighted_rule() {
        let mut seed = 0x1234_5678u32;
        let mut next = || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 24) as u8
        };
        for round in 0..4096 {
            let mut group: [[u8; 4]; 4] = std::array::from_fn(|_| std::array::from_fn(|_| next()));
            match round % 4 {
                0 => group.iter_mut().for_each(|p| p[3] = 255),
                1 => group.iter_mut().for_each(|p| p[3] = 0),
                2 => {
                    let alpha = next();
                    group.iter_mut().for_each(|p| p[3] = alpha);
                }
                _ => {}
            }
            assert_eq!(average(group), reference(group), "{group:?}");
        }
        assert_eq!(average([[255; 4]; 4]), [255; 4]);
    }

    #[test]
    fn large_pictures_downsample_the_same_in_parallel() {
        let (width, height) = (1024u32, 1030u32);
        let src = Image {
            width,
            height,
            rgba: (0..width * height * 4)
                .map(|i| (i.wrapping_mul(2_654_435_761) >> 24) as u8)
                .collect(),
        };
        let half = downsample(&src);
        assert_eq!((half.width, half.height), (512, 515));
        assert!(half.rgba.len() / 4 >= PARALLEL_TEXELS);
        let mut serial = vec![[0u8; 4]; 512 * 515];
        downsample_rows(
            src.rgba.as_chunks::<4>().0,
            (width as usize, height as usize),
            0,
            &mut serial,
        );
        assert_eq!(half.rgba, serial.as_flattened());
    }

    #[test]
    fn odd_and_thin_pictures_repeat_their_last_line() {
        let column = Image {
            width: 1,
            height: 3,
            rgba: vec![10, 0, 0, 255, 20, 0, 0, 255, 90, 0, 0, 255],
        };
        let half = downsample(&column);
        assert_eq!((half.width, half.height), (1, 1));
        assert_eq!(half.rgba, vec![15, 0, 0, 255]);
        let line = Image {
            width: 3,
            height: 1,
            rgba: column.rgba,
        };
        assert_eq!(downsample(&line).rgba, vec![15, 0, 0, 255]);
    }

    #[test]
    fn mip_chain_does_not_copy_the_picture() {
        let base = solid_image(8, [1, 2, 3, 255]);
        let chain = mip_chain(&base, 2);
        assert!(matches!(chain[0], Cow::Borrowed(_)));
        assert!(matches!(chain[1], Cow::Owned(_)));
    }

    #[test]
    fn mip_chain_halves_down_to_one_texel() {
        let base = solid_image(16, [9, 9, 9, 255]);
        let chain = mip_chain(&base, 4);
        let sizes: Vec<u32> = chain.iter().map(|i| i.width).collect();
        assert_eq!(sizes, vec![16, 8, 4, 2, 1]);
        assert_eq!(mip_chain(&base, 0).len(), 1);
        assert_eq!(mip_chain(&base, 8).len(), 5);
    }

    #[test]
    fn mip_average_of_four_opaque_texels() {
        let base = Image {
            width: 2,
            height: 2,
            rgba: vec![
                10, 0, 0, 255, 20, 0, 0, 255, //
                30, 0, 0, 255, 40, 0, 0, 255,
            ],
        };
        let chain = mip_chain(&base, 1);
        assert_eq!(chain.len(), 2);
        assert_eq!((chain[1].width, chain[1].height), (1, 1));
        assert_eq!(chain[1].rgba, vec![25, 0, 0, 255]);
    }

    #[test]
    fn mip_transparent_texels_do_not_darken_edges() {
        let base = Image {
            width: 2,
            height: 2,
            rgba: vec![
                255, 255, 255, 255, 0, 0, 0, 0, //
                255, 255, 255, 255, 255, 255, 255, 255,
            ],
        };
        let chain = mip_chain(&base, 1);
        assert_eq!(chain[1].rgba[3], 191);
        assert_eq!(chain[1].rgba[0], 255);
        assert_eq!(chain[1].rgba[1], 255);
        assert_eq!(chain[1].rgba[2], 255);
    }

    #[test]
    fn mip_fully_transparent_group_stays_transparent() {
        let base = solid_image(2, [7, 8, 9, 0]);
        let chain = mip_chain(&base, 1);
        assert_eq!(chain[1].rgba, vec![7, 8, 9, 0]);
    }
}
