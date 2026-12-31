use std::time::Instant;

use mako_protocol::codec::Position;
use mako_protocol::play::ClientPacket;
use mako_protocol::play::serverbound::UpdateSign;
use mako_render::{Ui, rgb};

use crate::font::BitmapFont;
use crate::widgets::{BUTTON_H, Rect};

pub const MAX_LINE_WIDTH: f32 = 90.0;
const LINES: usize = 4;
const BOARD_W: f32 = 93.75;
const BOARD_H: f32 = 46.875;
const BOARD_TOP: f32 = 68.359_375;
const POST_W: f32 = 7.8125;
const POST_H: f32 = 54.6875;
const LINE_SPACING: f32 = 10.0;
const TEXT_ORIGIN: f32 = 91.796_875;
const TEXT_SCALE: f32 = 1.041_666_7;
const BLINK_MILLIS: u128 = 300;
const BOARD_FRONT: [f32; 4] = [2.0, 2.0, 24.0, 12.0];
const POST_FRONT: [f32; 4] = [2.0, 16.0, 2.0, 14.0];
const WHITE: [f32; 4] = [1.0; 4];
const SECTION_SIGN: char = '\u{a7}';

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignEdit {
    pub position: [i32; 3],
    pub lines: [String; LINES],
    pub line: usize,
    pub standing: bool,
    opened: Instant,
}

impl SignEdit {
    pub fn new(position: [i32; 3], lines: [String; LINES], standing: bool, now: Instant) -> Self {
        Self {
            position,
            lines,
            line: 0,
            standing,
            opened: now,
        }
    }

    pub fn type_text(&mut self, font: &BitmapFont, text: &str) {
        for c in text.chars().filter(|&c| allowed(c)) {
            let line = &mut self.lines[self.line];
            line.push(c);
            if font.width(line) > MAX_LINE_WIDTH {
                line.pop();
            }
        }
    }

    pub fn backspace(&mut self) {
        self.lines[self.line].pop();
    }

    pub fn up(&mut self) {
        self.line = (self.line + LINES - 1) % LINES;
    }

    pub fn down(&mut self) {
        self.line = (self.line + 1) % LINES;
    }

    pub fn packet(&self) -> ClientPacket {
        ClientPacket::UpdateSign(UpdateSign {
            position: Position {
                x: self.position[0],
                y: self.position[1],
                z: self.position[2],
            },
            lines: std::array::from_fn(|i| json_line(&self.lines[i])),
        })
    }

    fn cursor_on(&self, now: Instant) -> bool {
        (now.saturating_duration_since(self.opened).as_millis() / BLINK_MILLIS).is_multiple_of(2)
    }

    pub fn done_button((w, h): (f32, f32)) -> Rect {
        Rect::new(
            (w / 2.0).floor() - 100.0,
            (h / 4.0).floor() + 120.0,
            200.0,
            BUTTON_H,
        )
    }

    pub fn draw(&self, ui: &mut Ui, font: &BitmapFont, size: (f32, f32), now: Instant) {
        let cx = (size.0 / 2.0).floor();
        let (sheet_x, sheet_y) = mako_assets::SIGN_TEXTURE_AT;
        let at = |part: [f32; 4]| {
            [
                sheet_x as f32 + part[0],
                sheet_y as f32 + part[1],
                part[2],
                part[3],
            ]
        };
        if self.standing {
            ui.sprite(
                cx - POST_W / 2.0,
                BOARD_TOP + BOARD_H,
                POST_W,
                POST_H,
                at(POST_FRONT),
                WHITE,
            );
        }
        ui.sprite(
            cx - BOARD_W / 2.0,
            BOARD_TOP,
            BOARD_W,
            BOARD_H,
            at(BOARD_FRONT),
            WHITE,
        );
        let first = TEXT_ORIGIN - LINE_SPACING * LINES as f32 / 2.0;
        let cursor = self.cursor_on(now);
        let start = ui.vertex_count();
        for (index, text) in self.lines.iter().enumerate() {
            let y = first + index as f32 * LINE_SPACING;
            if index == self.line {
                ui.typing_at(cx - BOARD_W / 2.0, y, BOARD_W, LINE_SPACING);
            }
            let shown = if index == self.line && cursor {
                format!("> {text} <")
            } else {
                text.clone()
            };
            let x = cx - (font.width(&shown) / 2.0).floor();
            font.draw_flat(ui, x, y, &shown, rgb(0));
        }
        ui.scale_since(start, (cx, TEXT_ORIGIN), (TEXT_SCALE, TEXT_SCALE));
    }
}

fn allowed(c: char) -> bool {
    c >= ' ' && c != '\u{7f}' && c != SECTION_SIGN
}

pub fn json_line(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{8}' => out.push_str("\\b"),
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\u{c}' => out.push_str("\\f"),
            '\r' => out.push_str("\\r"),
            '<' | '>' | '&' | '=' | '\'' | '\u{2028}' | '\u{2029}' => {
                out.push_str(&format!("\\u{:04x}", c as u32));
            }
            c if c < ' ' => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn edit() -> SignEdit {
        SignEdit::new([1, 64, -2], Default::default(), true, Instant::now())
    }

    fn font() -> BitmapFont {
        BitmapFont::from_atlas(&[])
    }

    #[test]
    fn a_standing_sign_draws_one_more_quad_for_its_post() {
        let now = Instant::now();
        let vertices = |standing: bool| {
            let mut sign = edit();
            sign.standing = standing;
            let mut ui = Ui::new();
            ui.begin(640, 480, 1.0);
            sign.draw(&mut ui, &font(), (320.0, 240.0), now);
            ui.vertex_count()
        };
        assert_eq!(vertices(true), vertices(false) + 4);
    }

    #[test]
    fn a_line_stops_growing_at_the_vanilla_width() {
        let mut sign = edit();
        sign.type_text(&font(), &"a".repeat(40));
        assert_eq!(font().width(&sign.lines[0]), 90.0);
        assert_eq!(sign.lines[0].len(), 18);
        sign.type_text(&font(), "b");
        assert_eq!(sign.lines[0].len(), 18);
    }

    #[test]
    fn control_and_section_characters_are_dropped() {
        let mut sign = edit();
        sign.type_text(&font(), "a\n\u{a7}b\u{7f}\tc");
        assert_eq!(sign.lines[0], "abc");
    }

    #[test]
    fn up_and_down_wrap_around_the_four_lines() {
        let mut sign = edit();
        sign.up();
        assert_eq!(sign.line, 3);
        sign.down();
        sign.down();
        assert_eq!(sign.line, 1);
        sign.type_text(&font(), "x");
        sign.backspace();
        sign.backspace();
        assert_eq!(sign.lines[1], "");
    }

    #[test]
    fn lines_are_sent_as_json_strings() {
        let mut sign = edit();
        sign.type_text(&font(), "Hi \"you\"");
        sign.down();
        sign.type_text(&font(), "a<b>&c='d'\\");
        let ClientPacket::UpdateSign(packet) = sign.packet() else {
            panic!("expected Update Sign");
        };
        assert_eq!(packet.position, Position { x: 1, y: 64, z: -2 });
        assert_eq!(packet.lines[0], "\"Hi \\\"you\\\"\"");
        assert_eq!(
            packet.lines[1],
            "\"a\\u003cb\\u003e\\u0026c\\u003d\\u0027d\\u0027\\\\\""
        );
        assert_eq!(packet.lines[2], "\"\"");
        assert_eq!(packet.lines[3], "\"\"");
    }

    #[test]
    fn json_lines_escape_control_characters() {
        assert_eq!(json_line("\u{1}\u{8}\u{c}"), "\"\\u0001\\b\\f\"");
        assert_eq!(json_line("\u{e9}"), "\"\u{e9}\"");
    }

    #[test]
    fn the_packet_bytes_match_the_wire_format() {
        let mut sign = edit();
        sign.type_text(&font(), "A");
        let bytes = sign.packet().encode().unwrap();
        assert_eq!(bytes[0], 0x12);
        let tail = &bytes[9..];
        assert_eq!(
            tail,
            [
                3, b'"', b'A', b'"', 2, b'"', b'"', 2, b'"', b'"', 2, b'"', b'"'
            ]
        );
    }
}
