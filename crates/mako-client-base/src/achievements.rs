use mako_assets::{
    GUI_ACHIEVEMENT_MAP, GUI_TILE_BEDROCK, GUI_TILE_COAL_ORE, GUI_TILE_DIAMOND_ORE, GUI_TILE_DIRT,
    GUI_TILE_IRON_ORE, GUI_TILE_REDSTONE_ORE, GUI_TILE_SAND, GUI_TILE_STONE, GuiSheet,
};
use mako_render::{Ui, rgb};
use mako_world::ItemStack;

use crate::chat::{Format, Span, Translations};
use crate::font::BitmapFont;
use crate::items::ItemIcons;
use crate::statistics::{Stats, sheet_uv};
use crate::stats_data::ACHIEVEMENTS;
use crate::widgets::{self, BUTTON_H, Rect};

const MAP_W: f32 = 224.0;
const MAP_H: f32 = 155.0;
const CELL: f32 = 24.0;
const WHITE: u32 = 0xffffff;
/// Where the map starts: the top left corner, in map pixels from the first achievement.
const START: (f32, f32) = (-82.0, -70.0);

pub struct Map {
    center: (f32, f32),
    scale: f32,
    drag: Option<(f32, f32)>,
    /// Hash of the session id: seeds the ore pattern behind the map, so every account sees its own.
    session: i32,
}

impl Default for Map {
    fn default() -> Self {
        Self::new("")
    }
}

/// `java.lang.String.hashCode`.
fn java_hash(text: &str) -> i32 {
    text.encode_utf16().fold(0i32, |hash, unit| {
        hash.wrapping_mul(31).wrapping_add(i32::from(unit))
    })
}

/// `java.util.Random`, only what the terrain needs.
struct JavaRandom(u64);

impl JavaRandom {
    const MASK: u64 = (1 << 48) - 1;

    fn new(seed: i64) -> Self {
        Self((seed as u64 ^ 0x5DEE_CE66D) & Self::MASK)
    }

    fn next(&mut self, bits: u32) -> i32 {
        self.0 = (self.0.wrapping_mul(0x5DEE_CE66D).wrapping_add(0xB)) & Self::MASK;
        (self.0 >> (48 - bits)) as i32
    }

    fn next_int(&mut self, bound: i32) -> i32 {
        if bound & -bound == bound {
            return ((i64::from(bound) * i64::from(self.next(31))) >> 31) as i32;
        }
        loop {
            let bits = self.next(31);
            let value = bits % bound;
            if bits.wrapping_sub(value).wrapping_add(bound - 1) >= 0 {
                return value;
            }
        }
    }
}

impl Map {
    pub fn new(session_id: &str) -> Self {
        Self {
            center: (START.0 + MAP_W / 2.0, START.1 + MAP_H / 2.0),
            scale: 1.0,
            drag: None,
            session: java_hash(session_id),
        }
    }

    pub fn press(&mut self, size: (f32, f32), cursor: (f32, f32)) {
        self.drag = viewport(size).contains(cursor).then_some(cursor);
    }

    pub fn release(&mut self) {
        self.drag = None;
    }

    pub fn moved(&mut self, cursor: (f32, f32)) {
        if let Some((x, y)) = self.drag {
            self.drag = Some(cursor);
            self.center.0 -= (cursor.0 - x) / self.scale;
            self.center.1 -= (cursor.1 - y) / self.scale;
            self.clamp();
        }
    }

    pub fn zoom(&mut self, notches: i32) {
        self.scale = (self.scale + notches as f32 * 0.1).clamp(1.0 / 3.0, 1.0);
        self.clamp();
    }

    fn clamp(&mut self) {
        self.center.0 = self.center.0.clamp(
            -4.0 * CELL - 112.0 + MAP_W / 2.0,
            9.0 * CELL - 77.0 + MAP_W / 2.0,
        );
        self.center.1 = self.center.1.clamp(
            -5.0 * CELL - 112.0 + MAP_H / 2.0,
            13.0 * CELL - 77.0 + MAP_H / 2.0,
        );
    }

    pub fn done(size: (f32, f32)) -> Rect {
        let (x, y) = origin(size);
        Rect::new(x + 152.0, y + 175.0, 80.0, BUTTON_H)
    }

    pub fn draw(
        &self,
        ui: &mut Ui,
        font: &BitmapFont,
        lang: &Translations,
        icons: &ItemIcons,
        stats: &Stats,
        cursor: (f32, f32),
    ) {
        widgets::dim(ui);
        let size = ui.size();
        if stats.pending() {
            font.draw_centered(
                ui,
                size.0 / 2.0,
                size.1 / 2.0 - 8.0,
                "Downloading statistics...",
                rgb(WHITE),
            );
            return;
        }
        let (x, y) = origin(size);
        let view = viewport(size);
        // Top left corner of the visible map, in map pixels.
        let left = self.center.0 - MAP_W / 2.0 / self.scale;
        let top = self.center.1 - MAP_H / 2.0 / self.scale;
        let positions: Vec<_> = ACHIEVEMENTS
            .iter()
            .map(|a| {
                (
                    view.x + (f32::from(a.column) * CELL - left) * self.scale + 11.0 * self.scale,
                    view.y + (f32::from(a.row) * CELL - top) * self.scale + 11.0 * self.scale,
                )
            })
            .collect();

        ui.set_clip(Some((view.x, view.y, view.w, view.h)));
        terrain(ui, view, (left, top), self.scale, self.session);
        let distances: Vec<_> = (0..ACHIEVEMENTS.len())
            .map(|index| distance(stats, index))
            .collect();
        for (index, achievement) in ACHIEVEMENTS.iter().enumerate() {
            let Some(parent) = achievement.parent else {
                continue;
            };
            if distances[index] > 5 {
                continue;
            }
            let from = positions[index];
            let to = positions[parent];
            let color = if stats.unlocked(index) {
                0xa0a0a0
            } else if stats.unlocked(parent) {
                0x00ff00
            } else {
                0x000000
            };
            segment(ui, from, (to.0, from.1), color);
            segment(ui, (to.0, from.1), to, color);
            arrow(ui, from, to, color, self.scale);
        }
        let mut hovered = None;
        for (index, &(cx, cy)) in positions.iter().enumerate() {
            if distances[index] > 5 {
                continue;
            }
            let achievement = &ACHIEVEMENTS[index];
            let span = 26.0 * self.scale;
            let frame = Rect::new(cx - span / 2.0, cy - span / 2.0, span, span);
            let shade = if stats.unlocked(index) {
                0.75
            } else if distances[index] == 1 {
                1.0
            } else if distances[index] <= 3 {
                0.3
            } else if distances[index] == 4 {
                0.2
            } else {
                0.1
            };
            let u = if achievement.challenge { 26.0 } else { 0.0 };
            ui.sprite(
                frame.x,
                frame.y,
                frame.w,
                frame.h,
                sheet_uv(GUI_ACHIEVEMENT_MAP, u, 202.0, 26.0, 26.0),
                rgb(grey(shade)),
            );
            let previous = ui.scale();
            ui.set_scale(previous * self.scale);
            icons.draw_lit(
                ui,
                cx / self.scale - 8.0,
                cy / self.scale - 8.0,
                &ItemStack::new(achievement.icon, 1, achievement.damage),
                Some((0.4, 0.52)),
            );
            ui.set_scale(previous);
            let inner = Rect::new(
                cx - 11.0 * self.scale,
                cy - 11.0 * self.scale,
                22.0 * self.scale,
                22.0 * self.scale,
            );
            if view.contains(cursor) && inner.contains(cursor) {
                hovered = Some(index);
            }
        }
        ui.set_clip(None);
        ui.sprite(
            x,
            y,
            256.0,
            202.0,
            sheet_uv(GUI_ACHIEVEMENT_MAP, 0.0, 0.0, 256.0, 202.0),
            rgb(WHITE),
        );
        font.draw_flat(ui, x + 15.0, y + 5.0, "Achievements", rgb(0x404040));
        widgets::button(ui, font, Self::done(size), "Done", true, cursor);
        if let Some(index) = hovered {
            tooltip(ui, font, lang, stats, cursor, index, distances[index]);
        }
    }
}

fn origin((w, h): (f32, f32)) -> (f32, f32) {
    (((w - 256.0) / 2.0).floor(), ((h - 202.0) / 2.0).floor())
}

fn viewport(size: (f32, f32)) -> Rect {
    let (x, y) = origin(size);
    Rect::new(x + 16.0, y + 17.0, MAP_W, MAP_H)
}

fn distance(stats: &Stats, mut index: usize) -> usize {
    let mut distance = 0;
    while !stats.unlocked(index) {
        distance += 1;
        let Some(parent) = ACHIEVEMENTS[index].parent else {
            break;
        };
        index = parent;
    }
    distance
}

/// A grey tint: the real client sets its colour as a float and the GPU rounds it to a byte.
fn grey(level: f32) -> u32 {
    let byte = (level * 255.0 + 0.5) as u32;
    byte * 0x010101
}

/// The block texture of one map tile. Deeper rows go from sand and dirt to stone with ores, and
/// bedrock at the bottom; each tile rolls its own die from the session id.
fn tile(session: i32, column: i32, row: i32) -> GuiSheet {
    let mut random = JavaRandom::new(i64::from(session) + i64::from(column) + i64::from(row) * 16);
    let depth = random.next_int(1 + row) + row / 2;
    if depth > 37 || row == 35 {
        GUI_TILE_BEDROCK
    } else if depth == 22 {
        if random.next_int(2) == 0 {
            GUI_TILE_DIAMOND_ORE
        } else {
            GUI_TILE_REDSTONE_ORE
        }
    } else if depth == 10 {
        GUI_TILE_IRON_ORE
    } else if depth == 8 {
        GUI_TILE_COAL_ORE
    } else if depth > 4 {
        GUI_TILE_STONE
    } else if depth > 0 {
        GUI_TILE_DIRT
    } else {
        GUI_TILE_SAND
    }
}

fn terrain(ui: &mut Ui, view: Rect, (left, top): (f32, f32), scale: f32, session: i32) {
    let (left, top) = (left.floor() as i32, top.floor() as i32);
    let first_column = (left + 288) >> 4;
    let first_row = (top + 288) >> 4;
    let shift_x = (left + 288).rem_euclid(16);
    let shift_y = (top + 288).rem_euclid(16);
    let span = 16.0 * scale;
    let mut row = 0;
    while (row * 16 - shift_y) as f32 * scale < MAP_H {
        let depth = first_row + row;
        let tint = rgb(grey(0.6 - depth as f32 / 25.0 * 0.3));
        let mut column = 0;
        while (column * 16 - shift_x) as f32 * scale < MAP_W {
            let sheet = tile(session, first_column + column, depth);
            ui.sprite(
                view.x + (column * 16 - shift_x) as f32 * scale,
                view.y + (row * 16 - shift_y) as f32 * scale,
                span,
                span,
                sheet_uv(sheet, 0.0, 0.0, 16.0, 16.0),
                tint,
            );
            column += 1;
        }
        row += 1;
    }
}

fn segment(ui: &mut Ui, from: (f32, f32), to: (f32, f32), color: u32) {
    ui.rect(
        from.0.min(to.0),
        from.1.min(to.1),
        (from.0 - to.0).abs().max(1.0),
        (from.1 - to.1).abs().max(1.0),
        rgb(color),
        0.0,
    );
}

/// The arrow head next to the child, pointing at it.
fn arrow(ui: &mut Ui, from: (f32, f32), to: (f32, f32), color: u32, scale: f32) {
    let (u, v, w, h, dx, dy) = if from.0 > to.0 {
        (114.0, 234.0, 7.0, 11.0, -18.0, -5.0)
    } else if from.0 < to.0 {
        (107.0, 234.0, 7.0, 11.0, 11.0, -5.0)
    } else if from.1 > to.1 {
        (96.0, 234.0, 11.0, 7.0, -5.0, -18.0)
    } else if from.1 < to.1 {
        (96.0, 241.0, 11.0, 7.0, -5.0, 11.0)
    } else {
        return;
    };
    ui.sprite(
        from.0 + dx * scale,
        from.1 + dy * scale,
        w * scale,
        h * scale,
        sheet_uv(GUI_ACHIEVEMENT_MAP, u, v, w, h),
        rgb(color),
    );
}

fn tooltip(
    ui: &mut Ui,
    font: &BitmapFont,
    lang: &Translations,
    stats: &Stats,
    cursor: (f32, f32),
    index: usize,
    distance: usize,
) {
    let achievement = &ACHIEVEMENTS[index];
    let unlocked = stats.unlocked(index);
    let label = if distance > 3 {
        lang.get("achievement.unknown").unwrap_or("???")
    } else {
        lang.get(achievement.key).unwrap_or(achievement.key)
    };
    let description = if distance <= 1 {
        lang.get(&format!("{}.desc", achievement.key))
            .unwrap_or("")
            .to_owned()
    } else if let Some(parent) = achievement.parent {
        let prerequisite = ACHIEVEMENTS[parent].key;
        format!(
            "Requires '{}'",
            lang.get(prerequisite).unwrap_or(prerequisite)
        )
    } else {
        String::new()
    };
    let width = font.width(label).max(120.0);
    let lines = crate::text::wrap_spans(
        font,
        &[Span {
            text: description,
            color: rgb(if distance <= 1 { 0xa0a0a0 } else { 0x705050 }),
            format: Format::default(),
        }],
        width,
    );
    let height = 15.0 + lines.len() as f32 * 9.0 + if unlocked { 12.0 } else { 0.0 };
    let x = (cursor.0 + 12.0).min(ui.size().0 - width - 7.0);
    let y = (cursor.1 - 4.0).clamp(4.0, (ui.size().1 - height - 4.0).max(4.0));
    ui.rect(
        x - 3.0,
        y - 3.0,
        width + 6.0,
        height + 3.0,
        mako_render::rgba(0, 0.83),
        0.0,
    );
    font.draw(
        ui,
        x,
        y,
        label,
        rgb(if achievement.challenge {
            0xff80ff
        } else {
            WHITE
        }),
    );
    let mut line_y = y + 12.0;
    for line in lines {
        let mut line_x = x;
        for span in line {
            line_x += font.draw(ui, line_x, line_y, &span.text, span.color);
        }
        line_y += 9.0;
    }
    if unlocked {
        font.draw(
            ui,
            x,
            line_y + 3.0,
            lang.get("achievement.taken").unwrap_or("Taken!"),
            rgb(0x9090ff),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_hash_is_the_java_string_hash() {
        assert_eq!(java_hash(""), 0);
        assert_eq!(java_hash("Player298"), 131_878_960);
        assert_eq!(java_hash("a"), 97);
    }

    #[test]
    fn tiles_follow_the_recorded_real_map() {
        // Tiles of the real client's first frame for the session "Player298" (columns are
        // offset by the 12 the first scroll position adds, rows start at 13).
        let session = java_hash("Player298");
        let at = |column: i32, row: i32| tile(session, 12 + column, 13 + row);
        assert_eq!(at(3, 1), GUI_TILE_IRON_ORE);
        assert_eq!(at(1, 4), GUI_TILE_COAL_ORE);
        assert_eq!(at(14, 4), GUI_TILE_DIAMOND_ORE);
        assert_eq!(at(11, 7), GUI_TILE_REDSTONE_ORE);
        assert_eq!(at(2, 2), GUI_TILE_STONE);
    }

    #[test]
    fn deep_rows_are_bedrock_and_shallow_rows_are_soil() {
        assert_eq!(tile(0, 0, 35), GUI_TILE_BEDROCK);
        assert_eq!(tile(0, 0, 0), GUI_TILE_SAND);
    }

    #[test]
    fn grey_rounds_like_the_gpu() {
        assert_eq!(grey(0.75), 0xbfbfbf);
        assert_eq!(grey(1.0), 0xffffff);
        assert_eq!(grey(0.3), 0x4d4d4d);
    }

    #[test]
    fn the_map_starts_where_the_real_one_does() {
        let map = Map::new("x");
        assert_eq!(map.center.0 - MAP_W / 2.0, -82.0);
        assert_eq!(map.center.1 - MAP_H / 2.0, -70.0);
    }
}
