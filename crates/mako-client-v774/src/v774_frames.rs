//! What the menus stand on: their backgrounds, lines, tabs, scroll bars, text fields and tooltips,
//! drawn from the pictures of the game or a resource pack.
//!
//! Where the pictures lie and how they repeat was measured with a pack of our own whose every pixel
//! has a mark (oracle run 52213741627: `40_screen_pause`, `43_screen_language`,
//! `45_screen_keybinds`, `67_options_video`, `84_stats_b`); all of it matches to the pixel.

use std::cell::Cell;

use mako_render::{Picture, Ui, rgb, rgba};

use crate::v774_containers::{Background, ContainerTextures, Sprite};
use crate::widgets::Rect;

/// Backgrounds repeat every 32 pixels, the one behind the tabs every 16.
const TILE: f32 = 32.0;
const TAB_TILE: f32 = 16.0;
/// The separators are 32 by 2.
const LINE_H: f32 = 2.0;
/// The tooltip's pictures reach this far over its box; the game's own are clear there.
const TOOLTIP_MARGIN: f32 = 8.0;
/// Alpha of the game's own backgrounds and lines, for when there are no pictures. Eight real menus
/// of oracle run 52215333049 have 0.245 to 0.254, against the same sky beside the tabs of the
/// Statistics page, where nothing lies over it.
pub const SHADE: f32 = 64.0 / 255.0;
const LIST_SHADE: f32 = 112.0 / 255.0;
const LINE_LIGHT: f32 = 51.0 / 255.0;
const LINE_DARK: f32 = 191.0 / 255.0;

/// A picture that is repeated. The game's own have one colour in each row, or in all of the
/// picture; those are drawn in one piece.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Ground {
    src: [f32; 4],
    same_across: bool,
    same_down: bool,
}

/// Over a world the menus have pictures of their own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Behind {
    World,
    Title,
}

#[derive(Debug, Clone, Copy)]
pub struct Frames {
    /// Each for the title screen's menus and for those over a world.
    menu: [Option<Ground>; 2],
    list: [Option<Ground>; 2],
    header: [Option<Ground>; 2],
    footer: [Option<Ground>; 2],
    tabs: Option<Ground>,
    /// `widget/tab`, `tab_highlighted`, `tab_selected`, `tab_selected_highlighted`.
    tab: [Option<[f32; 4]>; 4],
    scroller: Option<[[f32; 4]; 2]>,
    field: Option<[[f32; 4]; 2]>,
    tooltip: Option<[[f32; 4]; 2]>,
}

thread_local! {
    /// Set by the game every frame; without it the frames are drawn from rectangles.
    static FRAMES: Cell<Option<Frames>> = const { Cell::new(None) };
}

pub fn set(frames: Option<Frames>) {
    FRAMES.set(frames);
}

impl Ground {
    fn new(picture: &Picture) -> Self {
        let image = &picture.image;
        let width = image.width as usize;
        let (pixels, _) = image.rgba.as_chunks::<4>();
        let mut rows = pixels.chunks_exact(width.max(1));
        let first = rows.clone().next().unwrap_or_default();
        Self {
            src: picture.place.map(|v| v as f32),
            same_across: pixels
                .chunks_exact(width.max(1))
                .all(|row| row.iter().all(|pixel| *pixel == row[0])),
            same_down: rows.all(|row| row == first),
        }
    }

    /// Repeats the picture over `area`; its corner lies at `from` and every `tile` after it.
    fn draw(&self, ui: &mut Ui, area: Rect, tile: (f32, f32), from: (f32, f32)) {
        let [u, v, w, h] = self.src;
        let columns = steps((area.x, area.w), tile.0, from.0, self.same_across);
        for (y, high, above) in steps((area.y, area.h), tile.1, from.1, self.same_down) {
            for (x, wide, before) in columns.clone() {
                let across = |part: f32| {
                    if self.same_across {
                        w
                    } else {
                        part / tile.0 * w
                    }
                };
                let down = |part: f32| if self.same_down { h } else { part / tile.1 * h };
                let (left, top) = (before / tile.0 * w, above / tile.1 * h);
                let part = [u + left, v + top, across(wide), down(high)];
                ui.sprite(x, y, wide, high, part, rgb(0xffffff));
            }
        }
    }
}

/// The pieces of one side: where each starts, how long it is, and how much of the tile lies before.
fn steps(
    (start, length): (f32, f32),
    tile: f32,
    from: f32,
    same: bool,
) -> impl Iterator<Item = (f32, f32, f32)> + Clone {
    let end = start + length;
    let mut next = start;
    std::iter::from_fn(move || {
        if next >= end {
            return None;
        }
        let at = next;
        let before = if same {
            0.0
        } else {
            (at - from).rem_euclid(tile)
        };
        next = if same {
            end
        } else {
            (at + tile - before).min(end)
        };
        Some((at, next - at, before))
    })
}

impl Frames {
    pub fn new(textures: &ContainerTextures) -> Self {
        let ground = |sheet: Background| {
            let src = textures.sheet(sheet)?;
            let mut pictures = textures.pictures().iter();
            pictures
                .find(|picture| picture.place.map(|v| v as f32) == src)
                .map(Ground::new)
        };
        let pair = |first, second| textures.sprite(first).zip(textures.sprite(second));
        let two = |first, second| pair(first, second).map(|(a, b)| [a, b]);
        Self {
            menu: [Background::MenuBackground, Background::WorldMenu].map(ground),
            list: [Background::MenuList, Background::WorldMenuList].map(ground),
            header: [Background::HeaderLine, Background::WorldHeaderLine].map(ground),
            footer: [Background::FooterLine, Background::WorldFooterLine].map(ground),
            tabs: ground(Background::TabHeader),
            tab: [
                Sprite::WidgetTab,
                Sprite::WidgetTabHighlighted,
                Sprite::WidgetTabSelected,
                Sprite::WidgetTabSelectedHighlighted,
            ]
            .map(|sprite| textures.sprite(sprite)),
            scroller: two(Sprite::ScrollTrack, Sprite::ScrollThumb),
            field: two(Sprite::TextField, Sprite::TextFieldHighlighted),
            tooltip: two(Sprite::TooltipBackground, Sprite::TooltipFrame),
        }
    }
}

fn frames<T>(pick: impl FnOnce(Frames) -> Option<T>) -> Option<T> {
    FRAMES.get().and_then(pick)
}

fn of(pair: [Option<Ground>; 2], behind: Behind) -> Option<Ground> {
    pair[usize::from(behind == Behind::World)]
}

/// The shade over the panorama or the blurred world.
pub fn menu(ui: &mut Ui, behind: Behind) {
    let (w, h) = ui.size();
    menu_from(ui, behind, 0.0, Rect::new(0.0, 0.0, w, h));
}

/// The same below a tab bar `top` high, where the picture starts anew.
pub fn menu_below(ui: &mut Ui, behind: Behind, top: f32) {
    let (w, h) = ui.size();
    menu_from(ui, behind, top, Rect::new(0.0, top, w, h - top));
}

fn menu_from(ui: &mut Ui, behind: Behind, top: f32, area: Rect) {
    match frames(|frames| of(frames.menu, behind)) {
        Some(ground) => ground.draw(ui, area, (TILE, TILE), (0.0, top)),
        None => ui.rect(area.x, area.y, area.w, area.h, rgba(0, SHADE), 0.0),
    }
}

/// A list's own shade. Its picture moves with the list; without scrolling its corner lies one
/// list's width and height left of and above the window's.
pub fn list(ui: &mut Ui, behind: Behind, area: Rect, scroll: f32) {
    covered_list(ui, behind, area, area.w, scroll);
}

/// The same for a list `width` wide that is not seen as a whole.
pub fn covered_list(ui: &mut Ui, behind: Behind, area: Rect, width: f32, scroll: f32) {
    match frames(|frames| of(frames.list, behind)) {
        Some(ground) => {
            let from = (-width, -(area.h + scroll.floor()));
            ground.draw(ui, area, (TILE, TILE), from);
        }
        None => ui.rect(area.x, area.y, area.w, area.h, rgba(0, LIST_SHADE), 0.0),
    }
}

/// The line above a list, which ends at `y`.
pub fn header_line(ui: &mut Ui, behind: Behind, (x, y, w): (f32, f32, f32)) {
    let area = Rect::new(x, y - LINE_H, w, LINE_H);
    match frames(|frames| of(frames.header, behind)) {
        Some(ground) => ground.draw(ui, area, (TILE, LINE_H), (x, area.y)),
        None => {
            ui.rect(x, area.y, w, 1.0, rgba(0xffffff, LINE_LIGHT), 0.0);
            ui.rect(x, area.y + 1.0, w, 1.0, rgba(0, LINE_DARK), 0.0);
        }
    }
}

/// The line below a list, which starts at `y`.
pub fn footer_line(ui: &mut Ui, behind: Behind, (x, y, w): (f32, f32, f32)) {
    let area = Rect::new(x, y, w, LINE_H);
    match frames(|frames| of(frames.footer, behind)) {
        Some(ground) => ground.draw(ui, area, (TILE, LINE_H), (x, y)),
        None => {
            ui.rect(x, y, w, 1.0, rgba(0, LINE_DARK), 0.0);
            ui.rect(x, y + 1.0, w, 1.0, rgba(0xffffff, LINE_LIGHT), 0.0);
        }
    }
}

/// What lies behind the tabs of a bar from `left` to `right`, and the lines beside them.
pub fn tab_bar(ui: &mut Ui, behind: Behind, (left, right): (f32, f32), height: f32) {
    let w = ui.size().0;
    if let Some(ground) = frames(|frames| frames.tabs) {
        let area = Rect::new(0.0, 0.0, w, height);
        ground.draw(ui, area, (TAB_TILE, TAB_TILE), (0.0, 0.0));
    }
    header_line(ui, behind, (0.0, height, left));
    header_line(ui, behind, (right, height, w - right));
}

/// One tab. The chosen one has the background of the title screen's menus inside, also over a world.
pub fn tab(ui: &mut Ui, rect: Rect, chosen: bool, lit: bool) {
    if let Some(src) = frames(|frames| frames.tab[usize::from(chosen) * 2 + usize::from(lit)]) {
        ui.sprite(rect.x, rect.y, rect.w, rect.h, src, rgb(0xffffff));
    }
    if chosen {
        let inside = Rect::new(rect.x + 2.0, rect.y + 2.0, rect.w - 4.0, rect.h - 2.0);
        match frames(|frames| of(frames.menu, Behind::Title)) {
            Some(ground) => ground.draw(ui, inside, (TILE, TILE), (inside.x, inside.y)),
            None => ui.rect(inside.x, inside.y, inside.w, inside.h, rgba(0, SHADE), 0.0),
        }
    }
}

/// A scroll bar: its track and the handle at `y`, `height` high.
pub fn scroll_bar(ui: &mut Ui, track: Rect, y: f32, height: f32) {
    scroll_track(ui, track);
    match frames(|frames| frames.scroller) {
        Some([_, thumb]) => ui.sprite(track.x, y, track.w, height, thumb, rgb(0xffffff)),
        None => {
            ui.rect(track.x, y, track.w, height, rgb(0x808080), 0.0);
            ui.rect(track.x, y, track.w - 1.0, height - 1.0, rgb(0xc0c0c0), 0.0);
        }
    }
}

pub fn scroll_track(ui: &mut Ui, track: Rect) {
    match frames(|frames| frames.scroller) {
        Some([src, _]) => ui.sprite(track.x, track.y, track.w, track.h, src, rgb(0xffffff)),
        None => ui.rect(track.x, track.y, track.w, track.h, rgb(0), 0.0),
    }
}

/// The box of a text field.
pub fn field(ui: &mut Ui, rect: Rect, focused: bool) {
    let Rect { x, y, w, h } = rect;
    if focused {
        ui.typing_at(x, y, w, h);
    }
    match frames(|frames| frames.field) {
        Some(pair) => ui.sprite(x, y, w, h, pair[usize::from(focused)], rgb(0xffffff)),
        None => {
            let edge = if focused { 0xffffff } else { 0xa0a0a0 };
            ui.rect(x, y, w, h, rgb(edge), 0.0);
            ui.rect(x + 1.0, y + 1.0, w - 2.0, h - 2.0, rgb(0), 0.0);
        }
    }
}

/// The box of a tooltip. False when there are no pictures for it.
pub fn tooltip(ui: &mut Ui, (x, y, w, h): (f32, f32, f32, f32)) -> bool {
    let Some(pair) = frames(|frames| frames.tooltip) else {
        return false;
    };
    let (x, y) = (x - TOOLTIP_MARGIN, y - TOOLTIP_MARGIN);
    let (w, h) = (w + 2.0 * TOOLTIP_MARGIN, h + 2.0 * TOOLTIP_MARGIN);
    for src in pair {
        ui.sprite(x, y, w, h, src, rgb(0xffffff));
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_background_repeats_from_its_corner() {
        let pieces: Vec<_> = steps((0.0, 50.0), 32.0, 21.0, false).collect();
        assert_eq!(pieces, [(0.0, 21.0, 11.0), (21.0, 29.0, 0.0)]);
        let whole: Vec<_> = steps((3.0, 100.0), 32.0, 0.0, true).collect();
        assert_eq!(whole, [(3.0, 100.0, 0.0)]);
        assert_eq!(steps((3.0, 0.0), 32.0, 0.0, false).count(), 0);
    }
}
