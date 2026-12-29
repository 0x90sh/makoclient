//! The credits roll behind Credits & Attribution > Credits.
//!
//! The text is the game jar's `assets/minecraft/texts/credits.json`, the logo and the edition line are
//! the jar's `textures/gui/title/minecraft.png` and `edition.png`. Layout and speed are measured on the
//! real client (oracle scenarios `credits_roll` and `credits_deep` in `1.21.11-menus-online`): lines
//! 12 GUI pixels apart, the roll moves 0.75 GUI pixels per tick (15 a second), the first text line sits
//! 97.5 below the logo's top edge, section and discipline names are yellow and centred, a title is grey
//! at 128 left of the centre and its names white 44 further right.

use std::sync::Arc;
use std::time::Instant;

use mako_assets::{Image, MinecraftDir};
use mako_render::{Ui, Weight, rgb};

use crate::v774_options::shadowed;

/// GUI pixels between two text lines.
const LINE: f32 = 12.0;
/// GUI pixels the roll moves in a second (0.75 a tick, measured).
const SPEED: f32 = 15.0;
/// Where the logo's top edge starts below the bottom of the window.
const START: f32 = 52.0;
/// First text line below the logo's top edge.
const TEXT_OFFSET: f32 = 97.5;
const YELLOW: u32 = 0xffff55;
const GREY: u32 = 0xaaaaaa;
const WHITE: u32 = 0xffffff;
const GAME_VERSION: &str = "1.21.11";
const BANNER: &str = "============";
/// A server's resource pack can bring its own credits. The game's have 210 KB and 4001 lines, none
/// longer than 93 letters; what goes beyond these is cut off.
pub(crate) const MAX_LINES: usize = 10_000;
const MAX_LETTERS: usize = 256;

/// A logo tile: a square piece of the jar picture drawn through an icon slot.
pub(crate) struct Tile {
    image: Arc<Image>,
    key: String,
    pub slot: Option<u16>,
    /// Where the piece goes, in GUI pixels from the logo's top left, and how big it is drawn.
    pub at: (f32, f32),
    pub size: f32,
}

impl Tile {
    pub fn resolve(&mut self, resolve: &mut dyn FnMut(&str, &Image) -> Option<u16>) {
        self.slot = resolve(&self.key, &self.image);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    /// Centred on the window.
    Centred,
    /// A job title: 128 left of the centre.
    Title,
    /// A name under a title: 44 right of the title.
    Name,
}

pub(crate) struct Line {
    pub text: String,
    pub color: u32,
    pub kind: Kind,
}

pub struct CreditsRoll {
    lines: Vec<Line>,
    logo: Vec<Tile>,
    edition: Vec<Tile>,
    /// GUI pixels rolled so far.
    scroll: f32,
    last: Option<Instant>,
    /// A fixed scroll (shots, tests): the clock does not move it.
    fixed: bool,
}

impl std::fmt::Debug for CreditsRoll {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CreditsRoll")
            .field("lines", &self.lines.len())
            .field("scroll", &self.scroll)
            .finish()
    }
}

impl CreditsRoll {
    /// Reads the text and pictures from the game jar; whatever is missing is left out.
    pub fn open() -> Self {
        let mut jar = MinecraftDir::locate()
            .ok()
            .and_then(|dir| dir.version(GAME_VERSION).ok());
        let mut read = |name: &str| jar.as_mut().and_then(|jar| jar.read(name).ok());
        let lines = read("assets/minecraft/texts/credits.json")
            .map(|bytes| lines_of(&bytes))
            .unwrap_or_default();
        let logo = read("assets/minecraft/textures/gui/title/minecraft.png")
            .and_then(|bytes| mako_assets::decode_png(&bytes).ok())
            .map(|image| tiles(&image, "logo", 128, 176, 32.0))
            .unwrap_or_default();
        let edition = read("assets/minecraft/textures/gui/title/edition.png")
            .and_then(|bytes| mako_assets::decode_png(&bytes).ok())
            .map(|image| tiles(&image, "edition", 64, 56, 16.0))
            .unwrap_or_default();
        Self {
            lines,
            logo,
            edition,
            scroll: 0.0,
            last: None,
            fixed: false,
        }
    }

    /// Gives the logo pieces their icon slots (`resolve` uploads on first use).
    pub fn resolve_icons(&mut self, resolve: &mut dyn FnMut(&str, &Image) -> Option<u16>) {
        for tile in self.logo.iter_mut().chain(self.edition.iter_mut()) {
            tile.resolve(resolve);
        }
    }

    /// How far the roll has gone, in GUI pixels (the shot harness and tests set it).
    pub fn set_scroll(&mut self, scroll: f32) {
        self.scroll = scroll;
        self.fixed = true;
    }

    pub fn scroll(&self) -> f32 {
        self.scroll
    }

    /// Where the logo's top edge is on a window of this height.
    fn logo_top(&self, height: f32) -> f32 {
        height + START - self.scroll
    }

    /// Draws the roll over the blurred world.
    pub fn draw(&mut self, ui: &mut Ui, now: Instant) {
        let last = self.last.replace(now);
        if let (Some(last), false) = (last, self.fixed) {
            let seconds = now.saturating_duration_since(last).as_secs_f32().min(0.25);
            self.scroll += seconds * SPEED;
        }
        let (w, h) = ui.size();
        let logo_top = self.logo_top(h);
        let logo_x = (w / 2.0).floor() - 128.0;
        for tile in &self.logo {
            if let Some(slot) = tile.slot {
                ui.icon(
                    logo_x + tile.at.0,
                    logo_top + tile.at.1,
                    tile.size,
                    tile.size,
                    slot,
                    rgb(WHITE),
                );
            }
        }
        let edition_x = (w / 2.0).floor() - 64.0;
        for tile in &self.edition {
            if let Some(slot) = tile.slot {
                ui.icon(
                    edition_x + tile.at.0,
                    logo_top + 37.0 + tile.at.1,
                    tile.size,
                    tile.size,
                    slot,
                    rgb(WHITE),
                );
            }
        }
        let first = logo_top + TEXT_OFFSET;
        let from = (((-first) / LINE).floor() as i64).max(0) as usize;
        let title_x = ((w / 2.0).floor() - 128.0).floor();
        for (index, line) in self.lines.iter().enumerate().skip(from) {
            let y = first + index as f32 * LINE;
            if y > h {
                break;
            }
            if line.text.is_empty() {
                continue;
            }
            let x = match line.kind {
                Kind::Centred => {
                    let width = ui.text_width(&line.text, 8.0, Weight::Regular);
                    ((w / 2.0) - width / 2.0).floor()
                }
                Kind::Title => title_x,
                Kind::Name => title_x + 44.0,
            };
            shadowed(ui, x, y, &line.text, line.color);
        }
    }
}

/// Cuts the first `rows` rows of a picture into `cell` square tiles drawn `size` wide each.
pub(crate) fn tiles(image: &Image, name: &str, cell: u32, rows: u32, size: f32) -> Vec<Tile> {
    let mut out = Vec::new();
    let (columns, bands) = (image.width / cell, image.height.div_ceil(cell));
    for band in 0..bands {
        for column in 0..columns {
            let mut rgba = vec![0u8; (cell * cell * 4) as usize];
            for y in 0..cell {
                let source = band * cell + y;
                if source >= image.height || source >= rows {
                    break;
                }
                let from = ((source * image.width + column * cell) * 4) as usize;
                let to = (y * cell * 4) as usize;
                rgba[to..to + (cell * 4) as usize]
                    .copy_from_slice(&image.rgba[from..from + (cell * 4) as usize]);
            }
            out.push(Tile {
                image: Arc::new(Image {
                    width: cell,
                    height: cell,
                    rgba,
                }),
                key: format!("credits:{name}:{band}:{column}"),
                slot: None,
                at: (column as f32 * size, band as f32 * size),
                size,
            });
        }
    }
    out
}

/// The roll's lines from `credits.json`: for a section three banner lines (name between two rows
/// of `=`) and two blank lines, then for each discipline its name and two blank lines, for each
/// title the title line and its names, two blank lines after. A title without a text keeps its line
/// (`Name 3` in server stream run 52301185765). A bad file only shortens the roll.
pub(crate) fn lines_of(bytes: &[u8]) -> Vec<Line> {
    let Ok(serde_json::Value::Array(sections)) = serde_json::from_slice::<serde_json::Value>(bytes)
    else {
        return Vec::new();
    };
    let mut lines = Vec::new();
    let push = |lines: &mut Vec<Line>, text: &str, color: u32, kind: Kind| {
        if lines.len() < MAX_LINES {
            let text = text.chars().take(MAX_LETTERS).collect();
            lines.push(Line { text, color, kind });
        }
    };
    let blank = |lines: &mut Vec<Line>, count: usize| {
        for _ in 0..count {
            push(lines, "", WHITE, Kind::Centred);
        }
    };
    let centred = |lines: &mut Vec<Line>, text: &str, color: u32| {
        push(lines, text, color, Kind::Centred);
    };
    for section in &sections {
        let name = section["section"].as_str().unwrap_or("");
        centred(&mut lines, BANNER, WHITE);
        centred(&mut lines, name, YELLOW);
        centred(&mut lines, BANNER, WHITE);
        blank(&mut lines, 2);
        for discipline in section["disciplines"].as_array().into_iter().flatten() {
            let heading = discipline["discipline"].as_str().unwrap_or("");
            if !heading.is_empty() {
                centred(&mut lines, heading, YELLOW);
                blank(&mut lines, 2);
            }
            for title in discipline["titles"].as_array().into_iter().flatten() {
                let label = title["title"].as_str().unwrap_or("");
                push(&mut lines, label, GREY, Kind::Title);
                for person in title["names"].as_array().into_iter().flatten() {
                    let name = person.as_str().unwrap_or("");
                    push(&mut lines, name, WHITE, Kind::Name);
                }
                blank(&mut lines, 2);
            }
        }
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_section_starts_with_a_banner_and_a_title_has_two_blank_lines_after_it() {
        let json = br#"[{"section":"S","disciplines":[{"discipline":"D","titles":[{"title":"T","names":["A","B"]}]}]}]"#;
        let lines = lines_of(json);
        let text: Vec<&str> = lines.iter().map(|l| l.text.as_str()).collect();
        assert_eq!(
            text,
            [
                "============",
                "S",
                "============",
                "",
                "",
                "D",
                "",
                "",
                "T",
                "A",
                "B",
                "",
                ""
            ]
        );
        assert_eq!(lines[1].color, YELLOW);
        assert_eq!(lines[8].kind, Kind::Title);
        assert_eq!(lines[9].kind, Kind::Name);
    }

    #[test]
    fn endless_credits_are_cut_off() {
        let sections = format!("[{}{{}}]", "{},".repeat(100_000));
        assert_eq!(lines_of(sections.as_bytes()).len(), MAX_LINES);
        let names = format!(
            r#"[{{"disciplines":[{{"titles":[{{"names":[{}"{}"]}}]}}]}}]"#,
            r#""","#.repeat(100_000),
            "x".repeat(100_000)
        );
        assert_eq!(lines_of(names.as_bytes()).len(), MAX_LINES);
        let long = format!(r#"[{{"section":"{}"}}]"#, "x".repeat(100_000));
        assert_eq!(lines_of(long.as_bytes())[1].text.len(), MAX_LETTERS);
    }

    #[test]
    fn a_broken_file_gives_no_lines() {
        assert!(lines_of(b"not json").is_empty());
        assert!(lines_of(b"{}").is_empty());
    }

    #[test]
    fn the_logo_is_cut_into_square_tiles_that_keep_the_first_rows_only() {
        let image = Image {
            width: 8,
            height: 8,
            rgba: vec![255; 8 * 8 * 4],
        };
        let pieces = tiles(&image, "t", 4, 6, 1.0);
        assert_eq!(pieces.len(), 4);
        // The lower pieces keep two rows and are transparent below.
        assert_eq!(pieces[2].image.rgba[0], 255);
        assert_eq!(pieces[2].image.rgba[2 * 4 * 4], 0);
    }
}
