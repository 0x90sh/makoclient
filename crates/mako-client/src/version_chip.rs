use mako_assets::{Image, MinecraftDir};
use mako_protocol::ProtocolVersion;
use mako_render::{Color, Ui, rgb, rgba};

use crate::favicon;
use crate::font::BitmapFont;
use crate::profile_chip;
use crate::widgets::Rect;

const ICON: f32 = 16.0;
const GAP: f32 = 6.0;
const PAD_LEFT: f32 = 8.0;
const PAD_RIGHT: f32 = 10.0;
const CHEVRON_W: f32 = 7.0;
const CHEVRON_H: f32 = 3.0;
const DIGIT: f32 = 6.0;
const DOT: f32 = 2.0;
const ROW_H: f32 = 24.0;
const LIST_PAD: f32 = 4.0;
const LIST_GAP: f32 = 4.0;
const LIST_W: f32 = 100.0;
const LIST_W_NOTE: f32 = 132.0;
const LIST_RADIUS: f32 = 8.0;
const WHITE: u32 = 0xffffff;
const NOT_INSTALLED: &str = "Not installed";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Choice {
    pub version: ProtocolVersion,
    pub installed: bool,
}

/// The versions the title screen can switch between, and whether their game files are here.
pub fn choices() -> Vec<Choice> {
    let dir = MinecraftDir::locate().ok();
    ProtocolVersion::ALL
        .into_iter()
        .map(|version| Choice {
            version,
            installed: match version {
                ProtocolVersion::V1_8_9 => true,
                ProtocolVersion::V1_21_11 => dir.as_ref().is_some_and(|dir| {
                    let id = version.game_version();
                    dir.has_version(id)
                        && dir.asset_index_for_version(id).is_ok()
                        && dir.blocks_report_path(id).is_some()
                }),
            },
        })
        .collect()
}

/// A block of the version, from the player's own game files.
pub fn load_icon(version: ProtocolVersion) -> Option<Image> {
    let dir = MinecraftDir::locate().ok()?;
    let read = |id: &str, path: &str| {
        let bytes = dir.version(id).ok()?.read(path).ok()?;
        mako_assets::decode_png(&bytes).ok()
    };
    let old = ProtocolVersion::V1_8_9.game_version();
    let image = match version {
        ProtocolVersion::V1_8_9 => read(old, "assets/minecraft/textures/blocks/grass_side.png"),
        ProtocolVersion::V1_21_11 => read(
            version.game_version(),
            "assets/minecraft/textures/block/amethyst_block.png",
        )
        .or_else(|| {
            read(
                old,
                "assets/minecraft/textures/blocks/prismarine_bricks.png",
            )
        }),
    }?;
    Some(favicon::resize(&image))
}

/// The chip, with its right edge at `right`.
pub fn rect(right: f32, y: f32, version: ProtocolVersion) -> Rect {
    let text: f32 = version
        .game_version()
        .chars()
        .map(|c| if c == '.' { DOT } else { DIGIT })
        .sum();
    let w = PAD_LEFT + ICON + GAP + text + GAP + CHEVRON_W + PAD_RIGHT;
    Rect::new((right - w).max(0.0), y, w, profile_chip::HEIGHT)
}

/// The open list under the chip, wider when a row says that its version is missing.
pub fn list(chip: Rect, rows: &[(Choice, Option<u16>)]) -> Rect {
    let w = if rows.iter().all(|(choice, _)| choice.installed) {
        LIST_W
    } else {
        LIST_W_NOTE
    };
    Rect::new(
        (chip.x + chip.w - w).max(0.0),
        chip.y + chip.h + LIST_GAP,
        w,
        rows.len() as f32 * ROW_H + 2.0 * LIST_PAD,
    )
}

pub fn row(list: Rect, index: usize) -> Rect {
    Rect::new(
        list.x + LIST_PAD,
        list.y + LIST_PAD + index as f32 * ROW_H,
        list.w - 2.0 * LIST_PAD,
        ROW_H,
    )
}

fn draw_icon(ui: &mut Ui, (x, y): (f32, f32), icon: Option<u16>, alpha: f32) {
    match icon {
        Some(slot) => ui.rounded_icon(x, y, ICON, ICON, slot, rgba(WHITE, alpha), 3.0),
        None => ui.rect(x, y, ICON, ICON, rgba(WHITE, 0.18 * alpha), 3.0),
    }
}

fn chevron(ui: &mut Ui, (x, y): (f32, f32), up: bool, color: Color) {
    for (dx, dy, w) in [
        (0.0, 0.0, 2.0),
        (5.0, 0.0, 2.0),
        (1.0, 1.0, 2.0),
        (4.0, 1.0, 2.0),
        (2.0, 2.0, 3.0),
    ] {
        let dy = if up { CHEVRON_H - 1.0 - dy } else { dy };
        ui.rect(x + dx, y + dy, w, 1.0, color, 0.0);
    }
}

pub fn draw(
    ui: &mut Ui,
    font: &BitmapFont,
    rect: Rect,
    (version, icon): (ProtocolVersion, Option<u16>),
    (hover, open): (bool, bool),
) {
    let lit = hover || open;
    let (fill, edge) = if lit {
        (rgba(0x1c1f26, 0.88), rgba(WHITE, 0.45))
    } else {
        (rgba(0x111317, 0.72), rgba(WHITE, 0.24))
    };
    let radius = rect.h / 2.0;
    ui.rect(rect.x, rect.y, rect.w, rect.h, fill, radius);
    ui.stroke(rect.x, rect.y, rect.w, rect.h, edge, radius, 1.0);
    let icon_x = rect.x + PAD_LEFT;
    draw_icon(ui, (icon_x, rect.y + (rect.h - ICON) / 2.0), icon, 1.0);
    let text_y = rect.y + (rect.h - 8.0) / 2.0;
    let text_x = (icon_x + ICON + GAP).floor();
    font.draw(ui, text_x, text_y, version.game_version(), rgb(WHITE));
    let at = (
        rect.x + rect.w - PAD_RIGHT - CHEVRON_W,
        rect.y + ((rect.h - CHEVRON_H) / 2.0).floor() + 1.0,
    );
    chevron(ui, at, open, rgba(WHITE, if lit { 0.9 } else { 0.55 }));
}

pub fn draw_list(
    ui: &mut Ui,
    font: &BitmapFont,
    list: Rect,
    rows: &[(Choice, Option<u16>)],
    current: ProtocolVersion,
    (cursor, accent): ((f32, f32), Color),
) {
    ui.rect(list.x, list.y, list.w, list.h, rgb(0x111317), LIST_RADIUS);
    ui.stroke(
        list.x,
        list.y,
        list.w,
        list.h,
        rgba(WHITE, 0.18),
        LIST_RADIUS,
        1.0,
    );
    for (index, (choice, icon)) in rows.iter().enumerate() {
        let rect = row(list, index);
        let selected = choice.version == current;
        if choice.installed && rect.contains(cursor) {
            ui.rect(rect.x, rect.y, rect.w, rect.h, rgba(WHITE, 0.10), 5.0);
        }
        let alpha = if choice.installed { 1.0 } else { 0.4 };
        let icon_y = rect.y + (rect.h - ICON) / 2.0;
        draw_icon(ui, (rect.x + 4.0, icon_y), *icon, alpha);
        let text_y = rect.y + (rect.h - 8.0) / 2.0;
        let label = choice.version.game_version();
        let text_x = rect.x + 4.0 + ICON + GAP;
        font.draw(ui, text_x, text_y, label, rgba(WHITE, alpha));
        let right = rect.x + rect.w - 6.0;
        if selected {
            let (x, y) = (right - 8.0, rect.y + rect.h / 2.0);
            ui.line((x, y), (x + 3.0, y + 3.0), 1.5, accent);
            ui.line((x + 3.0, y + 3.0), (x + 8.0, y - 3.0), 1.5, accent);
        } else if !choice.installed {
            let size = 5.5;
            let weight = mako_render::Weight::Regular;
            let width = ui.text_width(NOT_INSTALLED, size, weight);
            let y = rect.y + (rect.h - ui.line_height(size)) / 2.0;
            let color = rgba(WHITE, 0.5);
            ui.text(right - width, y, NOT_INSTALLED, size, weight, color);
        }
    }
}
