//! The 1.21.x font: provider JSON files plus bitmaps, read at runtime from the
//! player's own game files. Nothing from the game is stored in this repository.
//!
//! The format is the public resource pack font format: `bitmap` providers
//! (a PNG cut into a grid of cells), `space` providers (fixed advances),
//! `reference` providers (another font file, with an optional filter) and
//! `unihex` providers (a zip of `.hex` files for the big Unicode fallback).
//! Providers are tried in order and the first one that has a character wins.

use std::collections::HashMap;
use std::io::Read;
use std::sync::Arc;

mod named;
pub use named::{NamedFonts, OBJECT};

/// Reads one file by its path inside the game files (`assets/minecraft/...`).
pub type ReadFn<'a> = dyn FnMut(&str) -> Option<Vec<u8>> + 'a;

const MAX_DEPTH: u32 = 8;
const MAX_PROVIDERS: usize = 512;
const MAX_HEX_BYTES: u64 = 64 * 1024 * 1024;
/// The largest font JSON file that is read. The game's own have a few KiB.
const MAX_JSON_BYTES: usize = 4 * 1024 * 1024;
/// The most bytes of font JSON files that loading one font may read out of the packs.
const MAX_FONT_JSON_BYTES: usize = 64 * 1024 * 1024;
/// How many files may fail while they are read before loading one font reads nothing more. A broken
/// file can cost as much as a whole one, and a pack may name it again and again.
const MAX_FAILED_READS: usize = 16;
/// The most font files one font may pull in through references.
const MAX_FONT_FILES: usize = 1024;
/// The most bytes the pictures and `.hex` files of all fonts together may take: the files as they are read,
/// what a `.hex` file unpacks and one byte a pixel, or four for a picture with colours. Enough for
/// fifteen white pictures of 4096 x 4096 or three coloured ones.
const MAX_FONT_BYTES: usize = 256 * 1024 * 1024;
/// A picture that another provider names again takes no memory, but its letters are measured again:
/// that counts as much as a byte for this many pixels.
const PIXELS_MEASURED: usize = 16;
/// Height of a line in GUI pixels, and where the baseline sits inside it.
pub const LINE_HEIGHT: f32 = 9.0;
pub const BASELINE: f32 = 7.0;
/// Glyphs of a `unihex` file are 16 rows tall and drawn at half size.
const HEX_ROWS: usize = 16;
const HEX_SCALE: f32 = 0.5;
/// The real client draws the box of a missing letter for a larger picture: 256 x 256 is drawn, 300 x 10
/// is not (`1.21.11-shots-fonts`, frame `chat_more`).
const MAX_GLYPH_SIDE: u32 = 256;
/// Texels with less alpha than a tenth are not drawn.
const FAINTEST: u8 = 26;
const MISSING_W: usize = 5;
const MISSING_H: usize = 8;

/// Options a provider `filter` is tested against: the normal font, not the
/// "force Unicode" one, and not the Japanese variant.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FilterOptions {
    pub uniform: bool,
    pub jp: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Filter {
    pub uniform: Option<bool>,
    pub jp: Option<bool>,
}

impl Filter {
    fn allows(&self, options: FilterOptions) -> bool {
        self.uniform.is_none_or(|v| v == options.uniform) && self.jp.is_none_or(|v| v == options.jp)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SizeOverride {
    pub from: u32,
    pub to: u32,
    pub left: u8,
    pub right: u8,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Provider {
    Bitmap {
        file: String,
        height: f32,
        ascent: f32,
        chars: Vec<Vec<char>>,
    },
    Space {
        advances: Vec<(char, f32)>,
    },
    Reference {
        id: String,
    },
    Unihex {
        hex_file: String,
        overrides: Vec<SizeOverride>,
    },
    /// A provider type this renderer does not draw (such as `ttf`).
    Unsupported(String),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub filter: Filter,
    pub provider: Provider,
}

fn first_char(value: &serde_json::Value) -> Option<char> {
    value.as_str()?.chars().next()
}

/// What loading one font may still read out of the packs.
pub struct PackReads {
    json_left: usize,
    failures_left: usize,
}

impl Default for PackReads {
    fn default() -> Self {
        Self {
            json_left: MAX_FONT_JSON_BYTES,
            failures_left: MAX_FAILED_READS,
        }
    }
}

impl PackReads {
    /// Runs `read` unless too many files have failed. A missing file is no failure.
    pub fn file<T>(&mut self, read: impl FnOnce() -> mako_assets::Result<T>) -> Option<T> {
        if self.failures_left == 0 {
            return None;
        }
        match read() {
            Ok(file) => Some(file),
            Err(mako_assets::Error::MissingFile(_)) => None,
            Err(error) => {
                self.failures_left -= 1;
                log::warn!("a font file cannot be read: {error}");
                None
            }
        }
    }

    /// The same font JSON file out of every pack, bottom to top.
    pub fn json(
        &mut self,
        read: impl FnOnce() -> mako_assets::Result<Vec<Vec<u8>>>,
    ) -> Vec<Vec<u8>> {
        if self.json_left == 0 {
            return Vec::new();
        }
        let layers = self.file(read).unwrap_or_default();
        let bytes = layers.iter().map(Vec::len).sum();
        self.json_left = self.json_left.saturating_sub(bytes);
        layers
    }
}

/// One font file out of the same file of several resource packs, given bottom to top. The real
/// client looks for a character in the top pack's providers first and keeps the ones below
/// (`1.21.11-pack-screen`, frame `words_pause`: a pack with two letters changes only those).
/// A file that is too large is left out.
pub fn merge_layers(layers: &[Vec<u8>]) -> Option<Vec<u8>> {
    let layers: Vec<&Vec<u8>> = layers
        .iter()
        .filter(|layer| layer.len() <= MAX_JSON_BYTES)
        .collect();
    if let [only] = layers[..] {
        return Some(only.clone());
    }
    let mut providers = Vec::new();
    for layer in layers.iter().rev() {
        let mut root = match serde_json::from_slice::<serde_json::Value>(layer) {
            Ok(root) => root,
            Err(error) => {
                log::warn!("a pack's font file is not used: {error}");
                continue;
            }
        };
        if let Some(list) = root.get_mut("providers").and_then(|v| v.as_array_mut()) {
            providers.append(list);
        }
    }
    if layers.is_empty() {
        return None;
    }
    serde_json::to_vec(&serde_json::json!({ "providers": providers })).ok()
}

/// Parses the `providers` array of one font JSON file. Entries that are
/// malformed are skipped, so one bad provider does not lose the whole font.
pub fn parse_font(json: &[u8]) -> Vec<Entry> {
    let Ok(root) = serde_json::from_slice::<serde_json::Value>(json) else {
        return Vec::new();
    };
    let Some(list) = root.get("providers").and_then(|v| v.as_array()) else {
        return Vec::new();
    };
    list.iter()
        .take(MAX_PROVIDERS)
        .filter_map(parse_provider)
        .collect()
}

fn parse_provider(value: &serde_json::Value) -> Option<Entry> {
    let kind = value.get("type")?.as_str()?;
    let filter = value
        .get("filter")
        .map(|f| Filter {
            uniform: f.get("uniform").and_then(|v| v.as_bool()),
            jp: f.get("jp").and_then(|v| v.as_bool()),
        })
        .unwrap_or_default();
    let provider = match kind {
        "bitmap" => {
            let file = value.get("file")?.as_str()?.to_string();
            let ascent = value.get("ascent")?.as_f64()? as f32;
            let height = value.get("height").and_then(|v| v.as_f64()).unwrap_or(8.0) as f32;
            let rows = value.get("chars")?.as_array()?;
            let chars = rows
                .iter()
                .map(|row| row.as_str().map(|s| s.chars().collect::<Vec<_>>()))
                .collect::<Option<Vec<_>>>()?;
            if height <= 0.0 || chars.is_empty() {
                return None;
            }
            Provider::Bitmap {
                file,
                height,
                ascent,
                chars,
            }
        }
        "space" => {
            let table = value.get("advances")?.as_object()?;
            let mut advances = Vec::new();
            for (key, advance) in table {
                if let (Some(c), Some(a)) = (key.chars().next(), advance.as_f64()) {
                    advances.push((c, a as f32));
                }
            }
            advances.sort_by_key(|(c, _)| *c);
            Provider::Space { advances }
        }
        "reference" => Provider::Reference {
            id: value.get("id")?.as_str()?.to_string(),
        },
        "unihex" => {
            let hex_file = value.get("hex_file")?.as_str()?.to_string();
            let mut overrides = Vec::new();
            if let Some(list) = value.get("size_overrides").and_then(|v| v.as_array()) {
                for item in list {
                    let (Some(from), Some(to)) = (
                        item.get("from").and_then(first_char),
                        item.get("to").and_then(first_char),
                    ) else {
                        continue;
                    };
                    let left = item.get("left").and_then(|v| v.as_u64()).unwrap_or(0);
                    let right = item.get("right").and_then(|v| v.as_u64()).unwrap_or(0);
                    overrides.push(SizeOverride {
                        from: from as u32,
                        to: to as u32,
                        left: left.min(31) as u8,
                        right: right.min(31) as u8,
                    });
                }
            }
            Provider::Unihex {
                hex_file,
                overrides,
            }
        }
        other => Provider::Unsupported(other.to_string()),
    };
    Some(Entry { filter, provider })
}

/// `minecraft:include/space` becomes `assets/minecraft/font/include/space.json`.
pub fn font_path(id: &str) -> String {
    let (namespace, path) = id.split_once(':').unwrap_or(("minecraft", id));
    format!("assets/{namespace}/font/{path}.json")
}

/// `minecraft:font/ascii.png` becomes `assets/minecraft/textures/font/ascii.png`.
pub fn texture_path(id: &str) -> String {
    let (namespace, path) = id.split_once(':').unwrap_or(("minecraft", id));
    format!("assets/{namespace}/textures/{path}")
}

/// `minecraft:font/unifont.zip` becomes `assets/minecraft/font/unifont.zip`.
pub fn file_path(id: &str) -> String {
    let (namespace, path) = id.split_once(':').unwrap_or(("minecraft", id));
    format!("assets/{namespace}/{path}")
}

/// Follows `reference` providers and drops the ones a filter excludes, in the
/// order a character is searched for.
pub fn flatten(
    id: &str,
    read: &mut ReadFn<'_>,
    options: FilterOptions,
    depth: u32,
    out: &mut Vec<Entry>,
) {
    let mut files_left = MAX_FONT_FILES;
    flatten_within(id, read, options, depth, &mut files_left, out);
}

fn flatten_within(
    id: &str,
    read: &mut ReadFn<'_>,
    options: FilterOptions,
    depth: u32,
    files_left: &mut usize,
    out: &mut Vec<Entry>,
) {
    if depth > MAX_DEPTH || out.len() > MAX_PROVIDERS || *files_left == 0 {
        return;
    }
    *files_left -= 1;
    let Some(bytes) = read(&font_path(id)) else {
        log::warn!("font file {id} is missing");
        return;
    };
    for entry in parse_font(&bytes) {
        if !entry.filter.allows(options) {
            continue;
        }
        match &entry.provider {
            Provider::Reference { id } => {
                flatten_within(id, read, options, depth + 1, files_left, out);
            }
            _ => out.push(entry),
        }
    }
}

/// The picture of one glyph, row by row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bitmap {
    pub w: u32,
    pub h: u32,
    pub pixels: Pixels,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Pixels {
    /// How solid each texel of a white picture is: it takes the colour of the text.
    Alpha(Vec<u8>),
    /// A picture with colours of its own, multiplied with the colour of the text.
    Rgba(Vec<u8>),
}

impl Pixels {
    /// Red, green, blue and alpha of a texel; clear outside.
    pub fn rgba(&self, at: usize) -> [u8; 4] {
        match self {
            Self::Alpha(alpha) => [255, 255, 255, alpha.get(at).copied().unwrap_or(0)],
            Self::Rgba(rgba) => rgba.as_chunks::<4>().0.get(at).copied().unwrap_or([0; 4]),
        }
    }

    /// Colours are kept only when a texel that shows has one.
    fn of(rgba: Vec<u8>) -> Self {
        let texels = rgba.as_chunks::<4>().0;
        let white = |texel: &[u8; 4]| texel[3] < FAINTEST || texel[..3] == [255; 3];
        if texels.iter().all(white) {
            Self::Alpha(texels.iter().map(|texel| texel[3]).collect())
        } else {
            Self::Rgba(rgba)
        }
    }

    fn alpha(&self, at: usize) -> u8 {
        match self {
            Self::Alpha(alpha) => alpha.get(at).copied().unwrap_or(0),
            Self::Rgba(rgba) => rgba.get(at * 4 + 3).copied().unwrap_or(0),
        }
    }

    /// A rectangle out of a picture `stride` texels wide, without what is too faint to be drawn.
    fn part(&self, stride: usize, [x, y, w, h]: [usize; 4]) -> Self {
        let cut = |from: &[u8], size: usize| {
            let mut out = Vec::with_capacity(w * h * size);
            for row in y..y + h {
                let at = (row * stride + x) * size;
                out.extend_from_slice(&from[at..at + w * size]);
            }
            for texel in out.chunks_exact_mut(size) {
                if texel[size - 1] < FAINTEST {
                    texel.fill(0);
                }
            }
            out
        };
        match self {
            Self::Alpha(alpha) => Self::Alpha(cut(alpha, 1)),
            Self::Rgba(rgba) => Self::of(cut(rgba, 4)),
        }
    }
}

/// One resolved character: how far the pen moves, and the ink to draw.
#[derive(Debug, Clone, PartialEq)]
pub struct GlyphInfo {
    pub advance: f32,
    /// How far to the right bold text draws it a second time, and how much wider it is then: half as
    /// far in the fine letters of a `.hex` file (`1.21.11-shots-fonts`, frame `chat_more`).
    pub bold: f32,
    pub ink: Option<Ink>,
    /// A sprite or a head: bold and italic text draws it like any other.
    pub object: bool,
}

/// How wide and high a sprite or a head in a text is, and how far above the letters it starts.
const OBJECT_SIDE: f32 = 8.0;
const OBJECT_TOP: f32 = -1.0;

#[derive(Debug, Clone, PartialEq)]
pub struct Ink {
    /// Size on screen in GUI pixels.
    pub width: f32,
    pub height: f32,
    /// Distance from the top of the line to the top of the ink.
    pub top: f32,
    pub bitmap: Bitmap,
}

#[derive(Debug)]
struct Sheet {
    w: u32,
    h: u32,
    pixels: Pixels,
}

/// The pictures and `.hex` files of a font. A pack may name the same one in hundreds of providers, so
/// each is read and kept once.
struct FontFiles {
    /// Of the bytes that may be read.
    left: usize,
    sheets: HashMap<String, Option<Arc<Sheet>>>,
    hexes: HashMap<String, Option<Arc<Hex>>>,
}

impl FontFiles {
    fn new(left: usize) -> Self {
        Self {
            left,
            sheets: HashMap::new(),
            hexes: HashMap::new(),
        }
    }

    fn sheet(&mut self, file: &str, read: &mut ReadFn<'_>) -> Option<Arc<Sheet>> {
        if let Some(known) = self.sheets.get(file) {
            let sheet = known.clone()?;
            let pixels = sheet.w as usize * sheet.h as usize;
            self.left = self.left.checked_sub(pixels / PIXELS_MEASURED)?;
            return Some(sheet);
        }
        let sheet = self.read_sheet(file, read).map(Arc::new);
        self.sheets.insert(file.to_string(), sheet.clone());
        sheet
    }

    fn read_sheet(&mut self, file: &str, read: &mut ReadFn<'_>) -> Option<Sheet> {
        let bytes = read_counted(read, &texture_path(file), &mut self.left);
        let size = bytes.as_deref().and_then(mako_assets::png_size);
        let (Some(bytes), Some((w, h))) = (bytes, size) else {
            log::warn!("font bitmap {file} cannot be read");
            return None;
        };
        let pixels = (w as usize).saturating_mul(h as usize);
        self.count(file, pixels)?;
        let Ok(image) = mako_assets::decode_png(&bytes) else {
            log::warn!("font bitmap {file} cannot be read");
            return None;
        };
        let (w, h) = (image.width, image.height);
        let texels = Pixels::of(image.rgba);
        if matches!(texels, Pixels::Rgba(_)) {
            self.count(file, pixels.saturating_mul(3))?;
        }
        Some(Sheet {
            w,
            h,
            pixels: texels,
        })
    }

    fn count(&mut self, file: &str, bytes: usize) -> Option<()> {
        let Some(left) = self.left.checked_sub(bytes) else {
            log::warn!("font bitmap {file} is left out, the font is too large");
            return None;
        };
        self.left = left;
        Some(())
    }

    fn hex(&mut self, file: &str, read: &mut ReadFn<'_>) -> Option<Arc<Hex>> {
        if let Some(known) = self.hexes.get(file) {
            return known.clone();
        }
        let hex = match read_counted(read, &file_path(file), &mut self.left) {
            Some(bytes) => Hex::from_zip(&bytes, &mut self.left),
            None => {
                log::warn!("unihex file {file} is not available");
                None
            }
        };
        let hex = hex.map(Arc::new);
        self.hexes.insert(file.to_string(), hex.clone());
        hex
    }
}

#[derive(Debug, Clone, Copy)]
struct Cell {
    sheet: u32,
    x: u32,
    y: u32,
    /// Opaque width in bitmap pixels, from the rightmost non-transparent column.
    width: u32,
    cell_h: u32,
    scale: f32,
    ascent: f32,
}

#[derive(Debug, Clone, Copy)]
enum Source {
    Space(f32),
    Cell(Cell),
    /// A picture that is too large.
    Missing,
}

/// Rightmost non-transparent column of a cell, plus one. 0 for an empty cell.
/// The faintest ones count: packs set the width of a picture with them.
fn measure_width(sheet: &Sheet, x: u32, y: u32, cw: u32, ch: u32) -> u32 {
    for col in (0..cw).rev() {
        for row in 0..ch {
            let at = ((y + row) * sheet.w + x + col) as usize;
            if sheet.pixels.alpha(at) != 0 {
                return col + 1;
            }
        }
    }
    0
}

/// Advance of a bitmap glyph: its measured width scaled to the font height,
/// plus one pixel of spacing.
pub fn bitmap_advance(width: u32, scale: f32) -> f32 {
    (0.5 + width as f32 * scale).floor() + 1.0
}

/// The glyphs of a `unihex` font, one bit per pixel.
#[derive(Debug)]
struct Hex {
    /// Rows from the top, each a whole number of bytes with the leftmost pixel in the highest bit.
    bits: Vec<u8>,
    /// Sorted by code point; the first file wins.
    index: Vec<HexPlace>,
}

#[derive(Debug, Clone, Copy)]
struct HexPlace {
    code_point: u32,
    /// Where the glyph starts in `bits`, in steps of 16 bytes, times 8, plus its bytes per row. 0 bytes: unreadable.
    place: u32,
}

/// Adds the pixels of one `.hex` glyph (8, 16, 24 or 32 wide, 16 rows) to `out`, one bit each,
/// and returns its bytes per row.
fn pack_hex_glyph(digits: &[u8], out: &mut Vec<u8>) -> Option<usize> {
    if !matches!(digits.len(), 32 | 64 | 96 | 128) {
        return None;
    }
    let start = out.len();
    for pair in digits.as_chunks::<2>().0 {
        let digit = |at: usize| (pair[at] as char).to_digit(16);
        let (Some(high), Some(low)) = (digit(0), digit(1)) else {
            out.truncate(start);
            return None;
        };
        out.push(((high << 4) | low) as u8);
    }
    Some(digits.len() / 2 / HEX_ROWS)
}

impl Hex {
    /// Takes what it reads off `font_left`, also when it ends in an error or holds no glyph:
    /// a pack may name the same file hundreds of times.
    fn from_zip(bytes: &[u8], font_left: &mut usize) -> Option<Self> {
        let most = MAX_HEX_BYTES.min(*font_left as u64);
        let mut archive = zip::ZipArchive::new(std::io::Cursor::new(bytes)).ok()?;
        let mut names: Vec<String> = archive
            .file_names()
            .filter_map(|name| name.ok().map(|name| name.into_owned()))
            .filter(|name| name.ends_with(".hex"))
            .collect();
        names.sort();
        let mut hex = Self {
            bits: Vec::new(),
            index: Vec::new(),
        };
        let mut left = most;
        let mut text = Vec::new();
        for name in names {
            let Ok(file) = archive.by_name(&name) else {
                continue;
            };
            text.clear();
            let whole = file.take(left).read_to_end(&mut text);
            left -= text.len() as u64;
            *font_left -= text.len();
            whole.ok()?;
            hex.add_text(&text);
        }
        // The sort is stable, so the first file's line stays first.
        hex.index.sort_by_key(|glyph| glyph.code_point);
        hex.index.dedup_by_key(|glyph| glyph.code_point);
        hex.index.shrink_to_fit();
        hex.bits.shrink_to_fit();
        let read = (most - left) as usize;
        *font_left = font_left.saturating_sub(hex.memory().saturating_sub(read));
        Some(hex)
    }

    fn memory(&self) -> usize {
        self.bits.len() + size_of_val(self.index.as_slice())
    }

    fn add_text(&mut self, text: &[u8]) {
        for line in text.split(|&b| b == b'\n') {
            let line = line.strip_suffix(b"\r").unwrap_or(line);
            if let Some(colon) = line.iter().position(|&b| b == b':')
                && let Some(code_point) = std::str::from_utf8(&line[..colon])
                    .ok()
                    .and_then(|s| u32::from_str_radix(s, 16).ok())
                && line.len() - colon - 1 <= 128
            {
                let start = (self.bits.len() / HEX_ROWS) as u32;
                let columns = pack_hex_glyph(&line[colon + 1..], &mut self.bits).unwrap_or(0);
                self.index.push(HexPlace {
                    code_point,
                    place: (start << 3) | columns as u32,
                });
            }
        }
    }

    /// Bytes of one row, the row data and the first and last column drawn.
    fn columns(&self, c: char, overrides: &[SizeOverride]) -> Option<(usize, &[u8], usize, usize)> {
        let cp = c as u32;
        let at = self
            .index
            .binary_search_by_key(&cp, |glyph| glyph.code_point)
            .ok()?;
        let place = self.index[at].place;
        let (start, columns) = ((place >> 3) as usize * HEX_ROWS, (place & 7) as usize);
        if columns == 0 {
            return None;
        }
        let bits = &self.bits[start..start + columns * HEX_ROWS];
        let width = columns * 8;
        let mut left = width;
        let mut right = 0;
        for row in 0..HEX_ROWS {
            for col in 0..width {
                if inked(bits, columns, row, col) {
                    left = left.min(col);
                    right = right.max(col);
                }
            }
        }
        if left > right {
            left = 0;
            right = width - 1;
        }
        if let Some(o) = overrides.iter().find(|o| (o.from..=o.to).contains(&cp)) {
            left = (o.left as usize).min(width - 1);
            right = (o.right as usize).clamp(left, width - 1);
        }
        Some((columns, bits, left, right))
    }

    fn glyph(&self, c: char, overrides: &[SizeOverride]) -> Option<GlyphInfo> {
        let (stride, bits, left, right) = self.columns(c, overrides)?;
        let columns = right - left + 1;
        let mut alpha = vec![0u8; columns * HEX_ROWS];
        for row in 0..HEX_ROWS {
            for col in 0..columns {
                if inked(bits, stride, row, left + col) {
                    alpha[row * columns + col] = 255;
                }
            }
        }
        Some(GlyphInfo {
            advance: hex_advance(columns),
            bold: HEX_SCALE,
            ink: Some(Ink {
                width: columns as f32 * HEX_SCALE,
                height: HEX_ROWS as f32 * HEX_SCALE,
                top: 0.0,
                bitmap: Bitmap {
                    w: columns as u32,
                    h: HEX_ROWS as u32,
                    pixels: Pixels::Alpha(alpha),
                },
            }),
            object: false,
        })
    }
}

fn inked(bits: &[u8], stride: usize, row: usize, col: usize) -> bool {
    bits[row * stride + col / 8] & (0x80 >> (col % 8)) != 0
}

fn hex_advance(columns: usize) -> f32 {
    (columns as f32 * HEX_SCALE).floor() + 1.0
}

enum Layer {
    Map(HashMap<char, Source>),
    Hex(Arc<Hex>, Vec<SizeOverride>),
}

#[derive(Default)]
pub struct McFont {
    sheets: Vec<Arc<Sheet>>,
    layers: Vec<Layer>,
    same_width: HashMap<i32, Vec<char>>,
    chars: Vec<char>,
    /// Has the letters this one lacks, because they are in files that are not read here (`ttf`).
    rest: Option<Arc<McFont>>,
    /// Stands for every character.
    object: Option<GlyphInfo>,
}

impl std::fmt::Debug for McFont {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("McFont")
            .field("layers", &self.layers.len())
            .field("chars", &self.chars.len())
            .finish()
    }
}

impl McFont {
    /// Loads `minecraft:default` from the game files. `None` when no provider
    /// could be read at all, so the caller keeps its stand-in font.
    pub fn load(read: &mut ReadFn<'_>) -> Option<Self> {
        Self::load_font("minecraft:default", read, FilterOptions::default())
    }

    pub fn load_font(id: &str, read: &mut ReadFn<'_>, options: FilterOptions) -> Option<Self> {
        let mut entries = Vec::new();
        flatten(id, read, options, 0, &mut entries);
        Self::from_entries(&entries, read)
    }

    pub fn from_entries(entries: &[Entry], read: &mut ReadFn<'_>) -> Option<Self> {
        Self::from_files(entries, read, &mut FontFiles::new(MAX_FONT_BYTES))
    }

    fn from_files(entries: &[Entry], read: &mut ReadFn<'_>, files: &mut FontFiles) -> Option<Self> {
        let mut sheets: Vec<Arc<Sheet>> = Vec::new();
        let mut layers: Vec<Layer> = Vec::new();
        let mut loaded = false;
        for entry in entries {
            match &entry.provider {
                Provider::Space { advances } => {
                    let map = map_layer(&mut layers);
                    for (c, a) in advances {
                        map.entry(*c).or_insert(Source::Space(*a));
                    }
                    loaded = true;
                }
                Provider::Bitmap {
                    file,
                    height,
                    ascent,
                    chars,
                } => {
                    let Some(image) = files.sheet(file, read) else {
                        continue;
                    };
                    let sheet = sheets.len() as u32;
                    let (w, h) = (image.w, image.h);
                    let cols = chars.first().map_or(0, Vec::len) as u32;
                    let rows = chars.len() as u32;
                    if cols == 0 || w % cols != 0 || h % rows != 0 {
                        log::warn!("font bitmap {file} does not fit its chars grid");
                        continue;
                    }
                    let (cw, ch) = (w / cols, h / rows);
                    let scale = height / ch as f32;
                    let map = map_layer(&mut layers);
                    for (r, row) in chars.iter().enumerate() {
                        for (cidx, &c) in row.iter().enumerate().take(cols as usize) {
                            if c == '\0' {
                                continue;
                            }
                            let (x, y) = (cidx as u32 * cw, r as u32 * ch);
                            let width = measure_width(&image, x, y, cw, ch);
                            map.entry(c).or_insert(
                                if width > 0 && width.max(ch) > MAX_GLYPH_SIDE {
                                    Source::Missing
                                } else {
                                    Source::Cell(Cell {
                                        sheet,
                                        x,
                                        y,
                                        width,
                                        cell_h: ch,
                                        scale,
                                        ascent: *ascent,
                                    })
                                },
                            );
                        }
                    }
                    sheets.push(image);
                    loaded = true;
                }
                Provider::Unihex {
                    hex_file,
                    overrides,
                } => {
                    let Some(hex) = files.hex(hex_file, read) else {
                        continue;
                    };
                    layers.push(Layer::Hex(hex, overrides.clone()));
                    loaded = true;
                }
                Provider::Reference { .. } => {}
                Provider::Unsupported(kind) => {
                    log::info!("font provider type {kind} is not drawn");
                }
            }
        }
        if !loaded {
            return None;
        }
        let mut font = Self {
            sheets,
            layers,
            ..Self::default()
        };
        font.index_chars();
        Some(font)
    }

    fn index_chars(&mut self) {
        let mut chars = Vec::new();
        let mut buckets: HashMap<i32, Vec<char>> = HashMap::new();
        for layer in &self.layers {
            let Layer::Map(map) = layer else { continue };
            for (&c, source) in map {
                let colored = matches!(source, Source::Cell(cell)
                    if matches!(self.sheets[cell.sheet as usize].pixels, Pixels::Rgba(_)));
                if !colored {
                    chars.push(c);
                }
                if let Source::Cell(cell) = source
                    && cell.width > 0
                {
                    let advance = bitmap_advance(cell.width, cell.scale) as i32;
                    buckets.entry(advance).or_default().push(c);
                }
            }
        }
        chars.sort_unstable();
        chars.dedup();
        for list in buckets.values_mut() {
            list.sort_unstable();
            list.dedup();
        }
        self.chars = chars;
        self.same_width = buckets;
    }

    /// Characters the bitmap and space providers define, sorted, without those of coloured pictures:
    /// a pack may have hundreds of large ones that no text shows.
    pub fn chars(&self) -> &[char] {
        &self.chars
    }

    /// Characters whose advance is `advance` pixels, for obfuscated text.
    pub fn same_width(&self, advance: f32) -> &[char] {
        self.same_width
            .get(&(advance as i32))
            .map_or(&[], Vec::as_slice)
    }

    /// A sprite or a head of a text, whatever the size of its picture; without one, the room for it.
    pub fn object(image: Option<&mako_assets::Image>) -> Self {
        let ink = image.map(|image| {
            let [w, h] = [image.width, image.height];
            let pixels = Pixels::of(image.rgba.clone());
            Ink {
                width: OBJECT_SIDE,
                height: OBJECT_SIDE,
                top: OBJECT_TOP,
                bitmap: Bitmap {
                    w,
                    h,
                    pixels: pixels.part(w as usize, [0, 0, w as usize, h as usize]),
                },
            }
        });
        Self {
            object: Some(GlyphInfo {
                advance: OBJECT_SIDE,
                bold: 1.0,
                ink,
                object: true,
            }),
            ..Self::default()
        }
    }

    /// The first provider that has `c`, in provider order.
    pub fn glyph(&self, c: char) -> Option<GlyphInfo> {
        if self.object.is_some() {
            return self.object.clone();
        }
        for layer in &self.layers {
            match layer {
                Layer::Map(map) => {
                    if let Some(source) = map.get(&c) {
                        return Some(self.resolve(*source));
                    }
                }
                Layer::Hex(hex, overrides) => {
                    if let Some(glyph) = hex.glyph(c, overrides) {
                        return Some(glyph);
                    }
                }
            }
        }
        self.rest.as_ref()?.glyph(c)
    }

    /// The advance of `c` and how much wider it is when bold, without building its picture.
    pub fn measure(&self, c: char) -> Option<(f32, f32)> {
        let own = self.layers.iter().find_map(|layer| match layer {
            Layer::Map(map) => map.get(&c).map(|source| match *source {
                Source::Space(advance) => (advance, 1.0),
                Source::Cell(cell) => (bitmap_advance(cell.width, cell.scale), 1.0),
                Source::Missing => (MISSING_W as f32 + 1.0, 1.0),
            }),
            Layer::Hex(hex, overrides) => hex
                .columns(c, overrides)
                .map(|(_, _, left, right)| (hex_advance(right - left + 1), HEX_SCALE)),
        });
        own.or_else(|| self.rest.as_ref()?.measure(c))
    }

    fn resolve(&self, source: Source) -> GlyphInfo {
        match source {
            Source::Space(advance) => GlyphInfo {
                advance,
                bold: 1.0,
                ink: None,
                object: false,
            },
            Source::Missing => Self::missing(),
            Source::Cell(cell) => {
                let advance = bitmap_advance(cell.width, cell.scale);
                if cell.width == 0 {
                    return GlyphInfo {
                        advance,
                        bold: 1.0,
                        ink: None,
                        object: false,
                    };
                }
                let sheet = &self.sheets[cell.sheet as usize];
                let place = [cell.x, cell.y, cell.width, cell.cell_h].map(|side| side as usize);
                GlyphInfo {
                    advance,
                    bold: 1.0,
                    ink: Some(Ink {
                        width: cell.width as f32 * cell.scale,
                        height: cell.cell_h as f32 * cell.scale,
                        top: BASELINE - cell.ascent,
                        bitmap: Bitmap {
                            w: cell.width,
                            h: cell.cell_h,
                            pixels: sheet.pixels.part(sheet.w as usize, place),
                        },
                    }),
                    object: false,
                }
            }
        }
    }

    /// The box drawn for a character no provider has.
    pub fn missing() -> GlyphInfo {
        let mut alpha = vec![0u8; MISSING_W * MISSING_H];
        for y in 0..MISSING_H {
            for x in 0..MISSING_W {
                if y == 0 || y == MISSING_H - 1 || x == 0 || x == MISSING_W - 1 {
                    alpha[y * MISSING_W + x] = 255;
                }
            }
        }
        GlyphInfo {
            advance: MISSING_W as f32 + 1.0,
            bold: 1.0,
            ink: Some(Ink {
                width: MISSING_W as f32,
                height: MISSING_H as f32,
                top: 0.0,
                bitmap: Bitmap {
                    w: MISSING_W as u32,
                    h: MISSING_H as u32,
                    pixels: Pixels::Alpha(alpha),
                },
            }),
            object: false,
        }
    }
}

/// Reads a file and takes its size off `font_left`, whatever it turns out to hold. Nothing is read
/// any more once nothing is left.
fn read_counted(read: &mut ReadFn<'_>, path: &str, font_left: &mut usize) -> Option<Vec<u8>> {
    if *font_left == 0 {
        return None;
    }
    let bytes = read(path)?;
    *font_left = font_left.saturating_sub(bytes.len());
    Some(bytes)
}

fn map_layer(layers: &mut Vec<Layer>) -> &mut HashMap<char, Source> {
    if !matches!(layers.last(), Some(Layer::Map(_))) {
        layers.push(Layer::Map(HashMap::new()));
    }
    match layers.last_mut() {
        Some(Layer::Map(map)) => map,
        _ => unreachable!("a map layer was just pushed"),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use mako_assets::{Image, encode_png};
    use std::io::Write;

    /// A PNG made here: `cols` by `rows` cells of 4x4 pixels. Cell `i`
    /// (row-major) has its leftmost `widths[i]` columns filled.
    fn sheet(cols: u32, rows: u32, widths: &[u32]) -> Vec<u8> {
        let (w, h) = (cols * 4, rows * 4);
        let mut rgba = vec![0u8; (w * h * 4) as usize];
        for (i, &fill) in widths.iter().enumerate() {
            let (cx, cy) = (i as u32 % cols * 4, i as u32 / cols * 4);
            for y in 0..4 {
                for x in 0..fill {
                    let at = (((cy + y) * w + cx + x) * 4) as usize;
                    rgba[at..at + 4].copy_from_slice(&[255, 255, 255, 255]);
                }
            }
        }
        encode_png(&Image {
            width: w,
            height: h,
            rgba,
        })
        .unwrap()
    }

    fn files(list: &[(&str, Vec<u8>)]) -> impl FnMut(&str) -> Option<Vec<u8>> + use<> {
        let map: HashMap<String, Vec<u8>> = list
            .iter()
            .map(|(k, v)| (k.to_string(), v.clone()))
            .collect();
        move |path| map.get(path).cloned()
    }

    const DEFAULT: &str = r#"{"providers":[
        {"type":"reference","id":"test:include/space"},
        {"type":"reference","id":"test:include/main","filter":{"uniform":false}},
        {"type":"reference","id":"test:include/forced","filter":{"uniform":true}},
        {"type":"reference","id":"test:include/hex"}
    ]}"#;
    const SPACE: &str = r#"{"providers":[{"type":"space","advances":{" ":4,"|":0}}]}"#;
    const MAIN: &str = r#"{"providers":[
        {"type":"bitmap","file":"test:font/a.png","ascent":3,"height":4,"chars":["ab","c\u0000"]},
        {"type":"bitmap","file":"test:font/b.png","ascent":2,"height":8,"chars":["bd"]}
    ]}"#;
    const FORCED: &str = r#"{"providers":[{"type":"space","advances":{"z":99}}]}"#;
    const HEXJSON: &str = r#"{"providers":[
        {"type":"unihex","hex_file":"test:font/u.zip","size_overrides":[{"from":"x","to":"x","left":2,"right":5}]}
    ]}"#;

    fn hex_zip(text: &str) -> Vec<u8> {
        let mut out = Vec::new();
        {
            let mut zip = zip::ZipWriter::new(std::io::Cursor::new(&mut out));
            zip.start_file("a.hex", zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(text.as_bytes()).unwrap();
            zip.finish().unwrap();
        }
        out
    }

    fn game_files(extra_forced: bool) -> Vec<(&'static str, Vec<u8>)> {
        let hex = "0041:00000000000000000000000000000000\n\
                   0078:FFFF0000FFFF0000FFFF0000FFFF0000FFFF0000FFFF0000FFFF0000FFFF0000\n\
                   0079:0010001000100010001000100010001000100010001000100010001000100010\n\
                   01F384:0000000001000380010007C013900FE027C81FF04FE43FF81FF0210801000000\n";
        let mut list = vec![
            ("assets/test/font/default.json", DEFAULT.as_bytes().to_vec()),
            (
                "assets/test/font/include/space.json",
                SPACE.as_bytes().to_vec(),
            ),
            (
                "assets/test/font/include/main.json",
                MAIN.as_bytes().to_vec(),
            ),
            (
                "assets/test/font/include/hex.json",
                HEXJSON.as_bytes().to_vec(),
            ),
            (
                "assets/test/textures/font/a.png",
                sheet(2, 2, &[2, 4, 0, 0]),
            ),
            ("assets/test/textures/font/b.png", sheet(2, 1, &[1, 3])),
            ("assets/test/font/u.zip", hex_zip(hex)),
        ];
        if extra_forced {
            list.push((
                "assets/test/font/include/forced.json",
                FORCED.as_bytes().to_vec(),
            ));
        }
        list
    }

    fn fixture() -> McFont {
        let mut read = files(&game_files(true));
        McFont::load_font("test:default", &mut read, FilterOptions::default()).unwrap()
    }

    #[test]
    fn parses_every_provider_type() {
        let entries = parse_font(
            br#"{"providers":[
            {"type":"bitmap","file":"a:b.png","ascent":7,"chars":["ab"]},
            {"type":"space","advances":{" ":4}},
            {"type":"reference","id":"a:c","filter":{"uniform":false}},
            {"type":"unihex","hex_file":"a:u.zip"},
            {"type":"ttf","file":"a:x.ttf"},
            {"type":"bitmap"}
        ]}"#,
        );
        assert_eq!(entries.len(), 5, "the malformed bitmap is skipped");
        assert_eq!(
            entries[0].provider,
            Provider::Bitmap {
                file: "a:b.png".into(),
                height: 8.0,
                ascent: 7.0,
                chars: vec![vec!['a', 'b']]
            }
        );
        assert_eq!(
            entries[1].provider,
            Provider::Space {
                advances: vec![(' ', 4.0)]
            }
        );
        assert_eq!(entries[2].filter.uniform, Some(false));
        assert!(matches!(entries[4].provider, Provider::Unsupported(_)));
        assert!(parse_font(b"not json").is_empty());
    }

    #[test]
    fn paths_follow_the_pack_layout() {
        assert_eq!(
            font_path("minecraft:include/space"),
            "assets/minecraft/font/include/space.json"
        );
        assert_eq!(
            texture_path("minecraft:font/ascii.png"),
            "assets/minecraft/textures/font/ascii.png"
        );
        assert_eq!(
            file_path("minecraft:font/unifont.zip"),
            "assets/minecraft/font/unifont.zip"
        );
        assert_eq!(font_path("default"), "assets/minecraft/font/default.json");
    }

    #[test]
    fn width_is_the_rightmost_opaque_column() {
        let font = fixture();
        let a = font.glyph('a').unwrap();
        // 2 opaque columns at scale 1 (height 4 over 4 rows) plus one spacing pixel.
        assert_eq!(a.advance, 3.0);
        let ink = a.ink.unwrap();
        assert_eq!((ink.bitmap.w, ink.bitmap.h), (2, 4));
        assert_eq!(ink.top, BASELINE - 3.0);
        let c = font.glyph('c').unwrap();
        assert_eq!(c.advance, 1.0, "an empty cell is one pixel wide");
        assert!(c.ink.is_none());
    }

    #[test]
    fn bitmap_height_scales_the_glyph() {
        let font = fixture();
        // b.png has 4 px cells drawn 8 tall: scale 2, and 'd' is 3 opaque columns.
        let d = font.glyph('d').unwrap();
        assert_eq!(d.advance, 7.0);
        let ink = d.ink.unwrap();
        assert_eq!((ink.width, ink.height), (6.0, 8.0));
        assert_eq!(ink.top, BASELINE - 2.0);
    }

    #[test]
    fn first_provider_wins_and_space_comes_first() {
        let font = fixture();
        // 'b' is in a.png (4 wide) before b.png (1 wide).
        assert_eq!(font.glyph('b').unwrap().advance, 5.0);
        assert_eq!(font.glyph(' ').unwrap().advance, 4.0);
        assert_eq!(font.glyph('|').unwrap().advance, 0.0);
    }

    #[test]
    fn filters_pick_the_normal_font() {
        let font = fixture();
        assert!(
            font.glyph('z').is_none(),
            "uniform-only provider is skipped"
        );
        let mut read = files(&game_files(true));
        let forced = McFont::load_font(
            "test:default",
            &mut read,
            FilterOptions {
                uniform: true,
                jp: false,
            },
        )
        .unwrap();
        assert_eq!(forced.glyph('z').unwrap().advance, 99.0);
        assert!(
            forced.glyph('a').is_none(),
            "the main provider needs uniform=false"
        );
    }

    #[test]
    fn unihex_is_the_last_fallback_with_overrides() {
        let font = fixture();
        // 'y' is one column in a 16 wide glyph, drawn at half size.
        let y = font.glyph('y').unwrap();
        let ink = y.ink.unwrap();
        assert_eq!(ink.bitmap.w, 1);
        assert_eq!((ink.width, ink.height), (0.5, 8.0));
        assert_eq!(y.advance, 1.0);
        // 'x' has size overrides: columns 2..=5 are kept.
        let x = font.glyph('x').unwrap();
        assert_eq!(x.ink.unwrap().bitmap.w, 4);
        assert_eq!(x.advance, 3.0);
        assert_eq!(font.measure('x'), Some((3.0, 0.5)));
        assert_eq!(font.measure('a'), Some((3.0, 1.0)));
        assert_eq!(font.measure('\u{4e2d}'), None);
        assert!(font.measure('\u{1f384}').is_some());
        assert!(
            font.glyph('\u{1f384}')
                .is_some_and(|glyph| glyph.ink.is_some())
        );
        // An empty hex glyph keeps its whole width.
        assert!(font.glyph('A').unwrap().advance > 1.0);
        assert_eq!(font.glyph('a').unwrap().advance, 3.0);
        assert!(font.glyph('\u{4e2d}').is_none());
    }

    #[test]
    fn missing_hex_file_leaves_the_bitmaps() {
        let mut list = game_files(false);
        list.retain(|(path, _)| !path.ends_with("u.zip"));
        let mut read = files(&list);
        let font = McFont::load_font("test:default", &mut read, FilterOptions::default()).unwrap();
        assert!(font.glyph('y').is_none());
        assert_eq!(font.glyph('a').unwrap().advance, 3.0);
    }

    #[test]
    fn hex_rows_decode_in_bit_order() {
        let mut bits = Vec::new();
        let columns = pack_hex_glyph(b"80000000000000000000000000000001", &mut bits);
        assert_eq!(columns, Some(1));
        assert_eq!(bits.len(), 16);
        assert_eq!(bits[0], 0x80);
        assert_eq!(bits[15], 0x01);
        assert!(pack_hex_glyph(b"12", &mut bits).is_none());
        assert!(pack_hex_glyph(&[b'g'; 32], &mut bits).is_none());
        assert_eq!(bits.len(), 16, "a bad line leaves nothing behind");
    }

    fn unihex(file: &str) -> Provider {
        Provider::Unihex {
            hex_file: file.into(),
            overrides: Vec::new(),
        }
    }

    /// Whether the `A` behind `fillers` files `filler` still fits into a font of 3000 bytes.
    fn found_behind(filler: &[u8], fillers: usize) -> bool {
        found_behind_provider(&unihex("filler"), filler, fillers)
    }

    fn found_behind_provider(provider: &Provider, filler: &[u8], fillers: usize) -> bool {
        let entry = |provider: Provider| Entry {
            provider,
            filter: Filter::default(),
        };
        let mut provider = provider.clone();
        let fillers = (0..fillers).map(|index| {
            let (Provider::Bitmap { file, .. } | Provider::Unihex { hex_file: file, .. }) =
                &mut provider
            else {
                unreachable!("a filler is a file");
            };
            *file = format!("filler{index}");
            entry(provider.clone())
        });
        let mut entries: Vec<Entry> = fillers.collect();
        entries.push(entry(unihex("letter")));
        let letter = hex_zip(&format!("0041:{}", "FF".repeat(16)));
        let mut read = |path: &str| {
            Some(if path.contains("filler") {
                filler.to_vec()
            } else {
                letter.clone()
            })
        };
        McFont::from_files(&entries, &mut read, &mut FontFiles::new(3000))
            .is_some_and(|font| font.glyph('A').is_some())
    }

    #[test]
    fn hex_text_without_glyphs_counts_towards_the_size_of_a_font() {
        let blank = hex_zip(&"\n".repeat(1000));
        assert!(found_behind(&blank, 2));
        assert!(!found_behind(&blank, 3));
        let same = hex_zip(&"0:\n".repeat(333));
        assert!(found_behind(&same, 2));
        assert!(!found_behind(&same, 4));
    }

    #[test]
    fn hex_files_that_break_off_count_towards_the_size_of_a_font() {
        let mut broken = hex_zip(&"\n".repeat(1000));
        // The checksum in the directory at the end, 16 bytes behind its signature.
        let at = broken.windows(4).rposition(|w| w == b"PK\x01\x02").unwrap() + 16;
        broken[at] ^= 0xFF;
        assert!(found_behind(&broken, 2));
        assert!(!found_behind(&broken, 3));
    }

    #[test]
    fn files_that_are_no_font_count_towards_the_size_of_a_font() {
        let no_zip = vec![b'x'; 1000];
        assert!(found_behind(&no_zip, 2));
        assert!(!found_behind(&no_zip, 3));
        let picture = Provider::Bitmap {
            file: "filler".into(),
            height: 8.0,
            ascent: 7.0,
            chars: vec![vec!['x'; 5]],
        };
        assert!(found_behind_provider(&picture, &no_zip, 2));
        assert!(!found_behind_provider(&picture, &no_zip, 3));
        // 32 pixels do not fit into five columns, and the third one is too large for what is left.
        let off_grid = sheet(8, 8, &[]);
        assert!(found_behind_provider(&picture, &off_grid, 2));
        assert!(!found_behind_provider(&picture, &off_grid, 60));
    }

    #[test]
    fn hex_glyphs_of_every_width_are_found_after_packing() {
        let line = |code: u32, digits: &str| format!("{code:04X}:{}\r\n", digits.repeat(16));
        let text = line(0x30, "0180")
            + &line(0x20, "3C")
            + "0025:zz\n"
            + &line(0x40, "00000001")
            + &line(0x35, "800000")
            + &line(0x20, "FF");
        let font = McFont {
            sheets: Vec::new(),
            layers: vec![Layer::Hex(
                Arc::new(Hex::from_zip(&hex_zip(text.trim_end()), &mut { usize::MAX }).unwrap()),
                Vec::new(),
            )],
            ..McFont::default()
        };
        let width = |c: char| font.glyph(c).map(|glyph| glyph.ink.unwrap().bitmap.w);
        assert_eq!(width(' '), Some(4), "the first line of a character wins");
        assert_eq!(width('0'), Some(2));
        assert_eq!(width('5'), Some(1));
        assert_eq!(width('@'), Some(1));
        assert_eq!(width('%'), None, "a line that is no glyph");
        let ink = font.glyph('0').unwrap().ink.unwrap();
        assert_eq!(ink.bitmap.pixels, Pixels::Alpha(vec![255; 2 * HEX_ROWS]));
    }

    #[test]
    fn same_width_lists_support_obfuscation() {
        let font = fixture();
        assert_eq!(font.same_width(5.0), &['b']);
        assert_eq!(font.same_width(3.0), &['a']);
        assert!(font.same_width(40.0).is_empty());
        assert!(font.chars().contains(&'d'));
    }

    /// A font of one row: a letter for each `w` by `h` cell of the picture.
    fn picture_font(
        chars: &str,
        (w, h): (u32, u32),
        texel: impl Fn(u32, u32) -> [u8; 4],
    ) -> McFont {
        let width = w * chars.chars().count() as u32;
        let texels = (0..width * h).flat_map(|at| texel(at % width, at / width));
        let png = encode_png(&Image {
            width,
            height: h,
            rgba: texels.collect(),
        })
        .unwrap();
        let entry = Entry {
            filter: Filter::default(),
            provider: Provider::Bitmap {
                file: "p.png".into(),
                height: 8.0,
                ascent: 7.0,
                chars: vec![chars.chars().collect()],
            },
        };
        McFont::from_entries(&[entry], &mut |_| Some(png.clone())).unwrap()
    }

    #[test]
    fn a_picture_keeps_its_colours_and_loses_what_is_too_faint() {
        // One cell with colours, one white.
        let font = picture_font("cw", (4, 2), |x, y| match (x, y) {
            (4.., _) => [255; 4],
            (3, _) => [9, 9, 9, 25],
            (_, 0) => [10, 20, 30, 255],
            _ => [40, 50, 60, 26],
        });
        let glyph = font.glyph('c').unwrap();
        assert_eq!(glyph.advance, 17.0, "faint texels still make it wide");
        let bitmap = glyph.ink.unwrap().bitmap;
        assert!(matches!(bitmap.pixels, Pixels::Rgba(_)));
        let texels = [0, 3, 4, 8].map(|at| bitmap.pixels.rgba(at));
        assert_eq!(
            texels,
            [[10, 20, 30, 255], [0; 4], [40, 50, 60, 26], [0; 4]]
        );
        let white = font.glyph('w').unwrap().ink.unwrap().bitmap;
        assert_eq!(white.pixels, Pixels::Alpha(vec![255; 8]));
        assert!(
            font.chars().is_empty(),
            "coloured sheets wait until they are used"
        );
    }

    #[test]
    fn pictures_larger_than_the_real_client_draws_are_boxes() {
        let red = |_, _| [255, 0, 0, 255];
        let drawn = picture_font("a", (256, 256), red).glyph('a').unwrap();
        assert_eq!(drawn.advance, 9.0);
        assert!(matches!(drawn.ink.unwrap().bitmap.pixels, Pixels::Rgba(_)));
        let wide = picture_font("a", (300, 10), red);
        assert_eq!(wide.glyph('a'), Some(McFont::missing()));
        assert_eq!(wide.measure('a'), Some((6.0, 1.0)));
    }

    #[test]
    fn colours_count_four_times_towards_the_size_of_a_font() {
        let png = |color: [u8; 4]| {
            let image = Image {
                width: 20,
                height: 20,
                rgba: color.repeat(400),
            };
            encode_png(&image).unwrap()
        };
        let picture = Provider::Bitmap {
            file: "filler".into(),
            height: 8.0,
            ascent: 7.0,
            chars: vec![vec!['x']],
        };
        let (white, red) = (png([255; 4]), png([255, 0, 0, 255]));
        assert!(found_behind_provider(&picture, &white, 5));
        assert!(found_behind_provider(&picture, &red, 1));
        assert!(!found_behind_provider(&picture, &red, 5));
    }

    #[test]
    fn a_picture_named_again_and_again_is_read_once() {
        let picture = encode_png(&Image {
            width: 8,
            height: 8,
            rgba: [255, 0, 0, 255].repeat(64),
        })
        .unwrap();
        let providers = ('a'..='z').cycle().take(100).map(|c| Entry {
            filter: Filter::default(),
            provider: Provider::Bitmap {
                file: "same.png".into(),
                height: 8.0,
                ascent: 7.0,
                chars: vec![vec![c]],
            },
        });
        let mut reads = 0;
        let mut read = |_: &str| {
            reads += 1;
            Some(picture.clone())
        };
        let entries: Vec<Entry> = providers.collect();
        let mut files = FontFiles::new(picture.len() + 4 * 64 + 100 * 64 / PIXELS_MEASURED);
        let font = McFont::from_files(&entries, &mut read, &mut files).unwrap();
        assert!(('a'..='z').all(|c| font.glyph(c).is_some()));
        assert_eq!(files.left, 64 / PIXELS_MEASURED);
        assert!(
            font.sheets
                .iter()
                .all(|sheet| Arc::ptr_eq(sheet, &font.sheets[0]))
        );
        assert_eq!(reads, 1);
    }

    #[test]
    fn missing_glyph_is_a_box() {
        let glyph = McFont::missing();
        assert_eq!(glyph.advance, 6.0);
        let ink = glyph.ink.unwrap();
        assert_eq!(ink.bitmap.pixels.rgba(0)[3], 255);
        assert_eq!(ink.bitmap.pixels.rgba(MISSING_W + 1)[3], 0);
    }

    #[test]
    fn nothing_readable_gives_no_font() {
        let mut read = |_: &str| -> Option<Vec<u8>> { None };
        assert!(McFont::load(&mut read).is_none());
    }

    /// Every file names itself again and again: 200^8 reads without a limit.
    #[test]
    fn fonts_that_refer_to_themselves_end() {
        let reference = r#"{"type":"reference","id":"test:default"}"#;
        let json = format!(r#"{{"providers":[{}]}}"#, vec![reference; 200].join(","));
        let mut reads = 0;
        let mut read = |_: &str| -> Option<Vec<u8>> {
            reads += 1;
            Some(json.clone().into_bytes())
        };
        assert!(McFont::load_font("test:default", &mut read, FilterOptions::default()).is_none());
        assert_eq!(reads, MAX_FONT_FILES);
    }

    #[test]
    fn a_font_stops_reading_after_many_broken_files() {
        let broken = || Err::<Vec<u8>, _>(mako_assets::Error::InvalidResourcePack("broken"));
        let missing = || Err::<Vec<u8>, _>(mako_assets::Error::MissingFile("a".into()));
        let mut reads = PackReads::default();
        for _ in 0..100 {
            assert_eq!(reads.file(missing), None);
        }
        assert_eq!(reads.file(|| Ok(1)), Some(1), "missing files are normal");
        let mut tried = 0;
        for _ in 0..100 {
            reads.file(|| {
                tried += 1;
                broken()
            });
        }
        assert_eq!(tried, MAX_FAILED_READS);
        assert_eq!(reads.file(|| Ok(1)), None);
        assert!(reads.json(|| Ok(vec![vec![b' ']])).is_empty());
    }

    #[test]
    fn a_font_reads_a_limited_amount_of_json() {
        let mut reads = PackReads::default();
        let mut tried = 0;
        for _ in 0..100 {
            reads.json(|| {
                tried += 1;
                Ok(vec![vec![b' '; MAX_JSON_BYTES]; 2])
            });
        }
        assert_eq!(tried, MAX_FONT_JSON_BYTES / MAX_JSON_BYTES / 2);
        assert_eq!(reads.file(|| Ok(1)), Some(1), "other files are not JSON");
    }

    #[test]
    fn a_font_file_that_is_too_large_is_left_out() {
        let game = br#"{"providers":[{"type":"space","advances":{"a":4}}]}"#.to_vec();
        let huge = vec![b' '; MAX_JSON_BYTES + 1];
        assert_eq!(merge_layers(&[game.clone(), huge.clone()]), Some(game));
        assert_eq!(merge_layers(&[huge]), None);
    }

    #[test]
    fn a_packs_font_file_adds_to_the_games() {
        let game = br#"{"providers":[{"type":"space","advances":{"a":4,"b":4}}]}"#.to_vec();
        let pack = br#"{"providers":[{"type":"space","advances":{"b":9}}]}"#.to_vec();
        let merged = merge_layers(&[game.clone(), b"{".to_vec(), pack]).unwrap();
        let advances: Vec<_> = parse_font(&merged)
            .into_iter()
            .map(|entry| entry.provider)
            .collect();
        assert_eq!(
            advances,
            [
                Provider::Space {
                    advances: vec![('b', 9.0)]
                },
                Provider::Space {
                    advances: vec![('a', 4.0), ('b', 4.0)]
                },
            ]
        );
        assert_eq!(merge_layers(std::slice::from_ref(&game)), Some(game));
        assert_eq!(merge_layers(&[]), None);
    }
}
