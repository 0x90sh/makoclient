//! What the demo's Game Event 5 shows. A normal server has no demo, but plugins send the event: a
//! window about the demo mode and four lines for the chat.
//!
//! The texts are the player's own language file, the window is `gui/demo_background.png`. Values and
//! places are measured on the real client (server stream run 52213626649, `demo_*`).

use std::collections::HashMap;

use mako_assets::Image;
use mako_protocol::v774::play::clientbound::GameEvent;
use mako_render::{Ui, Weight, rgb};

use crate::keybinds::{Action, KeyBinds};
use crate::v774_chat::{FlatSpan, coded_spans, wrap_spans};
use crate::v774_credits::{Tile, tiles};
use crate::v774_key_names::bind_name;
use crate::v774_options::{compose, draw_button};
use crate::v774_server_hud::draw_spans;
use crate::widgets::Rect;

type Lang = HashMap<String, String>;

const DEMO: u8 = 5;
const WINDOW: (f32, f32) = (248.0, 166.0);
/// The picture is this wide and the window a part of it, drawn in pieces of an icon's size.
const PICTURE: u32 = 256;
const PIECE: u32 = 128;
/// The first text's place in the window, and the lines under it.
const TITLE: (f32, f32) = (10.0, 8.0);
const FIRST_LINE: f32 = 20.0;
const LINE: f32 = 12.0;
const LAST_TEXT: f32 = 88.0;
const LAST_LINE: f32 = 9.0;
/// 109 letters i, each 2 wide, stand in one row, 110 don't, and neither do 73 letters l of 3 (server
/// stream run 52332569687).
const WRAP: f32 = 218.0;
const BUTTON: (f32, f32) = (114.0, 20.0);
const BUTTON_ROW: f32 = 46.0;
const DARK: u32 = 0x1f1f1f;
const GREY: u32 = 0x4e4e4e;
const WHITE: u32 = 0xffffff;

const MOVEMENT: [Action; 4] = [Action::Forward, Action::Left, Action::Back, Action::Right];

fn line(lang: &Lang, key: &str, english: &str, binds: &KeyBinds, keys: &[Action]) -> String {
    let names: Vec<String> = keys
        .iter()
        .map(|action| bind_name(binds.get(*action), lang))
        .collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let mut out = String::new();
    let pattern = lang.get(key).map_or(english, String::as_str);
    compose(&mut out, pattern, &names);
    out
}

/// Whether the event opens the window.
pub fn opens(event: &GameEvent) -> bool {
    event.reason == DEMO && event.value == 0.0
}

/// The line the event writes into the chat.
pub fn hint(event: &GameEvent, lang: &Lang, binds: &KeyBinds) -> Option<String> {
    if event.reason != DEMO {
        return None;
    }
    let (key, english, keys): (_, _, &[Action]) = match event.value as i32 {
        101 => (
            "demo.help.movement",
            "Use the %1$s, %2$s, %3$s, %4$s keys and the mouse to move around",
            &MOVEMENT,
        ),
        102 => (
            "demo.help.jump",
            "Jump by pressing the %1$s key",
            &[Action::Jump],
        ),
        103 => (
            "demo.help.inventory",
            "Use the %1$s key to open your inventory",
            &[Action::Inventory],
        ),
        104 => (
            "demo.day.6",
            "You have passed your fifth day. Use %s to save a screenshot of your creation.",
            &[Action::Screenshot],
        ),
        _ => return None,
    };
    Some(line(lang, key, english, binds, keys))
}

fn window(picture: &Image) -> Vec<Tile> {
    let finer = picture.width / PICTURE;
    if !matches!(finer, 1 | 2) || picture.width != picture.height {
        return Vec::new();
    }
    let rows = WINDOW.1 as u32 * finer;
    tiles(picture, "demo", PIECE, rows, (PIECE / finer) as f32)
}

pub struct DemoScreen {
    window: Vec<Tile>,
    lines: [String; 5],
    about: String,
    wrapped: Vec<Vec<FlatSpan>>,
    labels: [String; 2],
}

impl DemoScreen {
    /// `picture` is `gui/demo_background.png`.
    pub fn new(lang: &Lang, binds: &KeyBinds, picture: Option<&Image>) -> Self {
        let text = |key, english, keys| line(lang, key, english, binds, keys);
        Self {
            window: picture.map_or_else(Vec::new, window),
            lines: [
                text("demo.help.title", "Minecraft Demo Mode", &[]),
                text(
                    "demo.help.movementShort",
                    "Move by pressing the %1$s, %2$s, %3$s, %4$s keys",
                    &MOVEMENT,
                ),
                text(
                    "demo.help.movementMouse",
                    "Look around using the mouse",
                    &[],
                ),
                text(
                    "demo.help.jump",
                    "Jump by pressing the %1$s key",
                    &[Action::Jump],
                ),
                text(
                    "demo.help.inventory",
                    "Use the %1$s key to open your inventory",
                    &[Action::Inventory],
                ),
            ],
            about: text(
                "demo.help.fullWrapped",
                "This demo will last 5 in-game days (about 1 hour and 40 minutes of real time). \
                 Check the advancements for hints! Have fun!",
                &[],
            ),
            wrapped: Vec::new(),
            labels: [
                text("demo.help.buy", "Purchase Now!", &[]),
                text("demo.help.later", "Continue Playing!", &[]),
            ],
        }
    }

    pub fn resolve_icons(&mut self, resolve: &mut dyn FnMut(&str, &Image) -> Option<u16>) {
        for tile in &mut self.window {
            tile.resolve(resolve);
        }
    }

    /// Purchase Now! and Continue Playing!
    fn buttons((w, h): (f32, f32)) -> [Rect; 2] {
        let middle = (w / 2.0).floor();
        let y = (h / 2.0).floor() + BUTTON_ROW;
        [middle - 2.0 - BUTTON.0, middle + 2.0].map(|x| Rect::new(x, y, BUTTON.0, BUTTON.1))
    }

    /// Whether a click there closes the window. Purchase Now! opens a web page in the real client;
    /// here it does nothing yet.
    pub fn closes(cursor: (f32, f32), size: (f32, f32)) -> bool {
        Self::buttons(size)[1].contains(cursor)
    }

    pub fn draw(&mut self, ui: &mut Ui, cursor: (f32, f32)) {
        let (w, h) = ui.size();
        crate::v774_pause::Pause::draw_shade(ui);
        let x = ((w - WINDOW.0) / 2.0).floor();
        let y = ((h - WINDOW.1) / 2.0).floor();
        if self.window.is_empty() {
            ui.rect(x, y, WINDOW.0, WINDOW.1, rgb(0xc6c6c6), 0.0);
        }
        for tile in &self.window {
            if let Some(slot) = tile.slot {
                let at = (x + tile.at.0, y + tile.at.1);
                ui.icon(at.0, at.1, tile.size, tile.size, slot, rgb(WHITE));
            }
        }
        let left = x + TITLE.0;
        for (row, line) in self.lines.iter().enumerate() {
            let (top, color) = match row {
                0 => (TITLE.1, DARK),
                _ => (FIRST_LINE + LINE * (row - 1) as f32, GREY),
            };
            ui.text(left, y + top, line, 8.0, Weight::Regular, rgb(color));
        }
        if self.wrapped.is_empty() {
            let mut spans = coded_spans(&self.about);
            for span in &mut spans {
                span.color = DARK;
            }
            self.wrapped = wrap_spans(ui, &spans, WRAP);
        }
        for (row, spans) in self.wrapped.iter().enumerate() {
            let top = y + LAST_TEXT + LAST_LINE * row as f32;
            draw_spans(ui, (left, top), spans, 1.0, false);
        }
        for (rect, label) in Self::buttons((w, h)).into_iter().zip(&self.labels) {
            draw_button(ui, rect, label, true, rect.contains(cursor), WHITE);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The four lines of the real chat (run 52213626649).
    #[test]
    fn the_hints_name_the_keys() {
        let (lang, binds) = (Lang::new(), KeyBinds::default());
        let said = |value| hint(&GameEvent { reason: 5, value }, &lang, &binds);
        for (value, line) in [
            (
                101.0,
                "Use the W, A, S, D keys and the mouse to move around",
            ),
            (102.0, "Jump by pressing the Space key"),
            (103.0, "Use the E key to open your inventory"),
            (
                104.0,
                "You have passed your fifth day. Use F2 to save a screenshot of your creation.",
            ),
        ] {
            assert_eq!(said(value).as_deref(), Some(line));
        }
        assert_eq!(said(0.0), None);
        assert_eq!(said(f32::NAN), None);
        let other = GameEvent {
            reason: 4,
            value: 101.0,
        };
        assert_eq!(hint(&other, &lang, &binds), None);
    }

    #[test]
    fn the_window_is_cut_from_pictures_of_both_sizes() {
        for (size, pieces, last) in [(256, 4, 128.0), (512, 16, 192.0)] {
            let picture = Image {
                width: size,
                height: size,
                rgba: vec![255; (size * size * 4) as usize],
            };
            let cut = window(&picture);
            assert_eq!(cut.len(), pieces);
            assert_eq!(cut.last().map(|tile| tile.at), Some((last, last)));
        }
        let odd = Image {
            width: 300,
            height: 256,
            rgba: vec![255; 300 * 256 * 4],
        };
        assert!(window(&odd).is_empty());
    }

    #[test]
    fn only_continue_playing_closes_the_window() {
        let size = (427.0, 240.0);
        assert!(DemoScreen::closes((215.0, 166.0), size));
        assert!(DemoScreen::closes((328.0, 185.0), size));
        assert!(!DemoScreen::closes((211.5, 170.0), size));
        assert!(!DemoScreen::closes((100.0, 170.0), size));
    }
}
