//! Text in the 1.21.x font: glyphs come from an [`McFont`] read out of the
//! player's game files. Each glyph is packed into the shared glyph atlas the
//! first time it is used (the white bitmaps all at install), so drawing a line
//! is one lookup and one quad per glyph. Coloured pictures lie in a texture of
//! their own.

use std::sync::Arc;

use super::glyph_table::GlyphTable;
use super::quad::{self, PackedColor, Quad, pack_color};
use super::{Color, Ui};
use crate::mc_font::{Bitmap, GlyphInfo, McFont, NamedFonts, Pixels};

const UNDERLINE_Y: f32 = 8.0;
const STRIKE_Y: f32 = 3.5;
const SHADOW_SHADE: f32 = 0.25;
const SCRAMBLE_SEED: u32 = 0x2545_f491;

/// What a span of text looks like besides its colour.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TextStyle {
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
    pub obfuscated: bool,
    /// Draw a dark copy one pixel down and to the right first.
    pub shadow: bool,
}

#[derive(Debug, Clone, Copy)]
pub(super) struct McInk {
    /// `TEXT`, or `COLOR_TEXT` for a picture with colours of its own.
    kind: u32,
    uv: [f32; 4],
    w: f32,
    h: f32,
    top: f32,
}

#[derive(Debug, Clone, Copy)]
pub(super) struct McGlyph {
    advance: f32,
    bold: f32,
    ink: Option<McInk>,
    object: bool,
}

pub(super) struct McState {
    font: Arc<McFont>,
    glyphs: GlyphTable<McGlyph>,
    rng: u32,
}

impl McState {
    fn new(font: Arc<McFont>) -> Self {
        Self {
            font,
            glyphs: GlyphTable::new(),
            rng: SCRAMBLE_SEED,
        }
    }

    pub(super) fn forget_glyphs(&mut self) {
        self.glyphs.clear();
    }
}

/// How many times the font's 8 pixel line a text `size` is drawn at. Whole
/// numbers only, so glyph pixels stay square at a whole GUI scale.
pub fn mc_factor(size: f32) -> f32 {
    if size.is_finite() {
        (size / 8.0).round().max(1.0)
    } else {
        1.0
    }
}

impl Ui {
    /// Makes every `text` call draw in the game font (bold for the semi-bold
    /// weight) until it is called with `None`. The bitmap glyphs are packed
    /// into the atlas now, so the first frame does not stall on them. The fonts
    /// of `set_named_fonts` belong to the font before and go with it.
    pub fn set_mc_font(&mut self, font: Option<Arc<McFont>>) {
        self.set_named_fonts(Default::default());
        self.mc = font.map(McState::new);
        let Some(chars) = self.mc.as_ref().map(|m| m.font.chars().to_vec()) else {
            return;
        };
        for c in chars {
            self.mc_glyph(c);
        }
        self.mc_glyph('\u{fffd}');
    }

    /// Sets the game font aside, or takes it back: text in between draws in the interface
    /// font. Does nothing when no game font was set.
    pub fn swap_mc_font(&mut self) {
        std::mem::swap(&mut self.mc, &mut self.parked_mc);
    }

    /// The fonts that `in_font` finds.
    pub fn set_named_fonts(&mut self, fonts: Arc<NamedFonts>) {
        self.generation = self.generation.wrapping_add(1);
        self.named_fonts = fonts;
        self.named.clear();
    }

    /// Runs `draw` with the font `id` as the game font, for one span of a text; `None` is the game
    /// font itself. Not for one call inside another. Without a game font nothing changes.
    pub fn in_font<T>(&mut self, id: Option<&str>, draw: impl FnOnce(&mut Self) -> T) -> T {
        let Some(id) = id.filter(|_| self.mc.is_some()) else {
            return draw(self);
        };
        let number = self.named_fonts.number(id);
        if self.named.len() <= number {
            self.named.resize_with(number + 1, || None);
        }
        let font = self.named_fonts.get(number);
        let state = &mut self.named[number];
        // The picture of an object can change.
        let known = state.as_ref().is_some_and(|state| {
            let same = |font| Arc::ptr_eq(font, &state.font);
            font.as_ref().is_none_or(same)
        });
        if !known {
            *state = Some(McState::new(font.unwrap_or_default()));
        }
        self.swap_named(number);
        let result = draw(self);
        self.swap_named(number);
        result
    }

    fn swap_named(&mut self, number: usize) {
        if let (Some(mc), Some(Some(state))) = (&mut self.mc, self.named.get_mut(number)) {
            std::mem::swap(mc, state);
        }
    }

    pub fn has_mc_font(&self) -> bool {
        self.mc.is_some()
    }

    /// One glyph of `font` with its line top at `y`, in a line that is otherwise drawn in
    /// another font. The game font stays as it is.
    pub fn wide_glyph(
        &mut self,
        font: &Arc<McFont>,
        c: char,
        (x, y): (f32, f32),
        scale: f32,
        italic: bool,
        color: Color,
    ) {
        if !self
            .wide
            .as_ref()
            .is_some_and(|wide| Arc::ptr_eq(&wide.font, font))
        {
            self.wide = Some(McState::new(Arc::clone(font)));
        }
        std::mem::swap(&mut self.mc, &mut self.wide);
        if let Some(ink) = self.mc_glyph(c).ink {
            self.mc_quad(x, y, &ink, scale, italic, pack_color(color));
        }
        std::mem::swap(&mut self.mc, &mut self.wide);
    }

    fn mc_glyph(&mut self, c: char) -> McGlyph {
        let c = if c.is_control() { ' ' } else { c };
        if let Some(glyph) = self.mc.as_ref().and_then(|m| m.glyphs.get(c)) {
            return glyph;
        }
        let Some(font) = self.mc.as_ref().map(|m| Arc::clone(&m.font)) else {
            return McGlyph {
                advance: 0.0,
                bold: 0.0,
                ink: None,
                object: false,
            };
        };
        let info = font.glyph(c).unwrap_or_else(McFont::missing);
        let glyph = self.mc_pack(&info);
        if let Some(mc) = &mut self.mc {
            mc.glyphs.insert(c, glyph);
        }
        glyph
    }

    fn mc_pack(&mut self, info: &GlyphInfo) -> McGlyph {
        let ink = info.ink.as_ref().and_then(|ink| {
            let (kind, uv) = match self.pack_picture(&ink.bitmap) {
                Some(place) => place,
                None => {
                    self.reset_atlas();
                    self.pack_picture(&ink.bitmap)?
                }
            };
            Some(McInk {
                kind,
                uv,
                w: ink.width,
                h: ink.height,
                top: ink.top,
            })
        });
        McGlyph {
            advance: info.advance,
            bold: info.bold,
            ink,
            object: info.object,
        }
    }

    /// Copies a glyph's picture into the texture for it: the kind of quad that shows it, and where it lies.
    fn pack_picture(&mut self, bitmap: &Bitmap) -> Option<(u32, [f32; 4])> {
        let (w, h) = (bitmap.w, bitmap.h);
        Some(match &bitmap.pixels {
            Pixels::Alpha(alpha) => (quad::TEXT, self.pack_alpha(w, h, alpha)?),
            Pixels::Rgba(rgba) => (quad::COLOR_TEXT, self.colored.pack(w, h, rgba)?),
        })
    }

    fn mc_scramble(&mut self, c: char, advance: f32) -> char {
        let Some(mc) = self.mc.as_mut() else { return c };
        let list = mc.font.same_width(advance);
        if list.is_empty() {
            return c;
        }
        let mut x = mc.rng;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        mc.rng = x;
        list[x as usize % list.len()]
    }

    /// Width of `text` in GUI pixels, as `mc_text` would draw it.
    pub fn mc_text_width(&mut self, text: &str, size: f32, style: TextStyle) -> f32 {
        let f = mc_factor(size);
        let mut width = 0.0;
        for c in text.chars() {
            let glyph = self.mc_glyph(c);
            let extra = if style.bold { glyph.bold } else { 0.0 };
            width += (glyph.advance + extra) * f;
        }
        width
    }

    /// Draws `text` with its line top at `y`; returns the width in GUI pixels.
    pub fn mc_text(
        &mut self,
        x: f32,
        y: f32,
        text: &str,
        size: f32,
        color: Color,
        style: TextStyle,
    ) -> f32 {
        let [r, g, b, a] = color;
        let shade = [r * SHADOW_SHADE, g * SHADOW_SHADE, b * SHADOW_SHADE, a];
        let shadow = style.shadow.then_some(shade);
        self.mc_text_shaded((x, y), text, size, (color, shadow), style)
    }

    /// Like `mc_text`, with a shadow of any colour or none. A line under or through the text lies
    /// over all of its letters, and so does the shadow of that line (`1.21.11-shots-fonts`, frame
    /// `chat_colour`).
    pub fn mc_text_shaded(
        &mut self,
        (x, y): (f32, f32),
        text: &str,
        size: f32,
        (color, shadow): (Color, Option<Color>),
        style: TextStyle,
    ) -> f32 {
        let f = mc_factor(size);
        if let Some(shadow) = shadow {
            let rng = self.mc.as_ref().map_or(0, |m| m.rng);
            self.mc_letters(x + f, y + f, text, f, shadow, style);
            if let Some(mc) = &mut self.mc {
                mc.rng = rng;
            }
        }
        let width = self.mc_letters(x, y, text, f, color, style);
        if let Some(shadow) = shadow {
            self.mc_lines(x + f, y + f, width, size, shadow, style);
        }
        self.mc_lines(x, y, width, size, color, style);
        width
    }

    /// The lines under and through a text `width` wide.
    pub fn mc_lines(
        &mut self,
        x: f32,
        y: f32,
        width: f32,
        size: f32,
        color: Color,
        style: TextStyle,
    ) {
        let f = mc_factor(size);
        for (on, top) in [(style.strike, STRIKE_Y), (style.underline, UNDERLINE_Y)] {
            if on {
                self.rect(x - f, y + top * f, width + f, f, color, 0.0);
            }
        }
    }

    fn mc_letters(
        &mut self,
        x: f32,
        y: f32,
        text: &str,
        f: f32,
        color: Color,
        style: TextStyle,
    ) -> f32 {
        let ink_color = pack_color(color);
        let mut pen = x;
        for c in text.chars() {
            let mut glyph = self.mc_glyph(c);
            if style.obfuscated && c != ' ' && glyph.advance > 0.0 {
                let other = self.mc_scramble(c, glyph.advance);
                glyph = self.mc_glyph(other);
            }
            if let Some(ink) = glyph.ink {
                let italic = style.italic && !glyph.object;
                self.mc_quad(pen, y, &ink, f, italic, ink_color);
                if style.bold && !glyph.object {
                    self.mc_quad(pen + glyph.bold * f, y, &ink, f, italic, ink_color);
                }
            }
            let extra = if style.bold { glyph.bold } else { 0.0 };
            pen += (glyph.advance + extra) * f;
        }
        pen - x
    }

    fn mc_quad(&mut self, x: f32, y: f32, ink: &McInk, f: f32, italic: bool, color: PackedColor) {
        let (w, h) = (ink.w * f, ink.h * f);
        let top = y + ink.top * f;
        let s = self.scale;
        let quad = if italic {
            let upper = [(x + f) * s, top * s, (x + w + f) * s, top * s];
            Quad::new(ink.kind, upper, color, self.cut).free([(x - f) * s, (top + h) * s])
        } else {
            let rect = [x * s, top * s, (x + w) * s, (top + h) * s];
            Quad::new(ink.kind, rect, color, self.cut)
        };
        self.quads.push(quad.picture(ink.uv));
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::Weight;
    use crate::mc_font::FilterOptions;
    use mako_assets::{Image, encode_png};

    /// Cells of 4x4 pixels: 'a' and 'b' are 2 wide, 'c' is 4 wide.
    fn font() -> Arc<McFont> {
        let (w, h) = (12u32, 4u32);
        let mut rgba = vec![0u8; (w * h * 4) as usize];
        for (cell, fill) in [2u32, 2, 4].into_iter().enumerate() {
            for y in 0..4 {
                for x in 0..fill {
                    let at = ((y * w + cell as u32 * 4 + x) * 4) as usize;
                    rgba[at..at + 4].copy_from_slice(&[255; 4]);
                }
            }
        }
        let png = encode_png(&Image {
            width: w,
            height: h,
            rgba,
        })
        .unwrap();
        let json = br#"{"providers":[
            {"type":"space","advances":{" ":4}},
            {"type":"bitmap","file":"t:f.png","ascent":7,"height":4,"chars":["abc"]}]}"#;
        let mut read = move |path: &str| match path {
            "assets/t/font/default.json" => Some(json.to_vec()),
            "assets/t/textures/f.png" => Some(png.clone()),
            _ => None,
        };
        Arc::new(McFont::load_font("t:default", &mut read, FilterOptions::default()).unwrap())
    }

    fn ui() -> Ui {
        let mut ui = Ui::new();
        ui.begin(320, 180, 2.0);
        ui.set_mc_font(Some(font()));
        ui
    }

    const WHITE: Color = [1.0; 4];

    #[test]
    fn plain_text_is_one_quad_per_inked_glyph() {
        let mut ui = ui();
        let width = ui.mc_text(0.0, 0.0, "a c", 8.0, WHITE, TextStyle::default());
        assert_eq!(ui.quad_count(), 2, "the space draws nothing");
        // a: 2 + 1, space 4, c: 4 + 1
        assert_eq!(width, 12.0);
        assert_eq!(ui.mc_text_width("a c", 8.0, TextStyle::default()), 12.0);
    }

    #[test]
    fn bold_redraws_one_pixel_right_and_widens_each_glyph() {
        let mut ui = ui();
        let style = TextStyle {
            bold: true,
            ..TextStyle::default()
        };
        let width = ui.mc_text(0.0, 0.0, "ab", 8.0, WHITE, style);
        assert_eq!(ui.quad_count(), 4);
        assert_eq!(width, 8.0);
        let first = ui.quads[0].corner(0)[0];
        let redraw = ui.quads[1].corner(0)[0];
        assert_eq!(
            redraw - first,
            2.0,
            "one GUI pixel is two screen pixels at scale 2"
        );
    }

    #[test]
    fn italic_slants_top_right_and_bottom_left() {
        let mut ui = ui();
        let style = TextStyle {
            italic: true,
            ..TextStyle::default()
        };
        ui.mc_text(10.0, 0.0, "a", 8.0, WHITE, style);
        let quad = &ui.quads[0];
        assert_eq!(quad.corner(0)[0], 22.0, "top left moves right by one pixel");
        assert_eq!(
            quad.corner(3)[0],
            18.0,
            "bottom left moves left by one pixel"
        );
    }

    #[test]
    fn underline_and_strike_add_one_bar_each() {
        let mut ui = ui();
        let style = TextStyle {
            underline: true,
            strike: true,
            ..TextStyle::default()
        };
        ui.mc_text(0.0, 0.0, "a", 8.0, WHITE, style);
        assert_eq!(ui.quad_count(), 3);
    }

    #[test]
    fn the_shadow_of_a_line_lies_over_the_letters() {
        let mut ui = ui();
        let style = TextStyle {
            strike: true,
            shadow: true,
            ..TextStyle::default()
        };
        ui.mc_text(0.0, 0.0, "a", 8.0, WHITE, style);
        let dark = |quad: &Quad| quad.color()[0] < 0.5;
        let order: Vec<bool> = ui.quads.iter().map(dark).collect();
        assert_eq!(order, [true, false, true, false]);
        // The line is half a pixel lower than the middle, and starts a pixel before the text.
        assert_eq!(ui.quads[3].corner(0), [-2.0, 7.0]);
    }

    #[test]
    fn shadow_is_a_dark_copy_offset_by_one() {
        let mut ui = ui();
        let style = TextStyle {
            shadow: true,
            ..TextStyle::default()
        };
        let color = [1.0, 0.5, 0.0, 1.0];
        let width = ui.mc_text(0.0, 0.0, "a", 8.0, color, style);
        assert_eq!(width, 3.0, "the shadow does not widen the text");
        assert_eq!(ui.quad_count(), 2);
        let packed = |color| quad::unpack_color(pack_color(color));
        assert_eq!(ui.quads[0].color(), packed([0.25, 0.125, 0.0, 1.0]));
        assert_eq!(ui.quads[1].color(), packed(color));
        assert_eq!(ui.quads[0].corner(0)[0] - ui.quads[1].corner(0)[0], 2.0);
    }

    #[test]
    fn obfuscated_text_keeps_its_width() {
        let mut ui = ui();
        let style = TextStyle {
            obfuscated: true,
            ..TextStyle::default()
        };
        for _ in 0..20 {
            let width = ui.mc_text(0.0, 0.0, "a b", 8.0, WHITE, style);
            assert_eq!(width, 3.0 + 4.0 + 3.0);
        }
    }

    #[test]
    fn missing_characters_draw_the_box() {
        let mut ui = ui();
        let width = ui.mc_text(0.0, 0.0, "z", 8.0, WHITE, TextStyle::default());
        assert_eq!(width, 6.0);
        assert_eq!(ui.quad_count(), 1);
    }

    /// 'r' is red with a white middle and half clear below, 'w' is white; both 8 wide.
    fn colored_font() -> Arc<McFont> {
        let mut rgba = Vec::new();
        for y in 0..8 {
            for x in 0..16 {
                let middle = (2..6).contains(&x) && (2..6).contains(&y);
                let color = if x >= 8 || middle {
                    [255; 3]
                } else {
                    [255, 0, 0]
                };
                rgba.extend(color);
                rgba.push(if y < 6 || x >= 8 { 255 } else { 128 });
            }
        }
        let (width, height) = (16, 8);
        let png = encode_png(&Image {
            width,
            height,
            rgba,
        });
        let png = png.unwrap();
        let json = br#"{"providers":[
            {"type":"bitmap","file":"t:f.png","ascent":7,"chars":["rw"]}]}"#;
        let mut read = move |path: &str| match path {
            "assets/t/font/default.json" => Some(json.to_vec()),
            "assets/t/textures/f.png" => Some(png.clone()),
            _ => None,
        };
        Arc::new(McFont::load_font("t:default", &mut read, FilterOptions::default()).unwrap())
    }

    /// `1.21.11-shots-fonts`, frame `chat_colour`: the picture is multiplied with the text's colour,
    /// also in the shadow, twice in bold and slanted in italics.
    #[test]
    fn a_coloured_picture_is_drawn_like_a_letter() {
        let mut ui = ui();
        ui.set_mc_font(Some(colored_font()));
        let style = TextStyle {
            bold: true,
            shadow: true,
            ..TextStyle::default()
        };
        let yellow = [1.0, 1.0, 0.0, 1.0];
        assert_eq!(ui.mc_text(0.0, 0.0, "r", 8.0, yellow, style), 10.0);
        let packed = |color| quad::unpack_color(pack_color(color));
        let dark = packed([0.25, 0.25, 0.0, 1.0]);
        let drawn: Vec<_> = ui.quads.iter().map(|q| (q.kind(), q.color())).collect();
        let pair = |color| [(quad::COLOR_TEXT, color); 2];
        assert_eq!(drawn, [pair(dark), pair(packed(yellow))].concat());
        ui.mc_text(0.0, 0.0, "w", 8.0, WHITE, TextStyle::default());
        assert_eq!(ui.quads[4].kind(), quad::TEXT, "a white letter");
    }

    #[test]
    fn coloured_pictures_take_memory_when_they_are_drawn() {
        let mut ui = ui();
        ui.set_mc_font(Some(colored_font()));
        assert_eq!(ui.colored.waiting(), 0);
        for _ in 0..3 {
            ui.mc_text(0.0, 0.0, "rr", 8.0, WHITE, TextStyle::default());
        }
        assert_eq!(ui.colored.waiting(), 1);
    }

    /// `hud` has an 'a' of its own.
    fn ui_with_named_fonts() -> Ui {
        let json = |c: &str, advance: u32| {
            let space = format!(r#"{{"type":"space","advances":{{"{c}":{advance}}}}}"#);
            Some(format!(r#"{{"providers":[{space}]}}"#).into_bytes())
        };
        let mut read = |path: &str| match path {
            "assets/minecraft/font/default.json" => json(" ", 4),
            "assets/minecraft/font/hud.json" => json("a", 30),
            _ => None,
        };
        let (_, fonts) = NamedFonts::load(
            &["minecraft:hud".into()],
            FilterOptions::default(),
            &mut read,
        );
        let mut ui = ui();
        ui.set_named_fonts(Arc::new(fonts));
        ui
    }

    #[test]
    fn a_named_font_takes_the_place_of_the_game_font_for_one_text() {
        let mut ui = ui_with_named_fonts();
        let width = |ui: &mut Ui, id| ui.in_font(id, |ui| ui.text_width("a", 8.0, Weight::Regular));
        assert_eq!(width(&mut ui, Some("minecraft:hud")), 30.0);
        assert_eq!(width(&mut ui, None), 3.0);
        assert_eq!(width(&mut ui, Some("minecraft:none")), 6.0, "a box");
        assert_eq!(width(&mut ui, Some("minecraft:hud")), 30.0);
        assert_eq!(ui.text_width("a", 8.0, Weight::Regular), 3.0);
        ui.set_mc_font(None);
        let interface = ui.text_width("a", 8.0, Weight::Regular);
        assert_eq!(width(&mut ui, Some("minecraft:hud")), interface);
    }

    /// `1.21.11-shots-fonts`, frame `chat_objects`: the lines "Bold" and "Slant".
    #[test]
    fn an_object_is_drawn_once_and_upright() {
        let mut ui = ui_with_named_fonts();
        let picture = |side: u32| Image {
            width: side,
            height: side,
            rgba: vec![90; (side * side * 4) as usize],
        };
        let style = TextStyle {
            bold: true,
            italic: true,
            ..TextStyle::default()
        };
        let draw = |ui: &mut Ui| {
            let before = ui.quads.len();
            let width = ui.in_font(Some("\0stone"), |ui| {
                ui.mc_text(0.0, 0.0, "\u{fffc}", 8.0, WHITE, style)
            });
            let corners = ui.quads[before..]
                .iter()
                .map(|quad| [quad.corner(0), quad.corner(2)]);
            (width, corners.collect::<Vec<_>>())
        };
        assert_eq!(draw(&mut ui), (9.0, vec![]), "it has no picture yet");
        ui.named_fonts.set_object("\0stone", &picture(16));
        let (width, corners) = draw(&mut ui);
        assert_eq!(width, 9.0);
        assert_eq!(corners, [[[0.0, -2.0], [16.0, 14.0]]], "at scale 2");
        let waiting = ui.colored.waiting();
        draw(&mut ui);
        assert_eq!(ui.colored.waiting(), waiting);
        ui.named_fonts.set_object("\0stone", &picture(8));
        draw(&mut ui);
        assert_eq!(ui.colored.waiting(), waiting + 1, "the new picture");
    }

    #[test]
    fn a_full_atlas_forgets_the_glyphs_of_every_font() {
        let mut ui = ui_with_named_fonts();
        let boxes = |ui: &mut Ui| {
            ui.in_font(Some("minecraft:none"), |ui| {
                ui.mc_text(0.0, 0.0, "x", 8.0, WHITE, TextStyle::default())
            });
            ui.shelf_x
        };
        let packed = boxes(&mut ui);
        assert_eq!(boxes(&mut ui), packed);
        ui.in_font(Some("minecraft:hud"), |ui| ui.reset_atlas());
        assert!(ui.shelf_x < packed);
        let glyphs = ui.shelf_x;
        let packed = boxes(&mut ui);
        assert!(packed > glyphs, "the box is packed again");
        ui.mc_text(0.0, 0.0, "a", 8.0, WHITE, TextStyle::default());
        assert!(ui.shelf_x > packed, "the game font too");
    }

    /// `1.21.11-shots-fonts`, frame `chat_more`: "Bold" in the font `uniform`.
    #[test]
    fn fine_letters_are_half_as_bold() {
        let mut out = std::io::Cursor::new(Vec::new());
        let mut zip = zip::ZipWriter::new(&mut out);
        zip.start_file("a.hex", zip::write::SimpleFileOptions::default())
            .unwrap();
        let line = format!("0041:{}", "FC".repeat(16));
        std::io::Write::write_all(&mut zip, line.as_bytes()).unwrap();
        zip.finish().unwrap();
        let json = br#"{"providers":[{"type":"unihex","hex_file":"t:u.zip"}]}"#;
        let mut read = |path: &str| match path {
            "assets/t/font/default.json" => Some(json.to_vec()),
            "assets/t/u.zip" => Some(out.get_ref().clone()),
            _ => None,
        };
        let font = McFont::load_font("t:default", &mut read, FilterOptions::default());
        let mut ui = ui();
        ui.set_mc_font(font.map(Arc::new));
        let style = TextStyle {
            bold: true,
            ..TextStyle::default()
        };
        assert_eq!(ui.mc_text_width("A", 8.0, style), 4.5);
        assert_eq!(ui.mc_text(0.0, 0.0, "A", 8.0, WHITE, style), 4.5);
        let [first, second] = [0, 1].map(|index| ui.quads[index].corner(0)[0]);
        assert_eq!(second - first, 1.0, "half a GUI pixel at scale 2");
    }

    #[test]
    fn size_picks_a_whole_multiple_of_the_font() {
        assert_eq!(mc_factor(8.0), 1.0);
        assert_eq!(mc_factor(10.0), 1.0);
        assert_eq!(mc_factor(16.0), 2.0);
        assert_eq!(mc_factor(0.0), 1.0);
        assert_eq!(mc_factor(f32::NAN), 1.0);
    }

    #[test]
    fn text_goes_through_the_game_font_once_installed() {
        let mut ui = ui();
        assert_eq!(ui.text_width("ab", 8.0, Weight::Regular), 6.0);
        assert_eq!(ui.text_width("ab", 8.0, Weight::SemiBold), 8.0);
        assert_eq!(ui.line_height(8.0), 8.0);
        assert_eq!(ui.cap_middle(10.0, 8.0, Weight::Regular), 13.5);
        ui.text(0.0, 0.0, "ab", 8.0, Weight::Regular, WHITE);
        assert_eq!(ui.quad_count(), 2);
        ui.set_mc_font(None);
        assert!(!ui.has_mc_font());
    }

    #[test]
    fn glyphs_are_packed_once() {
        let mut ui = ui();
        let before = ui.shelf_x;
        ui.mc_text(0.0, 0.0, "abcabc", 8.0, WHITE, TextStyle::default());
        assert_eq!(ui.shelf_x, before, "installing packed every glyph already");
    }

    /// `cargo test --release -p mako-render --lib text_frame_cost -- --ignored --nocapture`
    #[test]
    #[ignore = "timing only"]
    fn text_frame_cost() {
        let line = "Chunk: 12 4 -3 in 0 0 0 [Client Light: 15 (15 sky, 0 block)] abcabc";
        let frame = |ui: &mut Ui| {
            ui.begin(1920, 1080, 3.0);
            // F3 open: 40 lines measured and drawn; full chat: 100 lines.
            for row in 0..140 {
                let y = row as f32 * 9.0 % 300.0;
                let w = ui.text_width(line, 8.0, Weight::Regular);
                ui.rect(1.0, y, w, 9.0, WHITE, 0.0);
                ui.text(2.0, y, line, 8.0, Weight::Regular, WHITE);
            }
        };
        for (label, mc) in [("ttf stand-in", false), ("game font", true)] {
            let mut ui = Ui::new();
            if mc {
                ui.set_mc_font(Some(font()));
            }
            ui.begin(1920, 1080, 3.0);
            for _ in 0..50 {
                frame(&mut ui);
            }
            let start = std::time::Instant::now();
            let runs = 2000;
            for _ in 0..runs {
                frame(&mut ui);
            }
            let us = start.elapsed().as_secs_f64() * 1e6 / f64::from(runs);
            println!("{label}: {us:.1} us per frame, {} quads", ui.quad_count());
        }
    }
}
