use mako_assets::MinecraftDir;
use mako_protocol::ProtocolVersion;
use mako_render::{Ui, rgb, rgba};

use crate::font::BitmapFont;
use crate::profile_chip::{self, CHEVRON_W, GAP, HEIGHT, NAME, NAME_HOVER, PAD_RIGHT};
use crate::widgets::Rect;

const PAD_LEFT: f32 = 11.0;
const ROW_H: f32 = 16.0;
const LIST_PAD: f32 = 3.0;
const LIST_GAP: f32 = 3.0;
const LIST_RADIUS: f32 = 9.0;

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

/// The chip with its right edge at `right`, wide enough for every version so that it never jumps.
pub fn rect(right: f32, y: f32, text_w: f32) -> Rect {
    let w = PAD_LEFT + text_w + GAP + CHEVRON_W + PAD_RIGHT;
    Rect::new((right - w).max(0.0), y, w, HEIGHT)
}

/// The open list, as wide as the chip above it.
pub fn list(chip: Rect, rows: usize) -> Rect {
    let h = rows as f32 * ROW_H + 2.0 * LIST_PAD;
    Rect::new(chip.x, chip.y + chip.h + LIST_GAP, chip.w, h)
}

pub fn row(list: Rect, index: usize) -> Rect {
    let y = list.y + LIST_PAD + index as f32 * ROW_H;
    Rect::new(list.x, y, list.w, ROW_H)
}

pub fn draw(ui: &mut Ui, font: &BitmapFont, rect: Rect, version: ProtocolVersion, hover: bool) {
    profile_chip::panel(ui, rect, HEIGHT / 2.0, hover);
    let color = rgb(if hover { NAME_HOVER } else { NAME });
    let (x, y) = ((rect.x + PAD_LEFT).floor(), rect.y + (HEIGHT - 8.0) / 2.0);
    font.draw(ui, x, y, version.game_version(), color);
    profile_chip::chevron(ui, rect, hover);
}

pub fn draw_list(
    ui: &mut Ui,
    font: &BitmapFont,
    list: Rect,
    rows: &[Choice],
    current: ProtocolVersion,
    cursor: (f32, f32),
) {
    profile_chip::panel(ui, list, LIST_RADIUS, false);
    for (index, choice) in rows.iter().enumerate() {
        let rect = row(list, index);
        let color = if !choice.installed {
            rgba(NAME, 0.3)
        } else if rect.contains(cursor) {
            rgb(NAME_HOVER)
        } else if choice.version == current {
            rgb(NAME)
        } else {
            rgba(NAME, 0.6)
        };
        let (x, y) = ((rect.x + PAD_LEFT).floor(), rect.y + (ROW_H - 8.0) / 2.0);
        font.draw(ui, x, y, choice.version.game_version(), color);
    }
}
