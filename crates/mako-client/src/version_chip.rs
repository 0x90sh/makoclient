use mako_assets::MinecraftDir;
use mako_protocol::ProtocolVersion;
use mako_render::{Ui, rgba};

use crate::profile_chip::{self, CHEVRON_W, GAP, HEIGHT, PAD};
use crate::widgets::Rect;

const ROW_H: f32 = 13.0;
const LIST_PAD: f32 = 2.5;
const LIST_GAP: f32 = 3.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Choice {
    pub version: ProtocolVersion,
    pub installed: bool,
}

/// The versions the title screen can switch between, and whether their game files are here. `closed` are the ones the
/// launcher does not offer right now.
pub fn choices(closed: &[String]) -> Vec<Choice> {
    let dir = MinecraftDir::locate().ok();
    ProtocolVersion::ALL
        .into_iter()
        .filter(|version| !closed.iter().any(|id| id == version.game_version()))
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
    let w = PAD + text_w + GAP + CHEVRON_W + PAD;
    profile_chip::ending_at(right, y, w, HEIGHT)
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

pub fn draw(ui: &mut Ui, rect: Rect, version: ProtocolVersion, hover: bool) {
    profile_chip::panel(ui, rect, hover);
    let color = profile_chip::ink(hover);
    profile_chip::label(ui, rect.x + PAD, rect, version.game_version(), color);
    profile_chip::chevron(ui, rect, hover);
}

pub fn draw_list(
    ui: &mut Ui,
    list: Rect,
    rows: &[Choice],
    current: ProtocolVersion,
    cursor: (f32, f32),
) {
    profile_chip::panel(ui, list, false);
    for (index, choice) in rows.iter().enumerate() {
        let rect = row(list, index);
        let alpha = if !choice.installed {
            0.3
        } else if rect.contains(cursor) {
            1.0
        } else if choice.version == current {
            0.82
        } else {
            0.5
        };
        let (text, color) = (choice.version.game_version(), rgba(0xffffff, alpha));
        profile_chip::label(ui, rect.x + PAD, rect, text, color);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_closed_version_is_not_offered() {
        let offered = |closed: &[&str]| -> Vec<ProtocolVersion> {
            let closed: Vec<String> = closed.iter().map(ToString::to_string).collect();
            choices(&closed)
                .iter()
                .map(|choice| choice.version)
                .collect()
        };
        assert_eq!(offered(&[]), ProtocolVersion::ALL);
        assert_eq!(offered(&["1.21.11", "26.3"]), [ProtocolVersion::V1_8_9]);
    }
}
