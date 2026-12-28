//! The end poem and the credits, which roll over the End's starfield when a player leaves the End.
//! The server takes the player out of the world, says so with a Game Event and waits until the client
//! asks to be put back: when the roll is over, or when Escape closes it.
//!
//! The words are the player's own `texts/end.txt`, `credits.json` and `postcredits.txt`, read through
//! the resource packs. Layout, speed, keys and length are measured on the real client with words of our
//! own (server stream runs 52212023875, 52301185765, 52304336075 and 52306190341).

use mako_assets::Image;
use mako_protocol::v774::play::clientbound::GameEvent;
use mako_render::{Ui, rgb};
use winit::keyboard::KeyCode;

use crate::v774_chat::{FlatSpan, coded_spans, spans_width, wrap_spans};
use crate::v774_credits::{Kind, Line, Tile, lines_of, tiles};
use crate::v774_game::files::GameFiles;
use crate::v774_server_hud::draw_spans;

/// Protocol wiki, Game Event 4 "Win game". A 1.21.11 server sends it with the value 0; the real client
/// rolls for 0, 1 and 7 alike.
const WIN_GAME: u8 = 4;

pub fn starts(event: &GameEvent) -> bool {
    event.reason == WIN_GAME
}

/// GUI pixels between two rows.
const ROW: f32 = 12.0;
/// How wide a row is before it breaks; the whole roll is a column of this width in the middle.
const COLUMN: f32 = 256.0;
/// Where the logo starts below the window, and the first row below the logo's top.
const START: f32 = 50.0;
const TEXT: f32 = 100.0;
const EDITION: (f32, f32) = (64.0, 37.0);
const NAME: f32 = 44.0;
/// The size of the vignette picture, which darkens the edges at its full strength.
const VIGNETTE: u32 = 256;

/// GUI pixels in a second: half a pixel a tick.
const SPEED: f32 = 10.0;
/// What Space alone and each Control key held with it add to the speed, in times of [`SPEED`].
const SPACE: f32 = 4.0;
const CONTROL: f32 = 15.0;

const PLAYER: &str = "PLAYERNAME";
/// What stands in the poem for a word that cannot be read.
const SCRAMBLED: &str = "\u{a7}f\u{a7}k\u{a7}a\u{a7}b";
/// How many letters these words have, one after the other; the same in every roll. The game's own
/// poem has eight of them, the recorded pack had twelve (run 52303348460).
const SCRAMBLED_LETTERS: [usize; 12] = [6, 6, 5, 3, 5, 6, 3, 6, 6, 4, 5, 5];
/// Empty rows after each of the two texts.
const AFTER_TEXT: usize = 8;
const STARS: u32 = 0x060f18;
/// A server's resource pack can bring its own texts. The game's have 9 KB, 210 KB (the credits) and
/// 0.3 KB, and fill about 4400 rows. A larger file is left out, further rows are cut off.
const MAX_TEXT_BYTES: usize = 64 * 1024;
const MAX_CREDITS_BYTES: usize = 512 * 1024;
const MAX_ROWS: usize = 16 * 1024;

struct Row {
    spans: Vec<FlatSpan>,
    x: f32,
}

#[derive(Debug, Clone, Copy, Default)]
struct Held {
    up: bool,
    space: bool,
    controls: [bool; 2],
}

impl Held {
    /// GUI pixels in a second, less than 0 on the way back.
    fn speed(self) -> f32 {
        let controls = self.controls.into_iter().filter(|held| *held).count() as f32;
        let fast = if self.space {
            SPACE + CONTROL * controls
        } else {
            0.0
        };
        let way = if self.up { -1.0 } else { 1.0 };
        SPEED * (1.0 + fast) * way
    }
}

/// What the files say, until the first frame knows how wide the letters are.
struct Words {
    poem: String,
    credits: Vec<Line>,
    after: String,
}

impl Words {
    fn new(read: impl Fn(&str) -> Option<Vec<u8>>, player: &str) -> Self {
        let within = |name: &str, most: usize| read(name).filter(|bytes| bytes.len() <= most);
        let text = |name: &str| {
            let bytes = within(name, MAX_TEXT_BYTES).unwrap_or_default();
            told(&String::from_utf8_lossy(&bytes), player)
        };
        Self {
            poem: text("texts/end.txt"),
            credits: within("texts/credits.json", MAX_CREDITS_BYTES)
                .map_or_else(Vec::new, |json| lines_of(&json)),
            after: text("texts/postcredits.txt"),
        }
    }

    fn rows(&self, ui: &mut Ui) -> Vec<Row> {
        let mut rows = Vec::new();
        push_text(ui, &self.poem, &mut rows);
        push_credits(ui, &self.credits, &mut rows);
        push_text(ui, &self.after, &mut rows);
        rows.truncate(MAX_ROWS);
        rows
    }
}

pub struct EndRoll {
    words: Option<Words>,
    rows: Vec<Row>,
    logo: Vec<Tile>,
    edition: Vec<Tile>,
    vignette: Vec<Tile>,
    held: Held,
    scroll: f32,
    height: f32,
}

impl std::fmt::Debug for EndRoll {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EndRoll")
            .field("rows", &self.rows.len())
            .field("scroll", &self.scroll)
            .finish()
    }
}

/// The picture as a black one that covers as much as the picture is bright.
fn shade(mut image: Image) -> Option<Image> {
    if (image.width, image.height) != (VIGNETTE, VIGNETTE) {
        return None;
    }
    for pixel in image.rgba.as_chunks_mut().0 {
        *pixel = [0, 0, 0, pixel[0]];
    }
    Some(image)
}

/// The poem or the text after the credits with the player's name and the scrambled words in it.
fn told(text: &str, player: &str) -> String {
    let mut pieces = text.split(SCRAMBLED);
    let mut out = pieces.next().unwrap_or_default().replace(PLAYER, player);
    for (piece, letters) in pieces.zip(SCRAMBLED_LETTERS.into_iter().cycle()) {
        out.push_str("\u{a7}f\u{a7}k");
        out.extend(std::iter::repeat_n('X', letters));
        out.push_str(&piece.replace(PLAYER, player));
    }
    out
}

fn blank(rows: &mut Vec<Row>, count: usize) {
    rows.extend((0..count).map(|_| Row {
        spans: Vec::new(),
        x: 0.0,
    }));
}

fn push_text(ui: &mut Ui, text: &str, rows: &mut Vec<Row>) {
    for line in text.lines() {
        let spans = coded_spans(line);
        if !spans.is_empty() {
            let broken = wrap_spans(ui, &spans, COLUMN);
            rows.extend(broken.into_iter().map(|spans| Row { spans, x: 0.0 }));
        }
        blank(rows, 1);
    }
    blank(rows, AFTER_TEXT);
}

fn push_credits(ui: &mut Ui, lines: &[Line], rows: &mut Vec<Row>) {
    for line in lines {
        let mut spans = coded_spans(&line.text);
        for span in &mut spans {
            span.color = line.color;
        }
        let x = match line.kind {
            Kind::Centred => ((COLUMN - spans_width(ui, &spans)) / 2.0).floor(),
            Kind::Title => 0.0,
            Kind::Name => NAME,
        };
        rows.push(Row { spans, x });
    }
}

impl EndRoll {
    pub fn open(files: &GameFiles, player: &str) -> Self {
        let read = |name: &str| -> Option<Vec<u8>> {
            files.packed(|jar| jar.read(&format!("assets/minecraft/{name}")).ok())
        };
        let picture = |name: &str| mako_assets::decode_png(&read(name)?).ok();
        Self {
            words: Some(Words::new(read, player)),
            rows: Vec::new(),
            logo: picture("textures/gui/title/minecraft.png")
                .map_or_else(Vec::new, |image| tiles(&image, "end logo", 128, 176, 32.0)),
            edition: picture("textures/gui/title/edition.png")
                .map_or_else(Vec::new, |image| tiles(&image, "end edition", 64, 56, 16.0)),
            vignette: picture("textures/misc/vignette.png")
                .and_then(shade)
                .map_or_else(Vec::new, |image| {
                    tiles(&image, "vignette", VIGNETTE / 2, VIGNETTE, 0.5)
                }),
            held: Held::default(),
            scroll: 0.0,
            height: 0.0,
        }
    }

    pub fn resolve_icons(&mut self, resolve: &mut dyn FnMut(&str, &Image) -> Option<u16>) {
        for tile in self
            .logo
            .iter_mut()
            .chain(&mut self.edition)
            .chain(&mut self.vignette)
        {
            tile.resolve(resolve);
        }
    }

    /// A key went down or up; whether it closes the roll. Nothing but these keys does anything.
    pub fn key(&mut self, code: KeyCode, pressed: bool) -> bool {
        match code {
            KeyCode::ArrowUp => self.held.up = pressed,
            KeyCode::Space => self.held.space = pressed,
            KeyCode::ControlLeft => self.held.controls[0] = pressed,
            KeyCode::ControlRight => self.held.controls[1] = pressed,
            KeyCode::Escape => return pressed,
            _ => {}
        }
        false
    }

    pub fn release_keys(&mut self) {
        self.held = Held::default();
    }

    /// Rolls on by `seconds`; whether that was the end of it. The last row is a window and two rows
    /// above the top by then.
    pub fn advance(&mut self, seconds: f32) -> bool {
        self.scroll = (self.scroll + self.held.speed() * seconds).max(0.0);
        self.words.is_none()
            && self.scroll > self.rows.len() as f32 * ROW + 2.0 * self.height + 2.0 * ROW
    }

    /// Draws the roll. `stars` says the renderer has drawn the starfield under the interface.
    pub fn draw(&mut self, ui: &mut Ui, stars: bool) {
        let (w, h) = ui.size();
        self.height = h;
        if let Some(words) = self.words.take() {
            self.rows = words.rows(ui);
        }
        ui.discard();
        if !stars {
            ui.rect(0.0, 0.0, w, h, rgb(STARS), 0.0);
        }
        for tile in &self.vignette {
            if let Some(slot) = tile.slot {
                let (x, y) = (tile.at.0 * w, tile.at.1 * h);
                ui.icon(x, y, tile.size * w, tile.size * h, slot, rgb(0xffffff));
            }
        }
        let left = (w / 2.0).floor() - COLUMN / 2.0;
        let top = h + START - self.scroll;
        let mut picture = |tiles: &[Tile], x: f32, y: f32| {
            for tile in tiles {
                if let Some(slot) = tile.slot {
                    let (x, y) = (x + tile.at.0, y + tile.at.1);
                    ui.icon(x, y, tile.size, tile.size, slot, rgb(0xffffff));
                }
            }
        };
        picture(&self.logo, left, top);
        picture(&self.edition, left + EDITION.0, top + EDITION.1);
        let first = top + TEXT;
        let hidden = ((-first) / ROW).floor().max(0.0) as usize;
        for (index, row) in self.rows.iter().enumerate().skip(hidden) {
            let y = first + index as f32 * ROW;
            if y > h {
                break;
            }
            draw_spans(ui, (left + row.x, y), &row.spans, 1.0, true);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn roll(rows: usize, height: f32) -> EndRoll {
        let mut lines = Vec::new();
        blank(&mut lines, rows);
        EndRoll {
            words: None,
            rows: lines,
            logo: Vec::new(),
            edition: Vec::new(),
            vignette: Vec::new(),
            held: Held::default(),
            scroll: 0.0,
            height,
        }
    }

    #[test]
    fn only_winning_starts_it() {
        for reason in 0..=13 {
            for value in [0.0, 1.0, 7.0] {
                assert_eq!(starts(&GameEvent { reason, value }), reason == 4);
            }
        }
    }

    /// The recorded speeds in GUI pixels a second (run 52301185765, `slow`, `fast`, `ctrl`, `both`
    /// and `back`).
    #[test]
    fn the_keys_change_the_speed() {
        let mut roll = roll(1, 240.0);
        let mut speed = |code, pressed| {
            assert!(!roll.key(code, pressed));
            roll.held.speed()
        };
        assert_eq!(speed(KeyCode::KeyE, true), 10.0);
        assert_eq!(speed(KeyCode::ControlLeft, true), 10.0);
        assert_eq!(speed(KeyCode::Space, true), 200.0);
        assert_eq!(speed(KeyCode::ControlRight, true), 350.0);
        assert_eq!(speed(KeyCode::ArrowUp, true), -350.0);
        speed(KeyCode::ControlLeft, false);
        speed(KeyCode::ControlRight, false);
        assert_eq!(speed(KeyCode::ArrowUp, false), 50.0);
        assert!(roll.key(KeyCode::Escape, true));
    }

    /// 44 rows were over after 1032 and 1035 GUI pixels in a window of 240 (runs 52301185765 and
    /// 52303348460) and after 1513 in one of 480 (run 52306190341), each measured to 3.
    #[test]
    fn it_ends_when_all_has_gone_by() {
        for (height, end) in [(240.0, 1032.0), (480.0, 1512.0)] {
            let mut roll = roll(44, height);
            assert!(!roll.advance((end - 1.0) / SPEED));
            assert!(roll.advance(2.0 / SPEED));
        }
    }

    /// Up held longer than the roll was under way: afterwards it began anew, not later (`up_5`).
    #[test]
    fn it_does_not_go_back_beyond_its_start() {
        let mut roll = roll(44, 240.0);
        roll.advance(0.3);
        roll.key(KeyCode::ArrowUp, true);
        assert!(!roll.advance(4.0));
        roll.key(KeyCode::ArrowUp, false);
        roll.advance(7.5);
        assert_eq!(roll.scroll, 75.0);
    }

    #[test]
    fn the_name_and_the_scrambled_words_are_filled_in() {
        let line = "\u{a7}2PLAYERNAME \u{a7}f\u{a7}k\u{a7}a\u{a7}b\u{a7}3on";
        assert_eq!(
            told(line, "Mako"),
            "\u{a7}2Mako \u{a7}f\u{a7}kXXXXXX\u{a7}3on"
        );
        assert_eq!(told("PLAYERNAME", "$1"), "$1");
    }

    #[test]
    fn endless_texts_are_left_out_or_cut_off() {
        let mut ui = Ui::new();
        let too_large = Words::new(|_| Some(vec![b'x'; MAX_CREDITS_BYTES + 1]), "Mako");
        assert_eq!(too_large.rows(&mut ui).len(), 2 * AFTER_TEXT);
        for text in ["\n", "x", " ", "\u{a7}a.\u{a7}b.", "PLAYERNAME", SCRAMBLED] {
            let full = |most: usize| text.repeat(most / text.len()).into_bytes();
            let words = Words::new(
                |name| {
                    Some(match name {
                        "texts/credits.json" => {
                            let sections = "{},".repeat(MAX_CREDITS_BYTES / 3 - 1);
                            format!("[{sections}{{}}]").into_bytes()
                        }
                        _ => full(MAX_TEXT_BYTES),
                    })
                },
                "Mako",
            );
            let begun = std::time::Instant::now();
            let rows = words.rows(&mut ui).len();
            println!("{text:?} {rows} rows in {:?}", begun.elapsed());
            assert!(rows > 2 * AFTER_TEXT && rows <= MAX_ROWS, "{text:?} {rows}");
        }
    }

    /// The rows of the pack's own words in run 52301185765.
    #[test]
    fn a_text_has_an_empty_row_after_each_line_and_eight_at_its_end() {
        let mut ui = Ui::new();
        let mut rows = Vec::new();
        push_text(&mut ui, "One line.\n\nMako\nMako and Mako", &mut rows);
        let filled: Vec<bool> = rows.iter().map(|row| !row.spans.is_empty()).collect();
        assert_eq!(filled[..7], [true, false, false, true, false, true, false]);
        assert_eq!(rows.len(), 15);
    }
}
