use std::sync::{Arc, OnceLock};
use std::time::Instant;

use mako_assets::Image;
use mako_render::{Color, Ui, rgb, rgba};

use crate::hud_mods::{self, HudFrame};
use crate::mods::Mods;
use crate::preview_art::{self, Art, Tex};
use crate::widgets::Rect;

pub const SKY_TOP: u32 = 0x78a7ff;
pub const SKY_LOW: u32 = 0xc0d8ff;
pub const WHITE: u32 = 0xffffff;
pub const YELLOW: u32 = 0xffff55;
pub const GREY: u32 = 0xc0c0c0;
pub const BLOCK: f32 = 16.0;
const TAG_BACK: f32 = 0.25;
const SKIN_SHEET: f32 = 64.0;

pub fn clock() -> f32 {
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_secs_f32()
}

pub fn cycle(t: f32, period: f32) -> f32 {
    (t / period).rem_euclid(1.0)
}

#[derive(Debug, Clone, Copy)]
pub struct Region {
    pub u: f32,
    pub v: f32,
    pub w: f32,
    pub h: f32,
    pub sheet: f32,
}

impl Region {
    pub const WHOLE: Self = Self {
        u: 0.0,
        v: 0.0,
        w: 16.0,
        h: 16.0,
        sheet: 16.0,
    };

    pub const fn skin(u: f32, v: f32, w: f32, h: f32) -> Self {
        Self {
            u,
            v,
            w,
            h,
            sheet: SKIN_SHEET,
        }
    }
}

pub fn sample(image: &Image, region: Region, u: f32, v: f32) -> [u8; 4] {
    let scale = image.width as f32 / region.sheet;
    let x = ((region.u + u) * scale) as u32;
    let y = ((region.v + v) * scale) as u32;
    if x >= image.width || y >= image.height {
        return [0; 4];
    }
    let at = ((y * image.width + x) * 4) as usize;
    image
        .rgba
        .get(at..at + 4)
        .map_or([0; 4], |p| [p[0], p[1], p[2], p[3]])
}

pub fn color(pixel: [u8; 4]) -> Color {
    pixel.map(|c| f32::from(c) / 255.0)
}

#[derive(Debug, Clone, Copy)]
pub struct Figure {
    pub skin: Tex,
    pub wash: Option<Color>,
    pub alpha: f32,
    pub back: bool,
}

impl Figure {
    pub const fn new(skin: Tex) -> Self {
        Self {
            skin,
            wash: None,
            alpha: 1.0,
            back: false,
        }
    }
}

pub struct Stage<'u, 'f, 'h> {
    pub ui: &'u mut Ui,
    pub ox: f32,
    pub oy: f32,
    pub frame: &'f HudFrame<'h>,
    pub art: Arc<Art>,
    pub bleed: Rect,
    pub t: f32,
    turn: Option<((f32, f32), f32, f32)>,
}

impl<'u, 'f, 'h> Stage<'u, 'f, 'h> {
    pub fn new(ui: &'u mut Ui, frame: &'f HudFrame<'h>, (ox, oy): (f32, f32), bleed: Rect) -> Self {
        Self {
            ui,
            ox,
            oy,
            frame,
            art: preview_art::current(),
            bleed,
            t: clock(),
            turn: None,
        }
    }

    pub fn turned(&mut self, center: (f32, f32), degrees: f32, draw: impl FnOnce(&mut Self)) {
        let (sin, cos) = degrees.to_radians().sin_cos();
        let before = self.turn.replace((center, sin, cos));
        draw(self);
        self.turn = before;
    }

    fn at(&self, (x, y): (f32, f32)) -> (f32, f32) {
        let (x, y) = match self.turn {
            Some(((cx, cy), sin, cos)) => {
                let (dx, dy) = (x - cx, y - cy);
                (cx + dx * cos - dy * sin, cy + dx * sin + dy * cos)
            }
            None => (x, y),
        };
        (self.ox + x, self.oy + y)
    }

    pub fn quad(&mut self, corners: [(f32, f32); 3], color: Color) {
        let corners = corners.map(|corner| self.at(corner));
        self.ui.parallelogram(corners, color);
    }

    pub fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, color: Color) {
        if self.turn.is_some() {
            self.quad([(x, y), (x + w, y), (x, y + h)], color);
        } else {
            self.ui.rect(self.ox + x, self.oy + y, w, h, color, 0.0);
        }
    }

    pub fn round(&mut self, x: f32, y: f32, w: f32, h: f32, color: Color, radius: f32) {
        self.ui.rect(self.ox + x, self.oy + y, w, h, color, radius);
    }

    pub fn stroke(&mut self, x: f32, y: f32, w: f32, h: f32, color: Color, width: f32) {
        self.ui
            .stroke(self.ox + x, self.oy + y, w, h, color, 0.0, width);
    }

    pub fn line(&mut self, from: (f32, f32), to: (f32, f32), width: f32, color: Color) {
        let (from, to) = (self.at(from), self.at(to));
        self.ui.line(from, to, width, color);
    }

    pub fn texels(
        &mut self,
        [tl, tr, bl]: [(f32, f32); 3],
        (cols, rows): (u32, u32),
        ink: impl Fn(u32, u32) -> Color,
    ) {
        let point = |i: u32, j: u32| {
            let (a, b) = (i as f32 / cols as f32, j as f32 / rows as f32);
            (
                tl.0 + (tr.0 - tl.0) * a + (bl.0 - tl.0) * b,
                tl.1 + (tr.1 - tl.1) * a + (bl.1 - tl.1) * b,
            )
        };
        for j in 0..rows {
            let mut start = 0;
            let mut run = ink(0, j);
            for i in 1..=cols {
                let next = (i < cols).then(|| ink(i, j));
                if next == Some(run) {
                    continue;
                }
                self.quad([point(start, j), point(i, j), point(start, j + 1)], run);
                if let Some(next) = next {
                    start = i;
                    run = next;
                }
            }
        }
    }

    pub fn texture(
        &mut self,
        corners: [(f32, f32); 3],
        tex: Tex,
        region: Region,
        ink: impl Fn([u8; 4], u32, u32) -> Color,
    ) {
        let art = Arc::clone(&self.art);
        let (cols, rows) = (region.w.round() as u32, region.h.round() as u32);
        let image = art.image(tex);
        self.texels(corners, (cols.max(1), rows.max(1)), |i, j| {
            let pixel = image.map_or(tex.fallback(), |image| {
                sample(image, region, i as f32 + 0.5, j as f32 + 0.5)
            });
            ink(pixel, i, j)
        });
    }

    pub fn face(&mut self, corners: [(f32, f32); 3], tex: Tex, shade: f32, alpha: f32) {
        self.texture(corners, tex, Region::WHOLE, |pixel, _, _| {
            let [r, g, b, a] = color(pixel);
            [r * shade, g * shade, b * shade, a * alpha]
        });
    }

    pub fn sprite(&mut self, tex: Tex, x: f32, y: f32, w: f32, h: f32, alpha: f32) {
        self.face([(x, y), (x + w, y), (x, y + h)], tex, 1.0, alpha);
    }

    pub fn tile(&mut self, tex: Tex, x: f32, y: f32, side: f32, shade: f32) {
        self.face([(x, y), (x + side, y), (x, y + side)], tex, shade, 1.0);
    }

    pub fn cube(
        &mut self,
        cx: f32,
        top: f32,
        side: f32,
        (top_tex, side_tex): (Tex, Tex),
    ) -> [(f32, f32); 7] {
        let points = cube_points(cx, top, side);
        let [t, l, r, c, lb, b, _] = points;
        self.face([l, t, c], top_tex, 1.0, 1.0);
        self.face([l, c, lb], side_tex, 0.8, 1.0);
        self.face([c, r, b], side_tex, 0.6, 1.0);
        points
    }

    pub fn bottom(&self) -> f32 {
        self.bleed.y + self.bleed.h
    }

    pub fn sky(&mut self, top: u32, low: u32, ground: f32) {
        let area = self.bleed;
        let horizon = self.oy + ground;
        let y = self.oy + area.y;
        self.ui.gradient_rect(
            (self.ox + area.x, y, area.w, horizon - y),
            (rgb(top), rgb(low)),
            0.0,
        );
    }

    pub fn ground(&mut self, ground: f32, shade: f32) {
        let area = self.bleed;
        let first = (area.x / BLOCK).floor() as i32;
        let last = ((area.x + area.w) / BLOCK).ceil() as i32;
        let mut y = ground;
        let mut row = 0;
        while y < area.y + area.h {
            let tex = if row == 0 { Tex::GrassSide } else { Tex::Dirt };
            for column in first..last {
                self.tile(tex, column as f32 * BLOCK, y, BLOCK, shade);
            }
            y += BLOCK;
            row += 1;
        }
    }

    pub fn world(&mut self, ground: f32) {
        self.sky(SKY_TOP, SKY_LOW, ground);
        self.ground(ground, 1.0);
    }

    pub fn figure(&mut self, cx: f32, feet: f32, px: f32, figure: Figure) {
        let art = Arc::clone(&self.art);
        let legacy = art
            .image(figure.skin)
            .is_some_and(|image| image.height < image.width);
        let mirrored = legacy || figure.skin == Tex::Zombie;
        let top = feet - 32.0 * px;
        for part in figure_parts(figure.back) {
            let (region, mirror) = if part.left && mirrored {
                (part.right_region, true)
            } else {
                (part.region, false)
            };
            let (x, y) = (cx + part.x * px, top + part.y * px);
            let (w, h) = (region.w, region.h);
            let corners = [(x, y), (x + w * px, y), (x, y + h * px)];
            let image = art.image(figure.skin);
            let shade = |pixel: [u8; 4]| {
                let [mut r, mut g, mut b, a] = color(pixel);
                if let Some([wr, wg, wb, strength]) = figure.wash {
                    r += (wr - r) * strength;
                    g += (wg - g) * strength;
                    b += (wb - b) * strength;
                }
                [r, g, b, a * figure.alpha]
            };
            self.texels(corners, (w as u32, h as u32), |i, j| {
                let u = if mirror {
                    w - 0.5 - i as f32
                } else {
                    i as f32 + 0.5
                };
                let pixel = image.map_or(figure.skin.fallback(), |image| {
                    sample(image, region, u, j as f32 + 0.5)
                });
                shade(pixel)
            });
        }
    }

    pub fn head(&mut self, skin: Tex, x: f32, y: f32, side: f32) {
        let corners = [(x, y), (x + side, y), (x, y + side)];
        let ink = |pixel, _, _| color(pixel);
        self.texture(corners, skin, Region::skin(8.0, 8.0, 8.0, 8.0), ink);
    }

    pub fn heart(&mut self, x: f32, y: f32, side: f32, halves: u32) {
        let fill = match halves {
            0 => None,
            1 => Some(Tex::HeartHalf),
            _ => Some(Tex::HeartFull),
        };
        for tex in std::iter::once(Tex::HeartBack).chain(fill) {
            let region = Region {
                u: 0.0,
                v: 0.0,
                w: 9.0,
                h: 9.0,
                sheet: 9.0,
            };
            let corners = [(x, y), (x + side, y), (x, y + side)];
            self.texture(corners, tex, region, |pixel, _, _| color(pixel));
        }
    }

    pub fn hearts(&mut self, x: f32, y: f32, side: f32, health: u32, most: u32) {
        for heart in 0..most {
            let halves = health.saturating_sub(heart * 2).min(2);
            self.heart(x + heart as f32 * (side * 8.0 / 9.0), y, side, halves);
        }
    }

    pub fn width(&self, text: &str) -> f32 {
        self.frame.font.width(text)
    }

    pub fn text_at(&mut self, x: f32, y: f32, text: &str, color: Color, scale: f32) -> f32 {
        let font = self.frame.font;
        let origin = ((self.ox + x).round(), self.oy + y);
        font.draw_scaled(self.ui, origin, text, color, scale, true)
    }

    pub fn text(&mut self, cx: f32, y: f32, text: &str, color: Color, scale: f32) {
        let x = cx - self.width(text) * scale / 2.0;
        self.text_at(x, y, text, color, scale);
    }

    pub fn label(&mut self, cx: f32, y: f32, text: &str) {
        self.text(cx, y, text, rgb(WHITE), 1.0);
    }

    pub fn chip(&mut self, cx: f32, y: f32, text: &str) {
        let w = self.width(text);
        self.round(
            cx - w / 2.0 - 3.0,
            y - 2.0,
            w + 5.0,
            12.0,
            rgba(0, 0.55),
            2.0,
        );
        self.label(cx, y, text);
    }

    pub fn tag(
        &mut self,
        cx: f32,
        y: f32,
        spans: &[(String, u32)],
        scale: f32,
        (back, shadow): (bool, bool),
    ) {
        let font = self.frame.font;
        let w: f32 = spans.iter().map(|(text, _)| font.width(text)).sum::<f32>() - 1.0;
        let w = w * scale;
        let x = (cx - w / 2.0).round();
        if back {
            let height = 9.0 * scale;
            self.rect(x - scale, y, w + 2.0 * scale, height, rgba(0, TAG_BACK));
        }
        let mut pen = self.ox + x;
        for (text, ink) in spans {
            let at = (pen, self.oy + y + scale);
            pen += font.draw_scaled(self.ui, at, text, rgb(*ink), scale, shadow);
        }
    }

    pub fn element_size(&self, id: &str, mods: &Mods) -> Option<(f32, f32)> {
        let sample = HudFrame {
            sample: true,
            ..*self.frame
        };
        hud_mods::element_size(id, &mods.config, &sample)
    }

    pub fn element(&mut self, id: &str, mods: &Mods, x: f32, y: f32, scale: f32) {
        let sample = HudFrame {
            sample: true,
            ..*self.frame
        };
        let Some(size) = hud_mods::element_size(id, &mods.config, &sample) else {
            return;
        };
        let base = self.ui.scale();
        self.ui.set_scale(base * scale);
        let origin = ((self.ox + x) / scale, (self.oy + y) / scale);
        self.ui.swap_mc_font();
        hud_mods::paint(self.ui, id, &mods.config, &sample, origin, size);
        self.ui.swap_mc_font();
        self.ui.set_scale(base);
    }
}

pub fn cube_points(cx: f32, top: f32, side: f32) -> [(f32, f32); 7] {
    let (w, h) = (side * 0.866, side * 0.5);
    [
        (cx, top),
        (cx - w, top + h),
        (cx + w, top + h),
        (cx, top + 2.0 * h),
        (cx - w, top + h + side),
        (cx, top + 2.0 * h + side),
        (cx + w, top + h + side),
    ]
}

struct Part {
    x: f32,
    y: f32,
    region: Region,
    right_region: Region,
    left: bool,
}

fn figure_parts(back: bool) -> impl Iterator<Item = Part> {
    let skin = Region::skin;
    let part = |x, y, region| Part {
        x,
        y,
        region,
        right_region: region,
        left: false,
    };
    let limb = |x, y, region, right_region| Part {
        x,
        y,
        region,
        right_region,
        left: true,
    };
    let parts = if back {
        let arm = skin(52.0, 20.0, 4.0, 12.0);
        let leg = skin(12.0, 20.0, 4.0, 12.0);
        [
            part(-4.0, 0.0, skin(24.0, 8.0, 8.0, 8.0)),
            part(-4.0, 8.0, skin(32.0, 20.0, 8.0, 12.0)),
            part(4.0, 8.0, arm),
            limb(-8.0, 8.0, skin(44.0, 52.0, 4.0, 12.0), arm),
            part(0.0, 20.0, leg),
            limb(-4.0, 20.0, skin(28.0, 52.0, 4.0, 12.0), leg),
        ]
    } else {
        let arm = skin(44.0, 20.0, 4.0, 12.0);
        let leg = skin(4.0, 20.0, 4.0, 12.0);
        [
            part(-4.0, 0.0, skin(8.0, 8.0, 8.0, 8.0)),
            part(-4.0, 8.0, skin(20.0, 20.0, 8.0, 12.0)),
            part(-8.0, 8.0, arm),
            limb(4.0, 8.0, skin(36.0, 52.0, 4.0, 12.0), arm),
            part(-4.0, 20.0, leg),
            limb(0.0, 20.0, skin(20.0, 52.0, 4.0, 12.0), leg),
        ]
    };
    parts.into_iter()
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn a_cube_stands_on_its_lowest_corner() {
        let [t, l, r, c, lb, b, rb] = cube_points(50.0, 10.0, 20.0);
        assert_eq!(t, (50.0, 10.0));
        assert_eq!(b, (50.0, 50.0));
        assert_eq!(l.1, r.1);
        assert_eq!(lb.1, rb.1);
        assert_eq!(c, (50.0, 30.0));
        assert!((r.0 - l.0 - 20.0 * 1.732).abs() < 1e-3);
    }

    #[test]
    fn a_figure_fills_its_sixteen_by_thirty_two_frame() {
        for back in [false, true] {
            let mut area = 0.0;
            for part in figure_parts(back) {
                assert!(part.x >= -8.0 && part.x + part.region.w <= 8.0);
                assert!(part.y >= 0.0 && part.y + part.region.h <= 32.0);
                area += part.region.w * part.region.h;
            }
            assert_eq!(area, 8.0 * 8.0 + 8.0 * 12.0 + 4.0 * 4.0 * 12.0);
        }
    }

    #[test]
    fn a_finer_skin_is_sampled_at_the_same_place() {
        let mut rgba = vec![0; 128 * 128 * 4];
        rgba[(16 * 128 + 16) * 4] = 7;
        let image = Image {
            width: 128,
            height: 128,
            rgba,
        };
        let face = Region::skin(8.0, 8.0, 8.0, 8.0);
        assert_eq!(sample(&image, face, 0.0, 0.0)[0], 7);
        assert_eq!(sample(&image, face, 90.0, 0.0), [0; 4]);
    }
}
