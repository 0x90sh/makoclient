//! Display entities: `text_display` here; block and item displays follow.
//!
//! Metadata is read by `mako_world_v774::display`. Text is laid out (wrapped at the line width)
//! and measured once when the text changes; a frame only walks the cached lines. The transformation
//! is interpolated from the value the entity had when the data changed to the new one, over the
//! synched duration and after the synched delay.

use std::collections::HashMap;
use std::sync::{Arc, LazyLock};

use glam::{DVec3, Mat4, Quat, Vec3};
use mako_protocol::v774::metadata::EntityDataValue;
use mako_protocol::v774::nbt::Nbt;
use mako_render::v774::letters::WorldLetter;
use mako_render::{Camera, EntityMesh, Frustum, LabelLine, McFont, rgb};
use mako_world_v774::display::{self, Align, Billboard, Kind, Transformation};
use mako_world_v774::{Entity, EntityStore, Motions, World};
use rustc_hash::FxHashMap;

use crate::chat::Span;
use crate::font::{BitmapFont, Format};
use crate::v774_chat::{FlatSpan, MARK_ITALIC, MARK_STRIKE, MARK_UNDERLINE, flatten};
use crate::v774_game::entities::kinds::ById;
use crate::v774_world_letters::{LetterInk, WorldLetters};

type Lang = HashMap<String, String>;

/// Blocks per text unit (a font pixel), the same as name tags.
const TEXT_SCALE: f32 = 0.025;
/// Lines sit 10 text units apart (a glyph row is 9 and one unit is left between lines; measured
/// on real frames of 2 and 4 line texts).
const LINE_HEIGHT: f32 = 10.0;
/// Real frames put the text and its box one text unit right of the name tag layout (the best
/// shift of our frames onto the real ones was 1 to 2 screen pixels, a unit being 1.7 at 5 blocks).
const TEXT_SHIFT: f32 = 1.0;
/// Frames for which a full sheet of letters stays as it is, so that texts with more letters than it
/// holds do not fill it anew in every frame.
const FULL_FRAMES: u64 = 200;
/// The colour of a letter's shadow.
const SHADOW: f32 = 0.25;
const TICK: f32 = 0.05;
const FAR: f32 = 4096.0;
/// Blocks at view range 1.
const BASE_RANGE: f64 = 64.0;
const MAX_STATES: usize = 1024;
/// How much wider than the view [`wide_view`] is. A hit rolls the view by at most 14 degrees,
/// which needs 1.9 on a screen of 32 to 9.
const WIDER: f32 = 2.0;
/// How far in blocks the bobbing view may be from the camera, with room to spare.
const VIEW_SWAY: f32 = 0.5;
/// How far text units may stick out of the box of their text: a slanted letter, its shadow.
const TEXT_MARGIN: f32 = 4.0;

#[derive(Debug, Clone, PartialEq)]
struct Line {
    spans: Vec<Span>,
    width: f32,
}

/// A laid out line: its letters and the strokes through and under them.
#[derive(Debug)]
struct Row {
    glyphs: Vec<(u8, f32, [f32; 4], bool)>,
    /// What the sheet of the name tags does not have.
    letters: Vec<(WorldLetter, [f32; 4])>,
    strokes: Vec<LabelLine>,
    width: f32,
}

#[derive(Debug)]
struct Layout {
    text: Nbt,
    line_width: i32,
    rows: Vec<Row>,
    width: f32,
}

#[derive(Debug)]
struct Move {
    from: Transformation,
    to: Transformation,
    start: f32,
    duration: f32,
    seen: u64,
    /// The entity it is of: an id is given away again ([`EntityStore::arrival`]).
    arrival: u64,
    /// It is in [`Interpolator::changed`].
    changed: bool,
    /// The matrix of `to`, kept once it is reached: most displays never move.
    settled: Option<Mat4>,
}

impl Move {
    fn arrived(&self, clock: f32) -> bool {
        self.duration <= 0.0 || clock - self.start >= self.duration
    }

    fn at(&self, clock: f32) -> Transformation {
        if self.arrived(clock) {
            return self.to;
        }
        let progress = ((clock - self.start) / self.duration).clamp(0.0, 1.0);
        blend(&self.from, &self.to, progress)
    }

    fn matrix(&mut self, clock: f32) -> Mat4 {
        if !self.arrived(clock) {
            return transform_matrix(&self.at(clock));
        }
        let to = self.to;
        *self.settled.get_or_insert_with(|| transform_matrix(&to))
    }
}

/// Where each display's transformation is now: a changed target is approached from what was drawn,
/// after the synched delay, over the synched duration.
#[derive(Debug, Default)]
pub struct Interpolator {
    moves: FxHashMap<i32, Move>,
    /// The displays the server sent data of since the last frame.
    changed: Vec<i32>,
    /// How many may be kept before those out of sight are dropped.
    room: usize,
    frame: u64,
    clock: f32,
}

impl Interpolator {
    /// Starts a frame `dt` seconds after the last.
    pub fn advance(&mut self, dt: f32, entities: &EntityStore) {
        self.frame = self.frame.wrapping_add(1);
        self.clock += dt.max(0.0);
        // Drops the states not seen last frame once there are more than there is room for, which
        // then grows with what is in use: a frame seldom has to go through all of them.
        if self.moves.len() > self.room.max(MAX_STATES) {
            let frame = self.frame;
            self.moves.retain(|_, state| state.seen + 1 >= frame);
            self.room = self.moves.len() * 2;
        }
        let mut changed = std::mem::take(&mut self.changed);
        for entity in changed.drain(..).filter_map(|id| entities.get(id)) {
            let arrival = entities.arrival(entity.id);
            self.aim(entity.id, arrival, &display::base(entity));
        }
        self.changed = changed;
    }

    pub fn clear(&mut self) {
        self.moves.clear();
        self.changed.clear();
    }

    /// The server sent data of entity `id`. A display that was drawn before moves on from then,
    /// also behind the player's back.
    pub fn data_changed(&mut self, id: i32) {
        if let Some(state) = self.moves.get_mut(&id)
            && !std::mem::replace(&mut state.changed, true)
        {
            self.changed.push(id);
        }
    }

    /// The matrix display `id` is drawn with this frame.
    pub fn matrix(&mut self, id: i32, arrival: u64, base: &display::DisplayBase) -> Mat4 {
        let (state, clock) = self.aim(id, arrival, base);
        state.matrix(clock)
    }

    /// Points display `id` at its synched transformation. Returns the way there and the time.
    fn aim(&mut self, id: i32, arrival: u64, base: &display::DisplayBase) -> (&mut Move, f32) {
        let clock = self.clock;
        let target = base.transformation;
        let fresh = || Move {
            from: target,
            to: target,
            start: clock,
            duration: 0.0,
            seen: 0,
            arrival,
            changed: false,
            settled: None,
        };
        let state = self.moves.entry(id).or_insert_with(fresh);
        if state.arrival != arrival {
            *state = fresh();
        }
        state.seen = self.frame;
        state.changed = false;
        if state.to != target {
            state.from = state.at(clock);
            state.to = target;
            state.start = clock + base.interpolation_delay.max(0) as f32 * TICK;
            state.duration = base.transform_duration.max(0) as f32 * TICK;
            state.settled = None;
        }
        (state, clock)
    }
}

/// What decides whether a display is drawn, read ahead of the rest of its entity data
/// ([`display::base`] looks up fifteen entries).
#[derive(Debug, Clone, Copy)]
pub struct Reach {
    pub view_range: f32,
    width: f32,
    height: f32,
}

impl Reach {
    pub fn of(entity: &Entity) -> Self {
        let float = |index: u8, default: f32| match entity.metadata.get(&index) {
            Some(EntityDataValue::Float(v)) if v.is_finite() => *v,
            _ => default,
        };
        Self {
            view_range: float(display::META_VIEW_RANGE, 1.0),
            width: float(display::META_WIDTH, 0.0),
            height: float(display::META_HEIGHT, 0.0),
        }
    }

    /// Whether a display at `position` (relative to the render origin) is drawn: its culling box
    /// of `width` and `height` must be in view, and a box without a size is never culled.
    pub fn in_view(&self, position: Vec3, frustum: &Frustum) -> bool {
        let (width, height) = (self.width, self.height);
        if !(width > 0.0 && height > 0.0) {
            return true;
        }
        let half = Vec3::new(width / 2.0, 0.0, width / 2.0);
        frustum.intersects_aabb(position - half, position + half + Vec3::Y * height)
    }
}

/// The camera's view widened past every sway of the drawn one (bobbing, the roll of a hit,
/// nausea). What a display draws outside of it cannot be on the screen; most displays have no
/// culling box of their own. `None` with `MAKO_ENTITY_CULL=0`: everything is drawn.
pub fn wide_view(camera: &Camera, aspect: f32) -> Option<Frustum> {
    static ON: LazyLock<bool> =
        LazyLock::new(|| std::env::var_os("MAKO_ENTITY_CULL").is_none_or(|value| value != "0"));
    if !*ON {
        return None;
    }
    let mut wide = *camera;
    wide.fov_y = 2.0 * ((camera.fov_y * 0.5).tan() * WIDER).atan();
    let view_proj = wide.relative_view_proj_reaching(aspect, Mat4::IDENTITY, FAR);
    Some(Frustum::from_view_proj(&view_proj))
}

/// Whether the box around `middle` that reaches `half` to each side may be in view once `matrix`
/// placed it.
pub fn box_in_view(matrix: &Mat4, middle: Vec3, half: Vec3, view: &Frustum) -> bool {
    let at = matrix.transform_point3(middle);
    let reach = matrix.x_axis.truncate().abs() * half.x
        + matrix.y_axis.truncate().abs() * half.y
        + matrix.z_axis.truncate().abs() * half.z
        + Vec3::splat(VIEW_SWAY);
    view.intersects_aabb(at - reach, at + reach)
}

pub struct DisplayScene<'a> {
    pub world: &'a World,
    /// Where the entities are this frame.
    pub motions: &'a Motions,
    pub camera: &'a Camera,
    pub aspect: f32,
    pub lang: &'a Lang,
    pub dt: f32,
    pub draw_range: crate::v774_draw_range::DrawRange,
    /// Light colour for a sky and a block light level.
    pub light: &'a dyn Fn(u8, u8) -> [f32; 3],
}

#[derive(Debug)]
pub struct Displays {
    kinds: ById<Option<Kind>>,
    font: BitmapFont,
    letters: WorldLetters,
    layouts: FxHashMap<i32, (Layout, u64)>,
    motion: Interpolator,
    frame: u64,
    /// The frame in which the cells of the letters were last given out anew.
    filled: u64,
}

impl Default for Displays {
    fn default() -> Self {
        Self {
            kinds: ById::default(),
            font: BitmapFont::from_atlas(&[]),
            letters: WorldLetters::default(),
            layouts: FxHashMap::default(),
            motion: Interpolator::default(),
            frame: 0,
            filled: 0,
        }
    }
}

fn spans_of(flat: Vec<FlatSpan>) -> Vec<Span> {
    flat.into_iter()
        .map(|span| Span {
            text: span.text,
            color: rgb(span.color),
            format: Format {
                bold: span.bold,
                italic: span.marks & MARK_ITALIC != 0,
                underline: span.marks & MARK_UNDERLINE != 0,
                strike: span.marks & MARK_STRIKE != 0,
                ..Format::default()
            },
        })
        .collect()
}

/// The sheet of the name tags, and the game's whole font for what that does not have.
struct Fonts<'a> {
    sheet: &'a BitmapFont,
    letters: &'a mut WorldLetters,
}

impl Fonts<'_> {
    /// How far `c` moves the pen, and its ink when it is not on the sheet.
    fn letter(&mut self, c: char, bold: bool) -> Option<(f32, Option<LetterInk>)> {
        if c.is_ascii() {
            return None;
        }
        let letter = self.letters.letter(c)?;
        let bold = if bold { 1.0 } else { 0.0 };
        Some((letter.advance + bold, letter.ink))
    }

    fn width(&mut self, text: &str, bold: bool) -> f32 {
        text.chars()
            .map(|c| match self.letter(c, bold) {
                Some((advance, _)) => advance,
                None => self.sheet.char_advance_styled(c, bold),
            })
            .sum()
    }
}

/// Breaks `spans` at newlines and, between words, where a line would pass `max` text units.
fn wrap(font: &mut Fonts<'_>, spans: &[Span], max: f32) -> Vec<Line> {
    let mut lines = Vec::new();
    let mut current: Vec<Span> = Vec::new();
    let mut width = 0.0f32;
    let finish =
        |font: &mut Fonts<'_>, current: &mut Vec<Span>, width: &mut f32, lines: &mut Vec<Line>| {
            // A trailing space is not part of the line.
            let mut trimmed = *width;
            if let Some(last) = current.last_mut()
                && last.text.ends_with(' ')
            {
                last.text.pop();
                trimmed -= font.width(" ", last.format.bold);
            }
            lines.push(Line {
                spans: std::mem::take(current),
                width: trimmed.max(0.0),
            });
            *width = 0.0;
        };
    for span in spans {
        let mut segments = span.text.split('\n').peekable();
        while let Some(segment) = segments.next() {
            for word in segment.split_inclusive(' ') {
                let w = font.width(word, span.format.bold);
                let w_trim = if word.ends_with(' ') {
                    w - font.width(" ", span.format.bold)
                } else {
                    w
                };
                if width > 0.0 && width + w_trim > max {
                    finish(font, &mut current, &mut width, &mut lines);
                }
                width += w;
                current.push(Span {
                    text: word.to_string(),
                    color: span.color,
                    format: span.format,
                });
            }
            if segments.peek().is_some() {
                finish(font, &mut current, &mut width, &mut lines);
            }
        }
    }
    if !current.is_empty() || lines.is_empty() {
        finish(font, &mut current, &mut width, &mut lines);
    }
    lines
}

fn lerp3(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}

fn quat(q: [f32; 4]) -> Quat {
    let q = Quat::from_xyzw(q[0], q[1], q[2], q[3]);
    if q.length_squared() > 1e-12 {
        q.normalize()
    } else {
        Quat::IDENTITY
    }
}

/// The transformation `p` of the way (0 to 1) from `a` to `b`.
pub fn blend(a: &Transformation, b: &Transformation, p: f32) -> Transformation {
    let q = |x: [f32; 4], y: [f32; 4]| quat(x).slerp(quat(y), p).to_array();
    Transformation {
        translation: lerp3(a.translation, b.translation, p),
        scale: lerp3(a.scale, b.scale, p),
        left: q(a.left, b.left),
        right: q(a.right, b.right),
    }
}

/// The matrix of a transformation: translate, left rotation, scale, right rotation.
pub fn transform_matrix(t: &Transformation) -> Mat4 {
    Mat4::from_translation(Vec3::from_array(t.translation))
        * Mat4::from_quat(quat(t.left))
        * Mat4::from_scale(Vec3::from_array(t.scale))
        * Mat4::from_quat(quat(t.right))
}

/// The turns that point the front (+Z) of displays the way their billboard modes ask, for one
/// view direction of the camera.
#[derive(Debug, Clone, Copy)]
pub struct Billboards {
    vertical: Mat4,
    tilt: Mat4,
    center: Mat4,
}

impl Billboards {
    pub fn new(forward: Vec3) -> Self {
        let flat = Vec3::new(forward.x, 0.0, forward.z);
        let camera_yaw = if flat.length_squared() > 1e-10 {
            // The front must point back at the viewer: -forward.
            (-flat.x).atan2(-flat.z)
        } else {
            0.0
        };
        let camera_pitch = (-forward.y).clamp(-1.0, 1.0).asin();
        let vertical = Mat4::from_rotation_y(camera_yaw);
        let tilt = Mat4::from_rotation_x(-camera_pitch);
        Self {
            vertical,
            tilt,
            center: vertical * tilt,
        }
    }

    /// The turn of a display with its own `yaw` and `pitch`.
    pub fn turn(&self, mode: Billboard, yaw: f32, pitch: f32) -> Mat4 {
        match mode {
            Billboard::Fixed if yaw == 0.0 && pitch == 0.0 => Mat4::IDENTITY,
            Billboard::Fixed => {
                Mat4::from_rotation_y(-yaw.to_radians()) * Mat4::from_rotation_x(pitch.to_radians())
            }
            Billboard::Vertical => self.vertical,
            Billboard::Horizontal => Mat4::from_rotation_y(-yaw.to_radians()) * self.tilt,
            Billboard::Center => self.center,
        }
    }
}

/// Rotation that points a display's front (+Z) the way its billboard mode asks. `forward` is the
/// camera's view direction.
pub fn billboard_rotation(mode: Billboard, yaw: f32, pitch: f32, forward: Vec3) -> Mat4 {
    Billboards::new(forward).turn(mode, yaw, pitch)
}

/// Puts the letters of a line in their places.
fn row_of(font: &mut Fonts<'_>, line: &Line) -> Row {
    let mut row = Row {
        glyphs: Vec::new(),
        letters: Vec::new(),
        strokes: Vec::new(),
        width: line.width,
    };
    let mut pen = 0.0f32;
    for Span {
        text,
        color,
        format,
    } in &line.spans
    {
        let start = pen;
        for c in text.chars() {
            let Some((advance, ink)) = font.letter(c, format.bold) else {
                let (code, advance, echo) = font.sheet.label_char(c, *format);
                row.glyphs.push((code, pen, *color, format.italic));
                if let Some(dx) = echo {
                    row.glyphs.push((code, pen + dx, *color, format.italic));
                }
                pen += advance;
                continue;
            };
            let copies = if format.bold { 2 } else { 1 };
            for x in (0..copies).map(|copy| pen + copy as f32) {
                if let Some(ink) = ink {
                    let letter = WorldLetter {
                        cell: ink.cell,
                        at: [x, ink.top],
                        size: ink.size,
                        texels: ink.texels,
                        italic: format.italic,
                    };
                    row.letters.push((letter, *color));
                }
            }
            pen += advance;
        }
        let stroke = |from, y| LabelLine {
            from,
            to: pen,
            y,
            color: *color,
        };
        if format.strike {
            row.strokes.push(stroke(start, 3.0));
        }
        if format.underline {
            row.strokes.push(stroke(start - 1.0, 8.0));
        }
    }
    row
}

fn lay_out(font: &mut Fonts<'_>, text: &Nbt, lang: &Lang, line_width: i32) -> Layout {
    let spans = spans_of(flatten(text, lang));
    let lines = wrap(font, &spans, line_width.max(1) as f32);
    let width = lines.iter().map(|l| l.width).fold(0.0, f32::max);
    let rows = lines.iter().map(|line| row_of(font, line)).collect();
    Layout {
        text: text.clone(),
        line_width,
        rows,
        width,
    }
}

fn argb(value: u32) -> [f32; 4] {
    let channel = |shift: u32| ((value >> shift) & 0xff) as f32 / 255.0;
    [channel(16), channel(8), channel(0), channel(24)]
}

impl Displays {
    pub fn set_font(&mut self, sheet: &mako_assets::Image) {
        self.font = BitmapFont::from_sheet(sheet);
        self.layouts.clear();
    }

    /// The game's whole font, for the letters the sheet does not have.
    pub fn set_text_font(&mut self, font: Option<Arc<McFont>>) {
        self.letters.set_font(font);
        self.layouts.clear();
    }

    /// The letters that have to be written into the entity sheet before the next frame is drawn.
    pub fn letters(&mut self) -> &mut WorldLetters {
        &mut self.letters
    }

    pub fn clear(&mut self) {
        self.layouts.clear();
        self.motion.clear();
    }

    pub fn data_changed(&mut self, id: i32) {
        self.motion.data_changed(id);
    }

    /// Adds this frame's displays to `mesh` (which the name tags cleared).
    pub fn fill(&mut self, scene: &DisplayScene<'_>, mesh: &mut EntityMesh) {
        self.frame = self.frame.wrapping_add(1);
        self.motion.advance(scene.dt, &scene.world.entities);
        if self.letters.is_full() && self.frame.wrapping_sub(self.filled) > FULL_FRAMES {
            self.filled = self.frame;
            self.letters.start_over();
            self.layouts.clear();
        }
        let world = scene.world;
        let camera = scene.camera;
        let eye = camera.eye();
        let origin = camera.render_origin().as_dvec3();
        let billboards = Billboards::new(camera.forward());
        let wide = wide_view(camera, scene.aspect);
        mesh.set_origin(camera.render_origin());
        let view_proj = camera.relative_view_proj_reaching(scene.aspect, Mat4::IDENTITY, FAR);
        let frustum = Frustum::from_view_proj(&view_proj);
        self.kinds.begin();
        for entity in world.entities.iter() {
            let name = || world.entity_kind_name(entity.kind);
            let kind = self.kinds.get(entity.kind, name, display::kind_of);
            if kind != Some(Some(Kind::Text)) {
                continue;
            }
            let reach = Reach::of(entity);
            let at = scene.motions.placement(entity);
            let position = DVec3::from_array(at.position);
            let range = scene.draw_range.factor()
                * BASE_RANGE
                * f64::from(reach.view_range.clamp(0.0, 64.0));
            if position.distance_squared(eye) >= range * range {
                continue;
            }
            // Out of view a display moves on and keeps its layout.
            let base = display::base(entity);
            let arrival = world.entities.arrival(entity.id);
            let (transformation, clock) = self.motion.aim(entity.id, arrival, &base);
            if let Some((_, seen)) = self.layouts.get_mut(&entity.id) {
                *seen = self.frame;
            }
            let relative = (position - origin).as_vec3();
            if !reach.in_view(relative, &frustum) {
                continue;
            }
            let Some(text) = display::text(entity) else {
                continue;
            };
            let style = display::text_style(entity);
            let known = self
                .layouts
                .get(&entity.id)
                .is_some_and(|(l, _)| l.line_width == style.line_width && &l.text == text);
            if !known {
                let mut fonts = Fonts {
                    sheet: &self.font,
                    letters: &mut self.letters,
                };
                let layout = lay_out(&mut fonts, text, scene.lang, style.line_width);
                self.layouts.insert(entity.id, (layout, self.frame));
            }
            let Some((layout, _)) = self.layouts.get(&entity.id) else {
                continue;
            };
            // The box ends at the last line's glyph row, so n lines are n * 10 - 1 tall.
            let height = layout.rows.len() as f32 * LINE_HEIGHT - 1.0;
            let half = (layout.width / 2.0).trunc();
            let m = Mat4::from_translation(relative)
                * billboards.turn(base.billboard, at.yaw, at.pitch)
                * transformation.matrix(clock)
                * Mat4::from_scale(Vec3::splat(TEXT_SCALE))
                * Mat4::from_translation(Vec3::new(TEXT_SHIFT, height, 0.0));
            if let Some(wide) = &wide {
                let middle = Vec3::new(layout.width / 2.0 - half, -height / 2.0, 0.0);
                let reach = Vec3::new(layout.width / 2.0, height / 2.0, 0.0)
                    + Vec3::new(TEXT_MARGIN, TEXT_MARGIN, 0.0);
                if !box_in_view(&m, middle, reach, wide) {
                    continue;
                }
            }
            let light = match base.brightness {
                Some((block, sky)) => (scene.light)(sky, block),
                None => {
                    let [x, y, z] = at.position.map(|v| v.floor() as i32);
                    let sky = world.sky_light(x, y, z).unwrap_or(15);
                    let block = world.block_light(x, y, z).unwrap_or(0);
                    (scene.light)(sky, block)
                }
            };
            let alpha = if style.opacity <= 3 {
                1.0
            } else {
                f32::from(style.opacity) / 255.0
            };
            let background = if style.default_background {
                display::DEFAULT_BACKGROUND
            } else {
                style.background
            };
            // Without a text there is no background either (`1.21.11-shots-shadow`, oracle run 52188320839).
            if background >> 24 != 0 && layout.width > 0.0 {
                // It takes the light like the letters on it (`1.21.11-shots-boss-light/02_night`,
                // oracle run 52323078224: white letters on white cannot be told apart).
                let [r, g, b, a] = argb(background);
                mesh.display_rect(
                    &m,
                    style.see_through,
                    [-half - 1.0, -1.0, -half + layout.width, height],
                    [r * light[0], g * light[1], b * light[2], a],
                );
            }
            for (index, row) in layout.rows.iter().enumerate() {
                let left = match style.align {
                    Align::Center => -(row.width / 2.0).trunc(),
                    Align::Left => -half,
                    Align::Right => -half + layout.width - row.width,
                };
                let tint = move |[r, g, b, a]: [f32; 4]| {
                    [r * light[0], g * light[1], b * light[2], a * alpha]
                };
                let y = index as f32 * LINE_HEIGHT;
                for (letter, color) in &row.letters {
                    let color = tint(*color);
                    if style.shadow {
                        let [r, g, b, a] = color;
                        let dark = [r * SHADOW, g * SHADOW, b * SHADOW, a];
                        let below = (left + 1.0, y + 1.0);
                        mesh.display_letter(&m, style.see_through, below, letter, dark);
                    }
                    mesh.display_letter(&m, style.see_through, (left, y), letter, color);
                }
                let glyphs = row.glyphs.iter();
                let strokes = row.strokes.iter();
                mesh.display_line(
                    &m,
                    style.see_through,
                    (left, y),
                    style.shadow,
                    (
                        glyphs.map(move |&(c, x, color, i)| (c, x, tint(color), i)),
                        strokes.map(move |line| LabelLine {
                            color: tint(line.color),
                            ..*line
                        }),
                    ),
                );
            }
        }
        if self.layouts.len() > MAX_STATES {
            let frame = self.frame;
            self.layouts.retain(|_, (_, seen)| *seen == frame);
        }
    }
}

#[cfg(test)]
mod tests {
    use mako_protocol::v774::entities::LpVec3;
    use mako_protocol::v774::entities::clientbound::SpawnEntity;
    use mako_protocol::v774::metadata::EntityDataEntry;
    use mako_protocol::v774::metadata::clientbound::SetEntityData;

    use super::*;

    fn spans(text: &str) -> Vec<Span> {
        vec![Span {
            text: text.to_string(),
            color: rgb(0xffffff),
            format: Format::default(),
        }]
    }

    #[test]
    fn letters_beyond_the_sheet_have_their_width_and_their_place() {
        let file =
            br#"{"providers": [{"type": "space", "advances": {"\u00e4": 9, "\u65e5": 12}}]}"#;
        let mut read = |path: &str| path.ends_with("font/default.json").then(|| file.to_vec());
        let sheet = BitmapFont::from_atlas(&[]);
        let mut letters = WorldLetters::default();
        letters.set_font(McFont::load(&mut read).map(Arc::new));
        let mut font = Fonts {
            sheet: &sheet,
            letters: &mut letters,
        };
        let a = sheet.char_advance_styled('a', false);
        assert_eq!(font.width("a\u{e4}\u{65e5}", false), a + 21.0);
        assert_eq!(font.width("\u{e4}", true), 10.0);
        let lines = wrap(&mut font, &spans("\u{e4}\u{e4} \u{e4}\u{e4}"), 30.0);
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].width, 18.0);
        let row = row_of(&mut font, &lines[0]);
        assert_eq!((row.glyphs.len(), row.width), (0, 18.0));
    }

    #[test]
    fn newlines_and_the_line_width_break_lines() {
        let font = BitmapFont::from_atlas(&[]);
        let mut letters = WorldLetters::default();
        let mut font = Fonts {
            sheet: &font,
            letters: &mut letters,
        };
        let lines = wrap(&mut font, &spans("ab\ncd"), 200.0);
        assert_eq!(lines.len(), 2);
        let long = wrap(&mut font, &spans("aaaa bbbb cccc"), 40.0);
        assert!(long.len() >= 2);
        assert!(long.iter().all(|l| l.width <= 40.0));
        assert!(
            long.iter()
                .all(|l| !l.spans.last().unwrap().text.ends_with(' '))
        );
        assert_eq!(wrap(&mut font, &spans(""), 200.0).len(), 1);
    }

    impl Interpolator {
        /// The transformation display `id` is drawn with this frame.
        fn current(
            &mut self,
            id: i32,
            arrival: u64,
            base: &display::DisplayBase,
        ) -> Transformation {
            let (state, clock) = self.aim(id, arrival, base);
            state.at(clock)
        }
    }

    #[test]
    fn a_changed_transformation_moves_over_its_duration_after_its_delay() {
        let nothing = EntityStore::new();
        let mut displays = Interpolator::default();
        let mut base = display::DisplayBase {
            transformation: Transformation::default(),
            interpolation_delay: 2,
            transform_duration: 20,
            position_duration: 0,
            billboard: Billboard::Fixed,
            brightness: None,
            view_range: 1.0,
            shadow_radius: 0.0,
            shadow_strength: 1.0,
            width: 0.0,
            height: 0.0,
            glow_color: -1,
        };
        assert_eq!(displays.current(1, 1, &base).scale, [1.0; 3]);
        base.transformation.scale = [3.0; 3];
        displays.advance(0.05, &nothing);
        // Before the delay is over it has not moved.
        assert_eq!(displays.current(1, 1, &base).scale, [1.0; 3]);
        // The delay (0.1 s) and half the duration (0.5 s).
        displays.advance(0.1 + 0.5, &nothing);
        let half = displays.current(1, 1, &base).scale[0];
        assert!((half - 2.0).abs() < 1e-4, "{half}");
        displays.advance(5.0, &nothing);
        assert_eq!(displays.current(1, 1, &base).scale, [3.0; 3]);
    }

    #[test]
    fn a_settled_display_keeps_the_matrix_of_its_transformation() {
        let nothing = EntityStore::new();
        let mut displays = Interpolator::default();
        let mut base = display::base(&display_entity());
        base.transformation.translation = [0.5, 0.0, -2.0];
        base.transformation.left = [0.0, 0.6, 0.0, 0.8];
        base.transform_duration = 10;
        assert_eq!(
            displays.matrix(1, 1, &base),
            transform_matrix(&base.transformation)
        );
        base.transformation.scale = [2.0; 3];
        displays.advance(0.05, &nothing);
        displays.matrix(1, 1, &base);
        displays.advance(0.25, &nothing);
        let half = displays.current(1, 1, &base);
        assert!((half.scale[0] - 1.5).abs() < 1e-4, "{half:?}");
        assert_eq!(displays.matrix(1, 1, &base), transform_matrix(&half));
        displays.advance(1.0, &nothing);
        assert_eq!(
            displays.matrix(1, 1, &base),
            transform_matrix(&base.transformation)
        );
        assert_eq!(
            displays.matrix(1, 1, &base),
            transform_matrix(&base.transformation)
        );
    }

    #[test]
    fn states_out_of_sight_go_once_there_are_too_many() {
        let nothing = EntityStore::new();
        let mut displays = Interpolator::default();
        let base = display::base(&display_entity());
        displays.advance(0.0, &nothing);
        for id in 0..=MAX_STATES as i32 {
            displays.current(id, 1, &base);
        }
        displays.advance(0.0, &nothing);
        assert_eq!(displays.moves.len(), MAX_STATES + 1, "all were just seen");
        displays.advance(0.0, &nothing);
        // Room for twice as many: nothing is looked through until they fill it.
        assert_eq!(displays.moves.len(), MAX_STATES + 1);
        for id in 0..=2 * (MAX_STATES as i32 + 1) {
            displays.current(-id, 1, &base);
        }
        displays.advance(0.0, &nothing);
        assert_eq!(displays.moves.len(), 2 * (MAX_STATES + 1) + 1);
        assert!(!displays.moves.contains_key(&5));
    }

    /// A door that opens while the player looks away is open when it turns round.
    #[test]
    fn a_display_moves_on_while_nobody_looks() {
        let mut store = display_store();
        let mut displays = Interpolator::default();
        displays.matrix(1, 1, &display::base(store.get(1).unwrap()));
        let data = &mut store.get_mut(1).unwrap().metadata;
        data.insert(display::META_SCALE, EntityDataValue::Vector3([3.0; 3]));
        data.insert(display::META_TRANSFORM_DURATION, EntityDataValue::Int(20));
        displays.data_changed(1);
        // Of one that was never drawn there is nothing to go on from.
        displays.data_changed(2);
        displays.advance(0.05, &store);
        displays.advance(0.5, &store);
        let base = display::base(store.get(1).unwrap());
        assert!((displays.current(1, 1, &base).scale[0] - 2.0).abs() < 1e-4);
        displays.advance(0.5, &store);
        assert_eq!(displays.current(1, 1, &base).scale, [3.0; 3]);
    }

    #[test]
    fn a_display_with_the_id_of_an_older_one_starts_on_its_own() {
        let mut store = display_store();
        let mut displays = Interpolator::default();
        let mut base = display::base(store.get(1).unwrap());
        base.transform_duration = 20;
        displays.matrix(1, store.arrival(1), &base);
        store.spawn(&new_display());
        displays.advance(0.05, &store);
        base.transformation.scale = [3.0; 3];
        let arrival = store.arrival(1);
        assert_eq!(displays.current(1, arrival, &base).scale, [3.0; 3]);
        // And the old world's are gone with it.
        displays.clear();
        base.transformation.scale = [5.0; 3];
        assert_eq!(displays.current(1, arrival, &base).scale, [5.0; 3]);
    }

    fn new_display() -> SpawnEntity {
        SpawnEntity {
            entity_id: 1,
            uuid: 1,
            kind: 0,
            position: [0.0; 3],
            velocity: LpVec3([0.0; 3]),
            pitch: 0,
            yaw: 0,
            head_yaw: 0,
            data: 0,
        }
    }

    fn display_store() -> EntityStore {
        let mut store = EntityStore::new();
        store.spawn(&new_display());
        store
    }

    fn display_entity() -> Entity {
        display_store().get(1).unwrap().clone()
    }

    #[test]
    fn what_decides_the_culling_is_read_like_the_whole_entity_data() {
        let mut entity = display_entity();
        let same = |entity: &Entity| {
            let (reach, base) = (Reach::of(entity), display::base(entity));
            assert_eq!(reach.view_range, base.view_range);
            assert_eq!([reach.width, reach.height], [base.width, base.height]);
        };
        same(&entity);
        for (index, value) in [
            (display::META_VIEW_RANGE, EntityDataValue::Float(f32::NAN)),
            (display::META_WIDTH, EntityDataValue::Float(2.0)),
            (display::META_HEIGHT, EntityDataValue::Float(3.0)),
        ] {
            entity.metadata.insert(index, value);
            same(&entity);
        }
    }

    #[test]
    fn a_box_is_left_out_only_well_off_the_screen() {
        let camera = Camera::new(Vec3::new(0.0, 64.0, 0.0), 0.0, 0.0);
        let aspect = 16.0 / 9.0;
        let Some(wide) = wide_view(&camera, aspect) else {
            return;
        };
        let eye = camera.eye_offset();
        let seen = |at: Vec3, grow: f32| {
            let matrix = Mat4::from_translation(at) * Mat4::from_scale(Vec3::splat(grow));
            box_in_view(&matrix, Vec3::ZERO, Vec3::splat(0.5), &wide)
        };
        let ahead = camera.forward() * 10.0;
        let side = camera.forward().cross(Vec3::Y) * 10.0;
        assert!(seen(eye + ahead, 1.0));
        assert!(!seen(eye - ahead, 1.0), "behind");
        assert!(seen(eye - ahead, 30.0), "a huge one reaches the view");
        // The edge of the screen and what a sway may bring in.
        let edge = (camera.fov_y / 2.0).tan() * aspect;
        assert!(seen(eye + ahead + side * edge * 1.5, 1.0));
        assert!(!seen(eye + ahead + side * edge * 3.0, 1.0));
    }

    #[test]
    fn billboards_turn_the_front_toward_the_viewer() {
        let toward_camera = |m: Mat4| m.transform_vector3(Vec3::Z);
        // Looking along +Z, so the front must point along -Z.
        let center = billboard_rotation(Billboard::Center, 0.0, 0.0, Vec3::Z);
        assert!((toward_camera(center) + Vec3::Z).length() < 1e-5);
        // A fixed display at yaw 0 faces south (+Z); at yaw 180 north.
        let fixed = billboard_rotation(Billboard::Fixed, 180.0, 0.0, Vec3::Z);
        assert!((toward_camera(fixed) + Vec3::Z).length() < 1e-5);
        // Vertical ignores the camera's pitch.
        let down = Vec3::new(1.0, -1.0, 0.0).normalize();
        let vertical = billboard_rotation(Billboard::Vertical, 0.0, 0.0, down);
        assert!(toward_camera(vertical).y.abs() < 1e-5);
        assert!(toward_camera(vertical).x < -0.99);
    }

    /// A world with these, numbered from 7 on.
    fn world_with(kinds: &[&str], position: [f64; 3]) -> World {
        use mako_protocol::v774::configuration::{Registry, RegistryEntry};
        let mut world = World::new(mako_world_v774::Dimension::OVERWORLD);
        let registries = vec![Registry {
            id: "minecraft:entity_type".into(),
            entries: kinds
                .iter()
                .map(|kind| RegistryEntry {
                    id: (*kind).into(),
                    data: None,
                })
                .collect(),
        }];
        world.registries = mako_world_v774::RegistryLookups::from_registries(&registries, &[])
            .expect("valid registry");
        for kind in 0..kinds.len() as i32 {
            world.entities.spawn(&SpawnEntity {
                entity_id: 7 + kind,
                uuid: 7 + kind as u128,
                kind,
                position,
                velocity: LpVec3([0.0; 3]),
                pitch: 0,
                yaw: 0,
                head_yaw: 0,
                data: 0,
            });
        }
        world
    }

    fn scene<'a>(
        world: &'a World,
        motions: &'a Motions,
        camera: &'a Camera,
        lang: &'a Lang,
        light: &'a dyn Fn(u8, u8) -> [f32; 3],
    ) -> DisplayScene<'a> {
        DisplayScene {
            world,
            motions,
            camera,
            aspect: 16.0 / 9.0,
            lang,
            dt: 0.0,
            draw_range: Default::default(),
            light,
        }
    }

    fn say(world: &mut World, text: &str) {
        world.entities.apply_metadata(&SetEntityData {
            entity_id: 7,
            entries: vec![EntityDataEntry {
                index: display::META_TEXT,
                value: EntityDataValue::Component(Box::new(Nbt::String(text.into()))),
            }],
        });
    }

    /// The holograms of servers: a text that rides an armor stand gets no place of its own.
    #[test]
    fn a_text_on_a_stand_is_where_the_stand_is() {
        let mut world = world_with(
            &["minecraft:text_display", "minecraft:armor_stand"],
            [0.0, 64.0, 500.0],
        );
        say(&mut world, "Hi");
        world.entities.get_mut(8).unwrap().passengers = vec![7];
        let mut motions = Motions::default();
        motions.track_rules(&world.entities, |entity| {
            mako_world_v774::motion_rules(world.entity_kind_name(entity.kind).unwrap())
        });
        let camera = Camera::new(Vec3::new(0.0, 64.0, 0.0), std::f32::consts::PI, 0.0);
        let lang = Lang::new();
        let light = |_: u8, _: u8| [1.0; 3];
        let mut displays = Displays::default();
        let mut drawn = |world: &World, motions: &Motions| {
            let mut mesh = EntityMesh::default();
            displays.fill(&scene(world, motions, &camera, &lang, &light), &mut mesh);
            !mesh.is_empty()
        };
        motions.advance(0.05, &world.entities);
        assert!(!drawn(&world, &motions), "too far away");
        world.entities.get_mut(8).unwrap().position = [0.0, 62.0, 5.0];
        for _ in 0..2 {
            motions.advance(0.05, &world.entities);
        }
        assert!(drawn(&world, &motions));
    }

    #[test]
    fn a_text_display_fills_the_mesh_with_its_background_and_glyphs() {
        let mut world = world_with(&["minecraft:text_display"], [0.0, 64.0, 5.0]);
        // Looking at the text: what is behind the camera is left out.
        let camera = Camera::new(Vec3::new(0.0, 64.0, 0.0), std::f32::consts::PI, 0.0);
        let lang = Lang::new();
        let light = |_: u8, _: u8| [1.0; 3];
        let mut displays = Displays::default();
        let motions = Motions::default();
        let mut mesh = EntityMesh::default();
        // No text yet: nothing to draw.
        displays.fill(&scene(&world, &motions, &camera, &lang, &light), &mut mesh);
        assert!(mesh.is_empty());
        say(&mut world, "");
        displays.fill(&scene(&world, &motions, &camera, &lang, &light), &mut mesh);
        assert!(mesh.is_empty());
        say(&mut world, "Hi");
        displays.fill(&scene(&world, &motions, &camera, &lang, &light), &mut mesh);
        assert!(!mesh.is_empty());
        // Beyond view range 1 (64 blocks) it is gone.
        world.entities.apply_metadata(&SetEntityData {
            entity_id: 7,
            entries: vec![EntityDataEntry {
                index: display::META_VIEW_RANGE,
                value: EntityDataValue::Float(0.01),
            }],
        });
        mesh.clear();
        displays.fill(&scene(&world, &motions, &camera, &lang, &light), &mut mesh);
        assert!(mesh.is_empty());
    }
}
