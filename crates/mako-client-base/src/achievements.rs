use mako_assets::{GUI_ACHIEVEMENT_MAP, GUI_BACKGROUND};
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

pub struct Map {
    center: (f32, f32),
    scale: f32,
    drag: Option<(f32, f32)>,
}

impl Default for Map {
    fn default() -> Self {
        Self {
            center: (0.0, 0.0),
            scale: 1.0,
            drag: None,
        }
    }
}

impl Map {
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
        self.center.0 = self.center.0.clamp(-4.0 * CELL, 9.0 * CELL);
        self.center.1 = self.center.1.clamp(-5.0 * CELL, 13.0 * CELL);
    }

    pub fn done(size: (f32, f32)) -> Rect {
        let (x, y) = origin(size);
        Rect::new(x + 154.0, y + 175.0, 80.0, BUTTON_H)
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
        let offset = (
            (view.x + view.w / 2.0 - self.center.0 * self.scale).floor(),
            (view.y + view.h / 2.0 - self.center.1 * self.scale).floor(),
        );
        let cell = CELL * self.scale;
        let positions: Vec<_> = ACHIEVEMENTS
            .iter()
            .map(|a| {
                (
                    offset.0 + f32::from(a.column) * cell,
                    offset.1 + f32::from(a.row) * cell,
                )
            })
            .collect();

        terrain(ui, view, offset, self.scale);
        let distances: Vec<_> = (0..ACHIEVEMENTS.len())
            .map(|index| distance(stats, index))
            .collect();
        for (index, achievement) in ACHIEVEMENTS.iter().enumerate() {
            let Some(parent) = achievement.parent else {
                continue;
            };
            if distances[index] > 4 {
                continue;
            }
            let from = positions[index];
            let to = positions[parent];
            let color = if stats.unlocked(index) {
                0x707070
            } else if stats.unlocked(parent) {
                0x00ff00
            } else {
                0x000000
            };
            segment(ui, view, from, (to.0, from.1), color);
            segment(ui, view, (to.0, from.1), to, color);
            arrow(ui, view, from, to, color, self.scale);
        }
        let mut hovered = None;
        for (index, &(cx, cy)) in positions.iter().enumerate() {
            if distances[index] > 4 {
                continue;
            }
            let achievement = &ACHIEVEMENTS[index];
            let span = 22.0 * self.scale;
            let frame = Rect::new(cx - span / 2.0, cy - span / 2.0, span, span);
            let tint = if stats.unlocked(index) {
                WHITE
            } else if distances[index] <= 1 {
                0xc0c0c0
            } else {
                0x646464
            };
            let u = if achievement.challenge { 26.0 } else { 0.0 };
            clipped_sprite(
                ui,
                view,
                frame,
                sheet_uv(GUI_ACHIEVEMENT_MAP, u, 202.0, 22.0, 22.0),
                tint,
            );
            let half_icon = 8.0 * self.scale;
            if view.contains((cx - half_icon, cy - half_icon))
                && view.contains((cx + half_icon, cy + half_icon))
            {
                let previous = ui.scale();
                ui.set_scale(previous * self.scale);
                icons.draw(
                    ui,
                    cx / self.scale - 8.0,
                    cy / self.scale - 8.0,
                    &ItemStack::new(achievement.icon, 1, achievement.damage),
                );
                ui.set_scale(previous);
                if distances[index] > 1 {
                    let alpha = if distances[index] == 2 { 0.45 } else { 0.7 };
                    ui.rect(
                        cx - half_icon,
                        cy - half_icon,
                        half_icon * 2.0,
                        half_icon * 2.0,
                        mako_render::rgba(0, alpha),
                        0.0,
                    );
                }
            }
            if view.contains(cursor) && frame.contains(cursor) {
                hovered = Some(index);
            }
        }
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
    Rect::new(x + 16.0, y + 16.0, MAP_W, MAP_H)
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

fn intersection(a: Rect, b: Rect) -> Option<Rect> {
    let x = a.x.max(b.x);
    let y = a.y.max(b.y);
    let w = (a.x + a.w).min(b.x + b.w) - x;
    let h = (a.y + a.h).min(b.y + b.h) - y;
    (w > 0.0 && h > 0.0).then_some(Rect::new(x, y, w, h))
}

fn clipped_sprite(ui: &mut Ui, view: Rect, rect: Rect, [u, v, w, h]: [f32; 4], tint: u32) {
    let Some(clip) = intersection(view, rect) else {
        return;
    };
    let sx = w / rect.w;
    let sy = h / rect.h;
    ui.sprite(
        clip.x,
        clip.y,
        clip.w,
        clip.h,
        [
            u + (clip.x - rect.x) * sx,
            v + (clip.y - rect.y) * sy,
            clip.w * sx,
            clip.h * sy,
        ],
        rgb(tint),
    );
}

fn terrain(ui: &mut Ui, view: Rect, offset: (f32, f32), scale: f32) {
    let span = 16.0 * scale;
    let start_x = ((view.x - offset.0) / span).floor() as i32;
    let start_y = ((view.y - offset.1) / span).floor() as i32;
    for iy in start_y..start_y + (view.h / span).ceil() as i32 + 1 {
        for ix in start_x..start_x + (view.w / span).ceil() as i32 + 1 {
            let x = offset.0 + ix as f32 * span;
            let y = offset.1 + iy as f32 * span;
            let shade = (155 - iy * 3
                + (ix.wrapping_mul(7919) ^ iy.wrapping_mul(4877)).rem_euclid(19))
            .clamp(39, 210) as u32;
            clipped_sprite(
                ui,
                view,
                Rect::new(x, y, span, span),
                sheet_uv(GUI_BACKGROUND, 0.0, 0.0, 16.0, 16.0),
                shade * 0x010101,
            );
        }
    }
}

fn segment(ui: &mut Ui, view: Rect, from: (f32, f32), to: (f32, f32), color: u32) {
    let line = Rect::new(
        from.0.min(to.0),
        from.1.min(to.1),
        (from.0 - to.0).abs().max(1.0),
        (from.1 - to.1).abs().max(1.0),
    );
    if let Some(line) = intersection(view, line) {
        ui.rect(line.x, line.y, line.w, line.h, rgb(color), 0.0);
    }
}

fn arrow(ui: &mut Ui, view: Rect, from: (f32, f32), to: (f32, f32), color: u32, scale: f32) {
    let direction = if from.0 != to.0 {
        ((to.0 - from.0).signum(), 0.0)
    } else {
        (0.0, (to.1 - from.1).signum())
    };
    let tip = (
        from.0 + 12.0 * direction.0 * scale,
        from.1 + 12.0 * direction.1 * scale,
    );
    let side = (direction.1 * 3.0 * scale, direction.0 * 3.0 * scale);
    let tail = (
        tip.0 - direction.0 * 4.0 * scale,
        tip.1 - direction.1 * 4.0 * scale,
    );
    for end in [
        (tail.0 + side.0, tail.1 + side.1),
        (tail.0 - side.0, tail.1 - side.1),
    ] {
        if view.contains(tip) && view.contains(end) {
            ui.line(tip, end, 1.0, rgb(color));
        }
    }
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
