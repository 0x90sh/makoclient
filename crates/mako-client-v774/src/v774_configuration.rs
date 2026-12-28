//! What the 1.21.11 client shows while a server configures it, before the first join and when a
//! proxy moves the player on: "Joining world..." or "Reconfiguring...", and the server's code of
//! conduct. Resource pack questions and dialogs use their own screens on top.
//!
//! Texts and places are those of the real screens (`conduct_accept`, `reconfigure_screen`,
//! `connect_held` in `scenarios/1.21.11-network`, 854x480 at GUI scale 2).

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

use mako_protocol::v774::{ConfigHandler, ConfigRequest};
use mako_render::{Ui, Weight, rgb};

use crate::v774_game::NetMessage;
use crate::v774_game::chunks::GameMessage;
use crate::v774_loading::Label;
use crate::v774_options::{Lang, checkbox_sprite, draw_button, shadowed};
use crate::v774_pack_screen::wrap;
use crate::widgets::Rect;

/// What the thread that joins waits for.
#[derive(Debug)]
pub enum Ready {
    /// The configuration is over.
    Playing,
    /// The server asks the player something first: the game has to show it.
    Asks,
    Failed(mako_protocol::Error),
}

/// Hands the requests of the configuration state to the game.
pub struct Requests {
    pub messages: Sender<GameMessage>,
    pub ready: Sender<Ready>,
}

impl ConfigHandler for Requests {
    fn request(&self, request: ConfigRequest) {
        let asks = matches!(
            request,
            ConfigRequest::PushPack(_)
                | ConfigRequest::CodeOfConduct(_)
                | ConfigRequest::ShowDialog(_)
        );
        let message = NetMessage::Config(Box::new(request));
        let _ = self.messages.send(GameMessage::Net(message));
        if asks {
            let _ = self.ready.send(Ready::Asks);
        }
    }
}

const TEXT: u32 = 0xe0e0e0;
const WHITE: u32 = 0xffffff;
const SIZE: f32 = 8.0;
const LINE_H: f32 = 9.0;
const BUTTON_H: f32 = 20.0;
const CHECKBOX: f32 = 17.0;
/// The parts of the code of conduct screen above and below its text box.
const TITLE_GAP: f32 = 20.0;
const CHECK_GAP: f32 = 20.0;
const BUTTONS_GAP: f32 = 8.0;
const REST: f32 = LINE_H + TITLE_GAP + CHECK_GAP + CHECKBOX + BUTTONS_GAP + BUTTON_H;
/// The way out of a reconfiguration opens after this long (`reconfigure_long`: closed after 595
/// ticks, open after 695).
const LEAVE_AFTER: Duration = Duration::from_secs(30);
/// The text box leaves this much of the screen's width free.
const BOX_MARGIN: f32 = 100.0;
const BOX_PADDING: f32 = 4.0;
/// The text box of a long code of conduct leaves this much of the screen's height free, and the
/// wheel, the thumb and its track are those of the real one (`config_keys/conduct_keys`).
const BOX_FREE: f32 = 100.0;
const BAR_W: f32 = 6.0;
const MIN_THUMB: f32 = 32.0;

struct Conduct {
    text: String,
    checked: bool,
    scroll: Cell<f32>,
    /// Where the cursor last held the scroll bar.
    grabbed: Option<f32>,
    /// The wrapped text and the width it was wrapped for.
    lines: RefCell<(f32, Vec<String>)>,
}

struct Layout {
    title: f32,
    text: Rect,
    /// The height of the whole text with its padding.
    content: f32,
    check: Rect,
    buttons: [Rect; 2],
}

impl Conduct {
    fn layout(&self, (w, h): (f32, f32), check_width: f32) -> Layout {
        let count = self.lines.borrow().1.len().max(1);
        let content = count as f32 * LINE_H + 2.0 * BOX_PADDING;
        let box_h = content.min((h - BOX_FREE).max(LINE_H + 2.0 * BOX_PADDING));
        let title = ((h - REST - box_h) / 2.0).floor().max(0.0);
        let text_y = title + LINE_H + TITLE_GAP;
        let check_y = text_y + box_h + CHECK_GAP;
        let buttons_y = check_y + CHECKBOX + BUTTONS_GAP;
        let left = ((w - 308.0) / 2.0).floor();
        Layout {
            title,
            text: Rect::new((BOX_MARGIN / 2.0).floor(), text_y, w - BOX_MARGIN, box_h),
            content,
            check: Rect::new(
                ((w - check_width) / 2.0).floor(),
                check_y,
                check_width,
                CHECKBOX,
            ),
            buttons: [0.0, 158.0].map(|x| Rect::new(left + x, buttons_y, 150.0, BUTTON_H)),
        }
    }

    fn scroll_to(&self, to: f32, layout: &Layout) {
        let max = (layout.content - layout.text.h).max(0.0);
        self.scroll.set(to.clamp(0.0, max));
    }

    fn draw(&self, ui: &mut Ui, cursor: (f32, f32), lang: &Lang, check_width: &Cell<f32>) {
        let (w, h) = ui.size();
        let tr = |key: &str, english: &'static str| {
            lang.get(key).cloned().unwrap_or_else(|| english.into())
        };
        let inner = w - BOX_MARGIN - 2.0 * BOX_PADDING;
        if self.lines.borrow().0 != inner {
            *self.lines.borrow_mut() = (inner, wrap(ui, &self.text, inner, false));
        }
        let check_text = tr(
            "multiplayer.codeOfConduct.check",
            "Do not notify again for this Code of Conduct",
        );
        check_width.set(CHECKBOX + 4.0 + ui.text_width(&check_text, SIZE, Weight::Regular));
        let layout = self.layout((w, h), check_width.get());

        let title = tr("multiplayer.codeOfConduct.title", "Server Code of Conduct");
        let title_w = ui.text_width(&title, SIZE, Weight::SemiBold);
        let x = ((w - title_w) / 2.0).floor();
        for (offset, colour) in [(1.0, 0x3f3f3f), (0.0, WHITE)] {
            ui.text(
                x + offset,
                layout.title + offset,
                &title,
                SIZE,
                Weight::SemiBold,
                rgb(colour),
            );
        }

        let area = layout.text;
        ui.rect(area.x, area.y, area.w, area.h, rgb(0xa0a0a0), 0.0);
        ui.rect(
            area.x + 1.0,
            area.y + 1.0,
            area.w - 2.0,
            area.h - 2.0,
            rgb(0x000000),
            0.0,
        );
        self.scroll_to(self.scroll.get(), &layout);
        // The text stops at parts of a pixel, the thumb goes by whole ones (`bar_100_down_half`).
        let scroll = self.scroll.get();
        ui.set_clip(Some((
            area.x + 1.0,
            area.y + 1.0,
            area.w - 2.0,
            area.h - 2.0,
        )));
        for (row, line) in self.lines.borrow().1.iter().enumerate() {
            let y = area.y + BOX_PADDING + row as f32 * LINE_H - scroll;
            if y + LINE_H > area.y && y < area.y + area.h {
                shadowed(ui, area.x + BOX_PADDING, y, line, WHITE);
            }
        }
        ui.set_clip(None);
        if layout.content > area.h {
            let x = area.x + area.w;
            let thumb = layout.thumb_h();
            let y = layout.thumb_y(scroll);
            ui.rect(x, area.y, BAR_W, area.h, rgb(0x000000), 0.0);
            ui.rect(x, y, BAR_W, thumb, rgb(0x808080), 0.0);
            ui.rect(x, y, BAR_W - 1.0, thumb - 1.0, rgb(0xc0c0c0), 0.0);
        }

        let check = layout.check;
        if let Some(sprite) = checkbox_sprite(self.checked, check.contains(cursor)) {
            ui.sprite(check.x, check.y, CHECKBOX, CHECKBOX, sprite, rgb(WHITE));
        }
        shadowed(
            ui,
            check.x + CHECKBOX + 4.0,
            check.y + 4.0,
            &check_text,
            WHITE,
        );
        let labels = [
            tr("gui.acknowledge", "Acknowledge"),
            tr("menu.disconnect", "Disconnect"),
        ];
        for (rect, label) in layout.buttons.into_iter().zip(&labels) {
            draw_button(ui, rect, label, true, rect.contains(cursor), TEXT);
        }
    }
}

impl Layout {
    fn thumb_h(&self) -> f32 {
        let view = self.text.h;
        (view * view / self.content)
            .floor()
            .max(MIN_THUMB)
            .min(view - 8.0)
    }

    fn thumb_y(&self, scroll: f32) -> f32 {
        let room = self.text.h - self.thumb_h();
        self.text.y + (scroll.floor() * room / (self.content - self.text.h)).floor()
    }
}

/// What a click on the waiting screen asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    AcceptConduct,
    RefuseConduct,
    Leave,
}

/// The screen between the login and the world.
pub struct Waiting {
    label: Label,
    since: Instant,
    server: String,
    conduct: Option<Conduct>,
    check_width: Cell<f32>,
}

impl Waiting {
    pub fn new(label: Label, server: &str) -> Self {
        Self {
            label,
            since: Instant::now(),
            server: server.to_ascii_lowercase(),
            conduct: None,
            check_width: Cell::new(0.0),
        }
    }

    /// Shows a code of conduct; `true` when the player accepted this text for good before.
    pub fn conduct(&mut self, text: String) -> bool {
        if known_conducts().get(&self.server) == Some(&fingerprint(&text)) {
            return true;
        }
        self.conduct = Some(Conduct {
            text,
            checked: false,
            scroll: Cell::new(0.0),
            grabbed: None,
            lines: RefCell::new((0.0, Vec::new())),
        });
        false
    }

    fn may_leave(&self) -> bool {
        self.label != Label::Reconfiguring || self.since.elapsed() >= LEAVE_AFTER
    }

    fn leave_button(&self, (w, h): (f32, f32)) -> Rect {
        match self.label {
            Label::Joining | Label::Transferring => Rect::new(
                (w / 2.0).floor() - 100.0,
                (h / 4.0).floor() + 132.0,
                200.0,
                BUTTON_H,
            ),
            _ => Rect::new(
                ((w - 150.0) / 2.0).floor(),
                (h / 2.0).floor() + 4.0,
                150.0,
                BUTTON_H,
            ),
        }
    }

    pub fn draw(&self, ui: &mut Ui, cursor: (f32, f32), lang: &Lang) {
        if let Some(conduct) = &self.conduct {
            conduct.draw(ui, cursor, lang, &self.check_width);
            return;
        }
        let rect = self.leave_button(ui.size());
        let (key, english) = match self.label {
            Label::Joining | Label::Transferring => ("gui.cancel", "Cancel"),
            _ => ("menu.disconnect", "Disconnect"),
        };
        let label = lang.get(key).map_or(english, String::as_str);
        draw_button(
            ui,
            rect,
            label,
            self.may_leave(),
            rect.contains(cursor),
            TEXT,
        );
    }

    /// The waiting line gives way to the code of conduct.
    pub fn covers_label(&self) -> bool {
        self.conduct.is_some()
    }

    pub fn press(&mut self, cursor: (f32, f32), size: (f32, f32)) -> Option<Answer> {
        let Some(conduct) = &mut self.conduct else {
            let leaves = self.may_leave() && self.leave_button(size).contains(cursor);
            return leaves.then_some(Answer::Leave);
        };
        let layout = conduct.layout(size, self.check_width.get());
        let area = layout.text;
        let bar = Rect::new(area.x + area.w, area.y, BAR_W, area.h);
        if layout.content > area.h && bar.contains(cursor) {
            conduct.grabbed = Some(cursor.1);
            return None;
        }
        if layout.check.contains(cursor) {
            conduct.checked = !conduct.checked;
            return None;
        }
        let [accept, refuse] = layout.buttons;
        if refuse.contains(cursor) {
            return Some(Answer::RefuseConduct);
        }
        if !accept.contains(cursor) {
            return None;
        }
        if conduct.checked {
            remember_conduct(&self.server, &conduct.text);
        }
        self.conduct = None;
        Some(Answer::AcceptConduct)
    }

    pub fn scroll(&mut self, notches: i32, size: (f32, f32)) {
        if let Some(conduct) = &self.conduct {
            let layout = conduct.layout(size, self.check_width.get());
            let to = conduct.scroll.get() - notches as f32 * LINE_H;
            conduct.scroll_to(to, &layout);
        }
    }

    /// The cursor moved while it holds the scroll bar.
    pub fn drag(&mut self, cursor: (f32, f32), size: (f32, f32)) {
        let Some(conduct) = &mut self.conduct else {
            return;
        };
        let Some(from) = conduct.grabbed else {
            return;
        };
        conduct.grabbed = Some(cursor.1);
        let layout = conduct.layout(size, self.check_width.get());
        let area = layout.text;
        let max = layout.content - area.h;
        let to = if cursor.1 < area.y {
            0.0
        } else if cursor.1 > area.y + area.h {
            max
        } else {
            let per_pixel = (max / (area.h - layout.thumb_h())).max(1.0);
            conduct.scroll.get() + (cursor.1 - from) * per_pixel
        };
        conduct.scroll_to(to, &layout);
    }

    pub fn release(&mut self) {
        if let Some(conduct) = &mut self.conduct {
            conduct.grabbed = None;
        }
    }
}

type Conducts = std::collections::BTreeMap<String, u64>;

fn conducts_path() -> Option<PathBuf> {
    Some(crate::wheel::options_path()?.with_file_name("codes_of_conduct.json"))
}

fn known_conducts() -> Conducts {
    conducts_path()
        .and_then(|path| std::fs::read(path).ok())
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

fn remember_conduct(server: &str, text: &str) {
    let Some(path) = conducts_path() else {
        return;
    };
    let mut known = known_conducts();
    known.insert(server.to_owned(), fingerprint(text));
    let saved = serde_json::to_vec(&known)
        .map_err(std::io::Error::from)
        .and_then(|bytes| std::fs::write(path, bytes));
    if let Err(error) = saved {
        log::warn!("cannot remember the code of conduct: {error}");
    }
}

/// FNV-1a: it has to stay the same from one build to the next.
fn fingerprint(text: &str) -> u64 {
    text.bytes().fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn conduct(lines: usize) -> Conduct {
        Conduct {
            text: vec!["a"; lines].join("\n"),
            checked: false,
            scroll: Cell::new(0.0),
            grabbed: None,
            lines: RefCell::new((0.0, vec!["a".into(); lines])),
        }
    }

    /// `config_keys/conduct_keys`, 40 lines at 427 x 240: the box, the wheel and the thumb.
    #[test]
    fn a_long_code_of_conduct_scrolls_like_the_real_one() {
        let conduct = conduct(40);
        let layout = conduct.layout((427.0, 240.0), 200.0);
        assert_eq!((layout.text.y, layout.text.h), (32.0, 140.0));
        assert_eq!((layout.title, layout.thumb_h()), (3.0, 53.0));
        conduct.scroll_to(45.0, &layout);
        assert_eq!(conduct.scroll.get(), 45.0);
        conduct.scroll_to(900.0, &layout);
        assert_eq!(conduct.scroll.get(), 228.0);
    }

    /// `conduct_bar`, oracle run 52333819458: the thumb short of its limits, at them and beyond.
    #[test]
    fn the_thumb_is_as_high_as_the_real_one() {
        let real = [
            (
                240.0,
                140.0,
                &[(15, 132.0), (16, 128.0), (60, 35.0), (64, 33.0)][..],
            ),
            (240.0, 140.0, &[(66, 32.0), (68, 32.0), (100, 32.0)]),
            (
                330.0,
                230.0,
                &[(25, 222.0), (26, 218.0), (170, 34.0), (190, 32.0)],
            ),
        ];
        for (height, view, thumbs) in real {
            for &(lines, thumb) in thumbs {
                let layout = conduct(lines).layout((427.0, height), 200.0);
                assert_eq!((layout.text.h, layout.thumb_h()), (view, thumb), "{lines}");
            }
        }
        let layout = conduct(14).layout((427.0, 240.0), 200.0);
        assert!(layout.content <= layout.text.h, "14 lines need no bar");
    }

    /// The same run: where the thumb and the first whole line stand after each drag of the bar.
    #[test]
    fn a_dragged_scroll_bar_goes_where_the_real_one_goes() {
        let size = (427.0, 240.0);
        type Drag = (&'static [f32], f32, f32);
        let long: &[Drag] = &[
            (&[50.0, 60.0], 41.0, 37.0),
            (&[60.0, 60.5], 42.0, 33.5),
            (&[60.0, 90.0, 20.0], 32.0, 36.0),
            (&[40.0, 185.0], 140.0, 42.0),
            (&[150.0, 140.0], 129.0, 41.0),
            (&[45.0, 46.0], 131.0, 34.0),
            (&[45.0, 45.0], 131.0, 34.0),
        ];
        let short: &[Drag] = &[(&[50.0, 51.0], 34.0, 35.0), (&[51.0, 52.5], 37.0, 33.5)];
        for (lines, drags) in [(100, long), (15, short)] {
            let mut waiting = Waiting::new(Label::Joining, "");
            waiting.conduct = Some(conduct(lines));
            for (points, thumb, text) in drags {
                assert_eq!(waiting.press((380.0, points[0]), size), None);
                for y in &points[1..] {
                    waiting.drag((380.0, *y), size);
                }
                waiting.release();
                let conduct = waiting.conduct.as_ref().unwrap();
                let layout = conduct.layout(size, 0.0);
                let scroll = conduct.scroll.get();
                assert_eq!(layout.thumb_y(scroll), *thumb, "{lines} lines, {points:?}");
                // Lines are 9 apart, and one shows on the row of pixels nearest to its top.
                let off = (layout.text.y + BOX_PADDING - scroll - text).rem_euclid(LINE_H);
                assert!(
                    off.min(LINE_H - off) <= 0.25,
                    "{lines} lines, {points:?}: {off}"
                );
            }
        }
    }
}
