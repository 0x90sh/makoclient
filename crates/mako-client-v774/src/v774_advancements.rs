//! Advancements on the 1.21.11 client: the state from Update Advancements,
//! the toasts ("Advancement Made!") and the advancements screen.
//!
//! The packet layout and the toast and frame names follow the Minecraft Wiki
//! (Advancement, Java Edition protocol). The window, tabs, frames, tooltip
//! boxes, tiled background and toast are the jar's sprites; their places were
//! fitted to real frames (`1.21.11-shots-books`, scenarios `28` to `31`): the
//! window at 252 by 140 centred, the tree area 234 by 113 inside it at (9, 18),
//! the root of a tree centred in it, nodes 28 by 27 apart, the background tile
//! darkened to 0.694, the toast sliding in by `1 - p^2` over 600 ms. Everything
//! a server sends is capped in the packet decoder; here the tab and node counts
//! are capped once more so one packet cannot make the screen slow.

use std::collections::{HashMap, VecDeque};
use std::time::{Duration, Instant};

use mako_protocol::v774::screens::clientbound::{
    Advancement, FLAG_HIDDEN, FLAG_TOAST, FRAME_CHALLENGE, FRAME_GOAL, SelectAdvancementsTab,
    UpdateAdvancements,
};
use mako_protocol::v774::screens::serverbound::AdvancementTab;
use mako_protocol::v774::slot::Slot;
use mako_render::{Ui, Weight, rgb, rgba};
use winit::event::MouseButton;
use winit::keyboard::KeyCode;

use crate::v774_chat::{FlatSpan, draw_tooltip_title, flatten, wrap_spans};
use crate::v774_containers::{Background, ContainerTextures, Sprite, draw_item};
use crate::v774_hud::SlotIcon;
use crate::v774_options::{draw_button, draw_title, shadowed};
use crate::v774_server_hud::draw_spans;
use crate::v774_server_screens::{Outcome, ScreenSend};
use crate::widgets::Rect;

type Lang = HashMap<String, String>;

const MAX_TABS: usize = 32;
const TOAST_W: f32 = 160.0;
const TOAST_H: f32 = 32.0;
const TOAST_SHOWN: Duration = Duration::from_millis(5300);
const TOAST_SLIDE: Duration = Duration::from_millis(600);
/// The "Chat messages can't be verified" toast (real 1.21.11 frames, oracle run 50614914693):
/// 230x56 GUI pixels of `toast/system`, a nine-sliced 160x64 sprite (its mcmeta borders), the
/// title and the message wrapped at 200 pixels, 12 pixels a line. It takes two toast rows.
const NOTICE_W: f32 = 230.0;
const NOTICE_WRAP: f32 = 200.0;
const NOTICE_SHOWN: Duration = Duration::from_millis(10_000);
const NOTICE_ROWS: usize = 2;
const NOTICE_SOURCE: (f32, f32) = (160.0, 64.0);
/// Left, top, right, bottom.
const NOTICE_BORDER: [f32; 4] = [17.0, 30.0, 4.0, 4.0];
const MAX_TOASTS: usize = 16;
const WINDOW_W: f32 = 252.0;
const WINDOW_H: f32 = 140.0;
const NODE: f32 = 26.0;
const GRID_X: f32 = 28.0;
const GRID_Y: f32 = 27.0;
/// The tree area inside the window.
const AREA: (f32, f32, f32, f32) = (9.0, 18.0, 234.0, 113.0);
/// Added to where the tree's origin sits in the area to get the background tile's corner
/// (fitted: the tile pattern of the real frame repeats at (13, 10) when the origin is (64, 43)).
const TILE_PHASE: (f32, f32) = (13.0, 16.0);
/// The jar's tile is drawn at its own colour; hovering a node darkens the whole tree (tiles, lines, frames,
/// icons) by up to 0.302 of black, measured on real frames (rest 125.5, fully hovered 87.8 on a tile).
const TILE_LIGHT: u32 = 0xffffff;
const FADE_ALPHA: f32 = 0.302;
/// How fast that darkening rises and falls with a node under the mouse, per second (measured over the real
/// frames after the mouse moved on and off a node: 1.16 and 2.17 to 2.4, about 1 : 2).
const FADE_IN: f32 = 1.1;
const FADE_OUT: f32 = 2.2;
const DONE_W: f32 = 200.0;
const LINE_H: f32 = 9.0;
/// Where the hover box sits relative to its node, and the description box under the title bar.
const HOVER_DX: f32 = -3.0;
const HOVER_DY: f32 = 0.0;
/// A flipped box ends 26 px right of its node's left edge, as in the real frames.
const HOVER_FLIP_DX: f32 = 26.0;
/// What the drawn sprite adds to the measured dark body of a box.
const BODY_TO_BOX: f32 = 3.0;
const DESC_DY: f32 = 18.0;
const DESC_PAD: f32 = 12.5;
/// Where a title and a description wrap, in GUI pixels (a title of 150 wraps before another 28;
/// description lines of 117 stay whole and the next word does not fit, real frames of run 50515134089).
const TITLE_WRAP: f32 = 163.0;
const DESC_WRAP: f32 = 125.0;
/// The narrowest hover box body, and what the box adds to its text (measured in runs
/// 50515134089 and 50517608555).
const BOX_MIN: f32 = 113.0;
const TITLE_PAD: f32 = 33.0;
const DESC_PADDING: f32 = 4.0;
const TEXT_SIZE: f32 = 8.0;
const TAB_W: f32 = 28.0;
const TAB_H: f32 = 32.0;

struct Display {
    title: Vec<FlatSpan>,
    description: Vec<FlatSpan>,
    item: Slot,
    icon: Option<SlotIcon>,
    frame: i32,
    toast: bool,
    hidden: bool,
    background: Background,
    x: f32,
    y: f32,
}

struct Node {
    id: String,
    parent: Option<String>,
    display: Option<Display>,
    requirements: Vec<Vec<String>>,
    obtained: Vec<String>,
}

impl Node {
    fn done(&self) -> bool {
        !self.requirements.is_empty()
            && self
                .requirements
                .iter()
                .all(|group| group.iter().any(|c| self.obtained.contains(c)))
    }

    /// Groups done and groups in all, for the progress line.
    fn counts(&self) -> (usize, usize) {
        let done = self
            .requirements
            .iter()
            .filter(|group| group.iter().any(|c| self.obtained.contains(c)))
            .count();
        (done, self.requirements.len())
    }
}

struct Toast {
    title: String,
    name: Vec<FlatSpan>,
    item: Slot,
    icon: Option<SlotIcon>,
    frame: i32,
    shown: Instant,
}

struct Notice {
    title: String,
    message: String,
    /// The message's lines, wrapped on the first draw.
    lines: Vec<Vec<FlatSpan>>,
    shown: Instant,
}

/// The nine pieces of a `w` by `h` box: each is its place in the box and in the sprite, as
/// `[x, y, width, height]`.
fn toast_slices(w: f32, h: f32) -> [([f32; 4], [f32; 4]); 9] {
    let [left, top, right, bottom] = NOTICE_BORDER;
    let (sw, sh) = NOTICE_SOURCE;
    let columns = [
        (0.0, left, 0.0, left),
        (left, w - left - right, left, sw - left - right),
        (w - right, right, sw - right, right),
    ];
    let rows = [
        (0.0, top, 0.0, top),
        (top, h - top - bottom, top, sh - top - bottom),
        (h - bottom, bottom, sh - bottom, bottom),
    ];
    std::array::from_fn(|i| {
        let (x, width, u, source_width) = columns[i % 3];
        let (y, height, v, source_height) = rows[i / 3];
        ([x, y, width, height], [u, v, source_width, source_height])
    })
}

struct Hover {
    node: usize,
    /// The title, wrapped; the description, wrapped; the `done/all` text of a node with more than
    /// one criterion.
    title: Vec<Vec<FlatSpan>>,
    desc: Vec<Vec<FlatSpan>>,
    progress: Option<String>,
}

#[derive(Default)]
pub struct Advancements {
    nodes: Vec<Node>,
    index: HashMap<String, usize>,
    selected: Option<String>,
    toasts: VecDeque<Toast>,
    notice: Option<Notice>,
    open: bool,
    scroll: (f32, f32),
    drag: Option<(f32, f32)>,
    hover: Option<Hover>,
    tab_rects: Vec<(Rect, usize)>,
    /// The Done button of the last frame drawn.
    done_rect: Option<Rect>,
    /// The node under the mouse in the last frame drawn.
    hover_node: Option<usize>,
    /// The tree's darkening, 0 to 1, and when it was last stepped.
    fade: f32,
    fade_at: Option<Instant>,
    /// Roots by node index, in the order the server listed them.
    tabs: Vec<usize>,
}

fn flat_line(tag: &mako_protocol::v774::nbt::Nbt, lang: &Lang) -> Vec<FlatSpan> {
    flatten(tag, lang)
}

fn tr<'a>(lang: &'a Lang, key: &str, fallback: &'a str) -> &'a str {
    lang.get(key).map_or(fallback, String::as_str)
}

impl Advancements {
    pub fn is_open(&self) -> bool {
        self.open
    }

    pub fn has_toasts(&self) -> bool {
        !self.toasts.is_empty()
    }

    /// Update Advancements.
    pub fn update(&mut self, packet: &UpdateAdvancements, lang: &Lang, now: Instant) {
        if packet.reset {
            self.nodes.clear();
            self.index.clear();
            self.tabs.clear();
            self.hover = None;
        }
        for id in &packet.removed {
            if let Some(at) = self.index.remove(id) {
                self.nodes[at].id.clear();
                self.nodes[at].display = None;
                self.nodes[at].requirements.clear();
            }
        }
        for added in &packet.added {
            self.add(added, lang);
        }
        for progress in &packet.progress {
            let Some(&at) = self.index.get(&progress.id) else {
                continue;
            };
            let was = self.nodes[at].done();
            let node = &mut self.nodes[at];
            for c in &progress.criteria {
                let have = node.obtained.iter().position(|o| *o == c.criterion);
                match (c.obtained.is_some(), have) {
                    (true, None) => node.obtained.push(c.criterion.clone()),
                    (false, Some(i)) => {
                        node.obtained.swap_remove(i);
                    }
                    _ => {}
                }
            }
            if packet.show && !was && node.done() {
                self.toast(at, lang, now);
            }
        }
        self.rebuild_tabs();
    }

    fn add(&mut self, a: &Advancement, lang: &Lang) {
        let display = a.display.as_ref().map(|d| Display {
            title: flat_line(&d.title, lang),
            description: flat_line(&d.description, lang),
            item: d.icon.clone(),
            icon: None,
            frame: d.frame,
            toast: d.flags & FLAG_TOAST != 0,
            hidden: d.flags & FLAG_HIDDEN != 0,
            background: match d.background.as_deref().unwrap_or("") {
                n if n.ends_with("/adventure") => Background::AdvancementsTileAdventure,
                n if n.ends_with("/nether") => Background::AdvancementsTileNether,
                n if n.ends_with("/end") => Background::AdvancementsTileEnd,
                n if n.ends_with("/husbandry") => Background::AdvancementsTileHusbandry,
                _ => Background::AdvancementsTileStone,
            },
            x: d.x,
            y: d.y,
        });
        let node = Node {
            id: a.id.clone(),
            parent: a.parent.clone(),
            display,
            requirements: a.requirements.clone(),
            obtained: Vec::new(),
        };
        match self.index.get(&a.id) {
            Some(&at) => self.nodes[at] = node,
            None => {
                // Removed nodes keep their slot (empty id); reuse nothing, keep it simple.
                self.index.insert(a.id.clone(), self.nodes.len());
                self.nodes.push(node);
            }
        }
    }

    fn rebuild_tabs(&mut self) {
        self.tabs = self
            .nodes
            .iter()
            .enumerate()
            .filter(|(_, n)| !n.id.is_empty() && n.parent.is_none() && n.display.is_some())
            .map(|(i, _)| i)
            .take(MAX_TABS)
            .collect();
        let valid = self
            .selected
            .as_ref()
            .is_some_and(|id| self.index.contains_key(id));
        if !valid {
            self.selected = self.tabs.first().map(|&i| self.nodes[i].id.clone());
        }
    }

    fn toast(&mut self, at: usize, lang: &Lang, now: Instant) {
        let Some(d) = &self.nodes[at].display else {
            return;
        };
        if !d.toast {
            return;
        }
        let title = match d.frame {
            FRAME_CHALLENGE => tr(lang, "advancements.toast.challenge", "Challenge Complete!"),
            FRAME_GOAL => tr(lang, "advancements.toast.goal", "Goal Reached!"),
            _ => tr(lang, "advancements.toast.task", "Advancement Made!"),
        };
        if self.toasts.len() >= MAX_TOASTS {
            self.toasts.pop_front();
        }
        self.toasts.push_back(Toast {
            title: title.to_owned(),
            name: d.title.clone(),
            item: d.item.clone(),
            icon: None,
            frame: d.frame,
            shown: now,
        });
    }

    /// The server joined does not enforce secure chat.
    pub fn unverified_chat(&mut self, lang: &Lang, now: Instant) {
        self.notice = Some(Notice {
            title: tr(
                lang,
                "multiplayer.unsecureserver.toast.title",
                "Chat messages can't be verified",
            )
            .to_owned(),
            message: tr(
                lang,
                "multiplayer.unsecureserver.toast",
                "Messages sent on this server may be modified and might not reflect the original message",
            )
            .to_owned(),
            lines: Vec::new(),
            shown: now,
        });
    }

    /// Select Advancements Tab from the server.
    pub fn select(&mut self, packet: &SelectAdvancementsTab) {
        match &packet.id {
            Some(id) if self.index.contains_key(id) => self.selected = Some(id.clone()),
            Some(_) => {}
            None => self.selected = self.tabs.first().map(|&i| self.nodes[i].id.clone()),
        }
        self.scroll = (0.0, 0.0);
    }

    /// The icons the screen and toasts need that are not resolved yet. `resolve` turns a stack
    /// into an atlas icon; the game calls this each frame from where it owns the renderer.
    pub fn resolve_icons(&mut self, resolve: &mut dyn FnMut(&Slot) -> SlotIcon) {
        for toast in &mut self.toasts {
            if toast.icon.is_none() {
                toast.icon = Some(resolve(&toast.item));
            }
        }
        if self.open {
            for node in &mut self.nodes {
                if let Some(d) = &mut node.display
                    && d.icon.is_none()
                {
                    d.icon = Some(resolve(&d.item));
                }
            }
        }
    }

    pub fn needs_icons(&self) -> bool {
        self.open || !self.toasts.is_empty()
    }

    pub fn open(&mut self) -> Outcome {
        self.open = true;
        self.fade = 0.0;
        self.fade_at = None;
        self.scroll = (0.0, 0.0);
        self.tell_tab()
    }

    pub fn close(&mut self) -> Outcome {
        if !self.open {
            return Outcome::default();
        }
        self.open = false;
        self.drag = None;
        Outcome {
            send: vec![ScreenSend::Tab(AdvancementTab::Close)],
            closed: true,
            suggest: None,
        }
    }

    fn tell_tab(&self) -> Outcome {
        Outcome {
            send: self
                .selected
                .clone()
                .map(|id| ScreenSend::Tab(AdvancementTab::Open(id)))
                .into_iter()
                .collect(),
            ..Outcome::default()
        }
    }

    pub fn key(&mut self, code: KeyCode) -> Outcome {
        if code == KeyCode::Escape || code == KeyCode::KeyL {
            return self.close();
        }
        Outcome::default()
    }

    pub fn press(&mut self, button: MouseButton, cursor: (f32, f32)) -> Outcome {
        if button != MouseButton::Left {
            return Outcome::default();
        }
        if self.done_rect.is_some_and(|r| r.contains(cursor)) {
            return self.close();
        }
        if let Some(&(_, node)) = self.tab_rects.iter().find(|(r, _)| r.contains(cursor)) {
            let id = self.nodes[node].id.clone();
            if self.selected.as_deref() != Some(&id) {
                self.selected = Some(id);
                self.scroll = (0.0, 0.0);
                return self.tell_tab();
            }
            return Outcome::default();
        }
        self.drag = Some(cursor);
        Outcome::default()
    }

    pub fn drag(&mut self, cursor: (f32, f32)) {
        if let Some(last) = self.drag {
            self.scroll.0 += cursor.0 - last.0;
            self.scroll.1 += cursor.1 - last.1;
            self.drag = Some(cursor);
        }
    }

    pub fn release(&mut self) {
        self.drag = None;
    }

    // ---- drawing ----

    /// The text colour the frame gives a description (and a challenge's toast title).
    fn frame_color(frame: i32) -> u32 {
        match frame {
            FRAME_CHALLENGE => 0xaa00aa,
            _ => 0x55ff55,
        }
    }

    /// How far a toast is still off the right edge, as a fraction of its width: it comes in on
    /// `1 - p^2` of its 600 ms slide (fitted to the real client's frames) and leaves on `q^2`
    /// 5.9 s after the slide in began (measured on the exit series).
    fn toast_offset(age: Duration) -> f32 {
        Self::slide_offset(age, TOAST_SHOWN)
    }

    fn slide_offset(age: Duration, shown: Duration) -> f32 {
        let slide = TOAST_SLIDE.as_secs_f32();
        let t = age.as_secs_f32();
        let shown_until = slide + shown.as_secs_f32();
        if t > shown_until {
            // Out it speeds up: the offset is the progress squared.
            let q = ((t - shown_until) / slide).clamp(0.0, 1.0);
            q * q
        } else {
            let p = (t / slide).clamp(0.0, 1.0);
            1.0 - p * p
        }
    }

    pub fn draw_toasts(&mut self, ui: &mut Ui, now: Instant, textures: &ContainerTextures) {
        while self.toasts.front().is_some_and(|t| {
            now.saturating_duration_since(t.shown) > TOAST_SHOWN + TOAST_SLIDE + TOAST_SLIDE
        }) {
            self.toasts.pop_front();
        }
        let (w, _) = ui.size();
        let first = self.draw_notice(ui, now, textures);
        for (row, toast) in self.toasts.iter().take(5 - first).enumerate() {
            let age = now.saturating_duration_since(toast.shown);
            let x = w - TOAST_W + TOAST_W * Self::toast_offset(age);
            let y = (first + row) as f32 * TOAST_H;
            match textures.sprite(Sprite::ToastAdvancement) {
                Some(src) => ui.sprite(x, y, TOAST_W, TOAST_H, src, rgb(0xffffff)),
                None => ui.rect(x, y, TOAST_W, TOAST_H, rgb(0x2b2b2b), 0.0),
            }
            let heading = if toast.frame == FRAME_CHALLENGE {
                0xff55ff
            } else {
                0xffff00
            };
            ui.text(
                x + 30.0,
                y + 7.0,
                &toast.title,
                TEXT_SIZE,
                Weight::Regular,
                rgb(heading),
            );
            draw_spans(ui, (x + 30.0, y + 18.0), &toast.name, 1.0, true);
            if let Some(icon) = toast.icon {
                draw_item(ui, x + 8.0, y + 8.0, icon);
            }
        }
    }

    /// Draws the unverified chat toast; returns how many toast rows it takes.
    fn draw_notice(&mut self, ui: &mut Ui, now: Instant, textures: &ContainerTextures) -> usize {
        let total = NOTICE_SHOWN + TOAST_SLIDE + TOAST_SLIDE;
        if self
            .notice
            .as_ref()
            .is_some_and(|n| now.saturating_duration_since(n.shown) > total)
        {
            self.notice = None;
        }
        let Some(notice) = &mut self.notice else {
            return 0;
        };
        if notice.lines.is_empty() {
            let message = [FlatSpan {
                events: None,
                text: notice.message.clone(),
                color: 0xffffff,
                bold: false,
                marks: 0,
            }];
            notice.lines = wrap_spans(ui, &message, NOTICE_WRAP);
        }
        let age = now.saturating_duration_since(notice.shown);
        let (screen, _) = ui.size();
        let x = screen - NOTICE_W + NOTICE_W * Self::slide_offset(age, NOTICE_SHOWN);
        let h = 20.0 + notice.lines.len().max(1) as f32 * 12.0;
        match textures.sprite(Sprite::ToastSystem) {
            Some([u0, v0, u1, v1]) => {
                let (sw, sh) = NOTICE_SOURCE;
                let (du, dv) = ((u1 - u0) / sw, (v1 - v0) / sh);
                for ([px, py, pw, ph], [u, v, uw, vh]) in toast_slices(NOTICE_W, h) {
                    let src = [
                        u0 + u * du,
                        v0 + v * dv,
                        u0 + (u + uw) * du,
                        v0 + (v + vh) * dv,
                    ];
                    ui.sprite(x + px, py, pw, ph, src, rgb(0xffffff));
                }
            }
            None => ui.rect(x, 0.0, NOTICE_W, h, rgb(0x2b2b2b), 0.0),
        }
        ui.text(
            x + 18.0,
            7.0,
            &notice.title,
            TEXT_SIZE,
            Weight::Regular,
            rgb(0xffff00),
        );
        for (row, line) in notice.lines.iter().enumerate() {
            draw_spans(ui, (x + 18.0, 18.0 + row as f32 * 12.0), line, 1.0, false);
        }
        NOTICE_ROWS
    }

    /// The blurred world behind the screen.
    pub fn wants_blur(&self) -> bool {
        self.open
    }

    /// The window's top left corner.
    fn window(size: (f32, f32)) -> (f32, f32) {
        (
            ((size.0 - WINDOW_W) / 2.0).floor(),
            ((size.1 - WINDOW_H) / 2.0).floor(),
        )
    }

    fn done_button(size: (f32, f32)) -> Rect {
        Rect::new(
            (size.0 / 2.0).floor() - DONE_W / 2.0,
            size.1 - 26.0,
            DONE_W,
            20.0,
        )
    }

    /// Where a tree's root sits in its area before the player drags it: the tree is centred.
    fn tree_origin(&self, root: usize) -> (f32, f32) {
        let (mut min, mut max) = ((f32::MAX, f32::MAX), (f32::MIN, f32::MIN));
        for node in &self.nodes {
            let Some(d) = &node.display else { continue };
            if !self.in_tab(node, root) || (d.hidden && !node.done()) {
                continue;
            }
            min = (min.0.min(d.x * GRID_X), min.1.min(d.y * GRID_Y));
            max = (max.0.max(d.x * GRID_X), max.1.max(d.y * GRID_Y));
        }
        if min.0 > max.0 {
            return (0.0, 0.0);
        }
        (
            (AREA.2 / 2.0 - (min.0 + max.0 + 22.0) / 2.0).floor(),
            (AREA.3 / 2.0 - (min.1 + max.1 + NODE) / 2.0).floor(),
        )
    }

    fn frame_sprite(frame: i32, obtained: bool) -> Sprite {
        match (frame, obtained) {
            (FRAME_CHALLENGE, true) => Sprite::AdvChallengeFrameObtained,
            (FRAME_CHALLENGE, false) => Sprite::AdvChallengeFrameUnobtained,
            (FRAME_GOAL, true) => Sprite::AdvGoalFrameObtained,
            (FRAME_GOAL, false) => Sprite::AdvGoalFrameUnobtained,
            (_, true) => Sprite::AdvTaskFrameObtained,
            (_, false) => Sprite::AdvTaskFrameUnobtained,
        }
    }

    pub fn draw(
        &mut self,
        ui: &mut Ui,
        cursor: (f32, f32),
        lang: &Lang,
        textures: &ContainerTextures,
    ) {
        if !self.open {
            return;
        }
        let size = ui.size();
        crate::v774_pause::Pause::draw_shade(ui);
        draw_title(ui, tr(lang, "gui.advancements", "Advancements"));
        let (left, top) = Self::window(size);
        let area = Rect::new(left + AREA.0, top + AREA.1, AREA.2, AREA.3);
        let root = self
            .selected
            .as_ref()
            .and_then(|id| self.index.get(id))
            .copied();
        // The area first, then the window's frame over its edges.
        match root.and_then(|r| self.nodes[r].display.as_ref()) {
            Some(d) => {
                self.draw_tiles(ui, textures, area, d.background, root.unwrap_or(0));
            }
            None => ui.rect(area.x, area.y, area.w, area.h, rgb(0), 0.0),
        }
        let window = textures.sheet(Background::AdvancementsWindow);
        // The tree is clipped to the area; the window frame is drawn after it.
        self.hover_node = None;
        if let Some(root) = root {
            self.draw_tree(ui, textures, area, root, cursor);
            self.step_fade(Instant::now());
            if self.fade > 0.0 {
                ui.rect(
                    area.x,
                    area.y,
                    area.w,
                    area.h,
                    rgba(0x000000, FADE_ALPHA * self.fade),
                    0.0,
                );
            }
        } else {
            let line = tr(
                lang,
                "advancements.empty",
                "There doesn't seem to be anything here...",
            );
            let width = ui.text_width(line, TEXT_SIZE, Weight::Regular);
            let cx = area.x + area.w / 2.0;
            let cy = area.y + area.h / 2.0;
            ui.text(
                (cx - width / 2.0).floor(),
                cy - 4.5,
                line,
                TEXT_SIZE,
                Weight::Regular,
                rgb(0xffffff),
            );
            let sad = ":(";
            let sw = ui.text_width(sad, TEXT_SIZE, Weight::Regular);
            ui.text(
                (cx - sw / 2.0).floor(),
                area.y + area.h - 9.0,
                sad,
                TEXT_SIZE,
                Weight::Regular,
                rgb(0xffffff),
            );
        }
        if let Some([u, v, _, _]) = window {
            ui.sprite(
                left,
                top,
                WINDOW_W,
                WINDOW_H,
                [u, v, WINDOW_W, WINDOW_H],
                rgb(0xffffff),
            );
        } else {
            ui.stroke(left, top, WINDOW_W, WINDOW_H, rgb(0x707070), 0.0, 1.0);
        }
        let title = root
            .and_then(|r| self.nodes[r].display.as_ref())
            .map(|d| d.title.clone());
        let heading = tr(lang, "gui.advancements", "Advancements");
        if let Some(title) = title {
            draw_spans_plain(ui, (left + 8.0, top + 6.0), &title, 0x404040);
        } else {
            ui.text(
                left + 8.0,
                top + 6.0,
                heading,
                TEXT_SIZE,
                Weight::Regular,
                rgb(0x404040),
            );
        }
        self.draw_tabs(ui, textures, (left, top));
        let done = Self::done_button(size);
        self.done_rect = Some(done);
        draw_button(
            ui,
            done,
            tr(lang, "gui.done", "Done"),
            true,
            done.contains(cursor),
            0xffffff,
        );
        if let Some(i) = self.hover_node {
            if self.hover.as_ref().map(|h| h.node) != Some(i) {
                self.hover = Some(self.tooltip(ui, i));
            }
            self.draw_hover(ui, textures, i, area, root.unwrap_or(0));
        } else {
            self.hover = None;
            // A tab under the mouse shows its title in a tooltip (measured on `81_adv_tabs_click-tabhover`).
            let title = self
                .tab_rects
                .iter()
                .find(|(r, _)| r.contains(cursor))
                .and_then(|&(_, node)| self.nodes[node].display.as_ref())
                .map(|d| &d.title);
            if let Some(title) = title {
                draw_tooltip_title(ui, title, cursor);
            }
        }
    }

    /// Moves the darkening toward its target for the time since the last frame.
    fn step_fade(&mut self, now: Instant) {
        let dt = self.fade_at.map_or(0.0, |at| {
            now.saturating_duration_since(at).as_secs_f32().min(0.25)
        });
        self.fade_at = Some(now);
        self.fade = if self.hover_node.is_some() {
            (self.fade + dt * FADE_IN).min(1.0)
        } else {
            (self.fade - dt * FADE_OUT).max(0.0)
        };
    }

    fn draw_tiles(
        &self,
        ui: &mut Ui,
        textures: &ContainerTextures,
        area: Rect,
        background: Background,
        root: usize,
    ) {
        let Some([u, v, _, _]) = textures.sheet(background) else {
            ui.rect(area.x, area.y, area.w, area.h, rgb(0x303030), 0.0);
            return;
        };
        let origin = self.tree_origin(root);
        let (sx, sy) = (origin.0 + self.scroll.0, origin.1 + self.scroll.1);
        let px = (TILE_PHASE.0 + sx).rem_euclid(16.0);
        let py = (TILE_PHASE.1 + sy).rem_euclid(16.0);
        ui.set_clip(Some((area.x, area.y, area.w, area.h)));
        let mut y = area.y + py - 16.0;
        while y < area.y + area.h {
            let mut x = area.x + px - 16.0;
            while x < area.x + area.w {
                ui.sprite(x, y, 16.0, 16.0, [u, v, 16.0, 16.0], rgb(TILE_LIGHT));
                x += 16.0;
            }
            y += 16.0;
        }
        ui.set_clip(None);
    }

    fn draw_tree(
        &mut self,
        ui: &mut Ui,
        textures: &ContainerTextures,
        area: Rect,
        root: usize,
        cursor: (f32, f32),
    ) {
        let origin = self.tree_origin(root);
        let base = (
            area.x + origin.0 + self.scroll.0,
            area.y + origin.1 + self.scroll.1,
        );
        ui.set_clip(Some((area.x, area.y, area.w, area.h)));
        // Parent lines first so the frames sit on top: a 3 pixel black line with the colour on it.
        for node in &self.nodes {
            let Some(d) = &node.display else { continue };
            let Some(parent) = node.parent.as_ref().and_then(|p| self.index.get(p)) else {
                continue;
            };
            if !self.in_tab(node, root) || (d.hidden && !node.done()) {
                continue;
            }
            let Some(pd) = &self.nodes[*parent].display else {
                continue;
            };
            let (ax, ay) = (
                (base.0 + pd.x * GRID_X + NODE / 2.0).floor(),
                (base.1 + pd.y * GRID_Y + NODE / 2.0).floor(),
            );
            let (bx, by) = (
                (base.0 + d.x * GRID_X + NODE / 2.0).floor(),
                (base.1 + d.y * GRID_Y + NODE / 2.0).floor(),
            );
            let mid = ((ax + bx) / 2.0).floor();
            let color = if node.done() { 0xffffff } else { 0x808080 };
            for (thick, c) in [(3.0, 0x000000), (1.0, color)] {
                let half = ((thick - 1.0f32) / 2.0).floor();
                let (x0, x1) = (ax.min(mid), ax.max(mid));
                ui.rect(x0 - half, ay - half, x1 - x0 + thick, thick, rgb(c), 0.0);
                let (y0, y1) = (ay.min(by), ay.max(by));
                ui.rect(mid - half, y0 - half, thick, y1 - y0 + thick, rgb(c), 0.0);
                let (x0, x1) = (mid.min(bx), mid.max(bx));
                ui.rect(x0 - half, by - half, x1 - x0 + thick, thick, rgb(c), 0.0);
            }
        }
        for (i, node) in self.nodes.iter().enumerate() {
            let Some(d) = &node.display else { continue };
            if !self.in_tab(node, root) || (d.hidden && !node.done()) {
                continue;
            }
            let (x, y) = (
                (base.0 + d.x * GRID_X).floor(),
                (base.1 + d.y * GRID_Y).floor(),
            );
            if let Some(src) = textures.sprite(Self::frame_sprite(d.frame, node.done())) {
                ui.sprite(x, y, NODE, NODE, src, rgb(0xffffff));
            }
            if let Some(icon) = d.icon {
                draw_item(ui, x + 5.0, y + 5.0, icon);
            }
            // The real client's pointer at 173.0 hovered a node drawn from 174 (runs 50515134089,
            // 50516390108): its hit box starts one GUI pixel left of the frame.
            if Rect::new(x - 1.0, y, NODE, NODE).contains(cursor) && area.contains(cursor) {
                self.hover_node = Some(i);
            }
        }
        ui.set_clip(None);
    }

    fn draw_tabs(&mut self, ui: &mut Ui, textures: &ContainerTextures, (left, top): (f32, f32)) {
        self.tab_rects.clear();
        if self.tabs.len() < 2 {
            return;
        }
        for (i, &node) in self.tabs.iter().enumerate() {
            let on = self.selected.as_deref() == Some(self.nodes[node].id.as_str());
            let rect = Rect::new(left + i as f32 * 32.0, top - 28.0, TAB_W, TAB_H);
            let sprite = match (i, on) {
                (0, false) => Sprite::AdvTabAboveLeft,
                (0, true) => Sprite::AdvTabAboveLeftSelected,
                (_, false) => Sprite::AdvTabAboveMiddle,
                (_, true) => Sprite::AdvTabAboveMiddleSelected,
            };
            if let Some(src) = textures.sprite(sprite) {
                ui.sprite(rect.x, rect.y, rect.w, rect.h, src, rgb(0xffffff));
            }
            if let Some(Some(icon)) = self.nodes[node].display.as_ref().map(|d| d.icon) {
                draw_item(ui, rect.x + 6.0, rect.y + 9.0, icon);
            }
            self.tab_rects.push((rect, node));
        }
    }

    /// The hover box of a node: a title bar on the node's row and the description under it.
    fn draw_hover(
        &mut self,
        ui: &mut Ui,
        textures: &ContainerTextures,
        node: usize,
        area: Rect,
        root: usize,
    ) {
        let Some(hover) = self.hover.as_ref() else {
            return;
        };
        let n = &self.nodes[node];
        let Some(d) = &n.display else { return };
        let origin = self.tree_origin(root);
        let (nx, ny) = (
            (area.x + origin.0 + self.scroll.0 + d.x * GRID_X).floor(),
            (area.y + origin.1 + self.scroll.1 + d.y * GRID_Y).floor(),
        );
        let title_w = hover
            .title
            .iter()
            .map(|l| spans_width(ui, l))
            .fold(0.0f32, f32::max);
        let desc_w = hover
            .desc
            .iter()
            .map(|l| spans_width(ui, l))
            .fold(0.0f32, f32::max);
        let progress_w = hover
            .progress
            .as_ref()
            .map_or(0.0, |text| ui.text_width(text, TEXT_SIZE, Weight::Regular));
        // A node with a progress text is wider by twice the text less 10 (0/2: 26, 0/10: 38,
        // measured).
        let mut body = BOX_MIN.max(title_w + TITLE_PAD).max(desc_w + DESC_PADDING);
        if hover.progress.is_some() {
            body += 2.0 * progress_w - 10.0;
        }
        // Flipped to the left of the node with a progress text, the real box is 3 narrower, its
        // right edge 3 farther right and its description box 1.5 taller (real frame q_e).
        let full_width = (body + BODY_TO_BOX).ceil();
        let flip = nx + HOVER_DX + full_width + 26.0 >= ui.size().0;
        let flip_progress = flip && hover.progress.is_some();
        let width = full_width - if flip_progress { 3.0 } else { 0.0 };
        let extra = (hover.title.len().max(1) - 1) as f32 * LINE_H;
        let up = (extra / 2.0).floor();
        let rows = hover.desc.len().max(1) as f32;
        // Past the right edge of the window the box opens to the left of the node.
        let mut x = nx + HOVER_DX;
        if flip {
            x = nx + HOVER_FLIP_DX - width + if flip_progress { 3.0 } else { 0.0 };
        }
        let y = ny + HOVER_DY;
        let (title_box, desc_box) = (
            if n.done() {
                Sprite::AdvBoxObtained
            } else {
                Sprite::AdvBoxUnobtained
            },
            Sprite::AdvTitleBox,
        );
        let desc_y = y + DESC_DY + (extra - up);
        if let Some(src) = textures.sprite(desc_box) {
            nine_slice(
                ui,
                src,
                (
                    x,
                    desc_y,
                    width,
                    rows * LINE_H + DESC_PAD + if flip_progress { 1.5 } else { 0.0 },
                ),
            );
        }
        if let Some(src) = textures.sprite(title_box) {
            nine_slice(ui, src, (x, y - up, width, NODE + extra));
        }
        let frame = Self::frame_sprite(d.frame, n.done());
        if let Some(src) = textures.sprite(frame) {
            ui.sprite(nx, ny, NODE, NODE, src, rgb(0xffffff));
        }
        if let Some(icon) = d.icon {
            draw_item(ui, nx + 5.0, ny + 5.0, icon);
        }
        let text_x = if flip { x + 5.0 } else { x + 32.0 };
        for (row, line) in hover.title.iter().enumerate() {
            let mut tx = text_x;
            for span in line {
                tx += shadow_span(ui, tx, y + 9.0 - up + row as f32 * LINE_H, span, 0xffffff);
            }
        }
        if let Some(text) = &hover.progress {
            let tx = if flip {
                nx + HOVER_FLIP_DX - 5.0 - progress_w - 26.0 + 3.0
            } else {
                x + width - 5.0 - progress_w
            };
            shadowed(ui, tx, y + 9.0 - up, text, 0xffffff);
        }
        for (row, line) in hover.desc.iter().enumerate() {
            let mut tx = x + 5.0;
            for span in line {
                let color = if span.color == 0xffffff {
                    Self::frame_color(d.frame)
                } else {
                    span.color
                };
                tx += shadow_span(ui, tx, desc_y + 8.0 + row as f32 * LINE_H, span, color);
            }
        }
    }

    fn in_tab(&self, node: &Node, root: usize) -> bool {
        let mut at = node;
        for _ in 0..64 {
            match at.parent.as_ref().and_then(|p| self.index.get(p)) {
                Some(&p) => at = &self.nodes[p],
                None => return self.index.get(&at.id) == Some(&root),
            }
        }
        false
    }

    fn tooltip(&self, ui: &mut Ui, i: usize) -> Hover {
        let node = &self.nodes[i];
        let (title, desc) = match &node.display {
            Some(d) => (
                wrap_spans(ui, &d.title, TITLE_WRAP),
                wrap_spans(ui, &d.description, DESC_WRAP),
            ),
            None => (Vec::new(), Vec::new()),
        };
        let (done, all) = node.counts();
        Hover {
            node: i,
            title,
            desc,
            progress: (all > 1).then(|| format!("{done}/{all}")),
        }
    }
}

/// A 200 by 26 sprite with a 10 pixel border stretched to `w` by `h`.
fn nine_slice(ui: &mut Ui, src: [f32; 4], (x, y, w, h): (f32, f32, f32, f32)) {
    const B: f32 = 10.0;
    let [u, v, sw, sh] = src;
    let white = rgb(0xffffff);
    let (mw, mh) = (w - 2.0 * B, h - 2.0 * B);
    let (smw, smh) = (sw - 2.0 * B, sh - 2.0 * B);
    for (dx, dw, su, ssw) in [(0.0, B, 0.0, B), (B, mw, B, smw), (B + mw, B, sw - B, B)] {
        for (dy, dh, sv, ssh) in [(0.0, B, 0.0, B), (B, mh, B, smh), (B + mh, B, sh - B, B)] {
            if dw > 0.0 && dh > 0.0 {
                ui.sprite(x + dx, y + dy, dw, dh, [u + su, v + sv, ssw, ssh], white);
            }
        }
    }
}

fn spans_width(ui: &mut Ui, spans: &[FlatSpan]) -> f32 {
    spans
        .iter()
        .map(|s| ui.text_width(&s.text, TEXT_SIZE, Weight::Regular))
        .sum()
}

/// One span with the menu text shadow; the advance.
fn shadow_span(ui: &mut Ui, x: f32, y: f32, span: &FlatSpan, color: u32) -> f32 {
    shadowed(ui, x, y, &span.text, color);
    ui.text_width(&span.text, TEXT_SIZE, Weight::Regular)
}

/// Spans without a shadow in one colour.
fn draw_spans_plain(ui: &mut Ui, (x, y): (f32, f32), spans: &[FlatSpan], color: u32) {
    let mut pen = x;
    for span in spans {
        ui.text(pen, y, &span.text, TEXT_SIZE, Weight::Regular, rgb(color));
        pen += ui.text_width(&span.text, TEXT_SIZE, Weight::Regular);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mako_protocol::Packet;
    use mako_protocol::v774::nbt::Nbt;
    use mako_protocol::v774::screens::clientbound::{
        AdvancementDisplay, AdvancementProgress, CriterionProgress, FLAG_BACKGROUND,
    };

    fn adv(id: &str, parent: Option<&str>, reqs: &[&[&str]], toast: bool) -> Advancement {
        Advancement {
            id: id.into(),
            parent: parent.map(String::from),
            display: Some(AdvancementDisplay {
                title: Nbt::String(id.into()),
                description: Nbt::String("d".into()),
                icon: Slot::empty(),
                frame: 0,
                flags: if toast { FLAG_TOAST } else { 0 } | FLAG_BACKGROUND,
                background: Some("x".into()),
                x: 0.0,
                y: 0.0,
            }),
            requirements: reqs
                .iter()
                .map(|g| g.iter().map(|s| s.to_string()).collect())
                .collect(),
            sends_telemetry: false,
        }
    }

    fn pkt(
        added: Vec<Advancement>,
        progress: Vec<AdvancementProgress>,
        show: bool,
    ) -> UpdateAdvancements {
        UpdateAdvancements {
            reset: false,
            added,
            removed: vec![],
            progress,
            show,
        }
    }

    fn done(id: &str, c: &str) -> AdvancementProgress {
        AdvancementProgress {
            id: id.into(),
            criteria: vec![CriterionProgress {
                criterion: c.into(),
                obtained: Some(1),
            }],
        }
    }

    #[test]
    fn the_unverified_chat_toast_is_sliced_to_230_by_56() {
        let pieces = toast_slices(NOTICE_W, 56.0);
        assert_eq!(pieces[0], ([0.0, 0.0, 17.0, 30.0], [0.0, 0.0, 17.0, 30.0]));
        assert_eq!(
            pieces[4],
            ([17.0, 30.0, 209.0, 22.0], [17.0, 30.0, 139.0, 30.0])
        );
        assert_eq!(
            pieces[8],
            ([226.0, 52.0, 4.0, 4.0], [156.0, 60.0, 4.0, 4.0])
        );
        let mut advancements = Advancements::default();
        advancements.unverified_chat(&Lang::default(), Instant::now());
        assert!(!advancements.has_toasts(), "no icons to resolve");
        assert_eq!(
            advancements.notice.unwrap().title,
            "Chat messages can't be verified"
        );
    }

    #[test]
    fn completing_an_advancement_toasts_once() {
        let mut a = Advancements::default();
        let lang = Lang::new();
        let now = Instant::now();
        a.update(
            &pkt(vec![adv("r", None, &[&["c"]], true)], vec![], false),
            &lang,
            now,
        );
        assert!(!a.has_toasts());
        a.update(&pkt(vec![], vec![done("r", "c")], true), &lang, now);
        assert_eq!(a.toasts.len(), 1);
        assert_eq!(a.toasts[0].title, "Advancement Made!");
        a.update(&pkt(vec![], vec![done("r", "c")], true), &lang, now);
        assert_eq!(a.toasts.len(), 1, "the second packet changes nothing");
    }

    #[test]
    fn the_first_load_shows_no_toast() {
        let mut a = Advancements::default();
        let now = Instant::now();
        let p = pkt(
            vec![adv("r", None, &[&["c"]], true)],
            vec![done("r", "c")],
            false,
        );
        a.update(&p, &Lang::new(), now);
        assert!(!a.has_toasts());
    }

    #[test]
    fn an_or_group_needs_one_criterion_and_and_groups_need_all() {
        let mut a = Advancements::default();
        let now = Instant::now();
        a.update(
            &pkt(
                vec![adv("r", None, &[&["x", "y"], &["z"]], true)],
                vec![done("r", "x")],
                true,
            ),
            &Lang::new(),
            now,
        );
        assert!(!a.has_toasts());
        a.update(&pkt(vec![], vec![done("r", "z")], true), &Lang::new(), now);
        assert!(a.has_toasts());
    }

    #[test]
    fn tabs_are_the_roots_and_the_screen_tells_the_server() {
        let mut a = Advancements::default();
        let now = Instant::now();
        a.update(
            &pkt(
                vec![
                    adv("a:root", None, &[], false),
                    adv("a:child", Some("a:root"), &[&["c"]], false),
                    adv("b:root", None, &[], false),
                ],
                vec![],
                false,
            ),
            &Lang::new(),
            now,
        );
        assert_eq!(a.tabs.len(), 2);
        let out = a.open();
        assert_eq!(
            out.send,
            vec![ScreenSend::Tab(AdvancementTab::Open("a:root".into()))]
        );
        a.select(&SelectAdvancementsTab {
            id: Some("b:root".into()),
        });
        assert_eq!(a.selected.as_deref(), Some("b:root"));
        let out = a.key(KeyCode::Escape);
        assert!(out.closed);
        assert_eq!(out.send, vec![ScreenSend::Tab(AdvancementTab::Close)]);
    }

    #[test]
    fn drawing_the_screen_and_toasts_works() {
        let mut a = Advancements::default();
        let now = Instant::now();
        a.update(
            &pkt(
                vec![
                    adv("r", None, &[&["c"]], true),
                    adv("k", Some("r"), &[&["c"]], true),
                ],
                vec![done("r", "c")],
                true,
            ),
            &Lang::new(),
            now,
        );
        a.open();
        let mut ui = Ui::new();
        ui.begin(854, 480, 2.0);
        a.draw(
            &mut ui,
            (100.0, 100.0),
            &Lang::new(),
            &ContainerTextures::empty(),
        );
        a.draw_toasts(&mut ui, now, &ContainerTextures::empty());
    }

    /// The tree darkens while a node is under the mouse and lightens faster when it leaves (oracle scenario
    /// `80_adv_fade`: 1.16 per second in, 2.2 to 2.4 out, full darkening 0.302 of black).
    #[test]
    fn hovering_a_node_darkens_the_tree_and_leaving_lightens_it() {
        let mut a = Advancements::default();
        let t0 = Instant::now();
        a.hover_node = Some(0);
        a.step_fade(t0);
        a.step_fade(t0 + Duration::from_millis(200));
        assert!((a.fade - 0.22).abs() < 0.001, "{}", a.fade);
        for i in 2..10 {
            a.step_fade(t0 + Duration::from_millis(200 * i));
        }
        assert_eq!(a.fade, 1.0);
        a.hover_node = None;
        let from = t0 + Duration::from_millis(1800);
        a.step_fade(from);
        a.step_fade(from + Duration::from_millis(100));
        assert!((a.fade - 0.78).abs() < 0.001, "{}", a.fade);
        a.step_fade(from + Duration::from_millis(300));
        a.step_fade(from + Duration::from_millis(500));
        assert_eq!(a.fade, 0.0);
    }

    /// The real client's Seen Advancements for the tab clicks of `81_adv_tabs_click`: open the first tab
    /// when the screen opens, open the second when it is clicked, close.
    #[test]
    fn tab_packets_match_the_real_clients_bytes() {
        let hex = |p: AdvancementTab| -> String {
            p.encode().unwrap()[1..]
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect()
        };
        assert_eq!(
            hex(AdvancementTab::Open("minecraft:story/root".into())),
            "00146d696e6563726166743a73746f72792f726f6f74"
        );
        assert_eq!(
            hex(AdvancementTab::Open("minecraft:nether/root".into())),
            "00156d696e6563726166743a6e65746865722f726f6f74"
        );
        assert_eq!(hex(AdvancementTab::Close), "01");
    }

    #[test]
    fn a_reset_drops_everything() {
        let mut a = Advancements::default();
        let now = Instant::now();
        a.update(
            &pkt(vec![adv("r", None, &[], false)], vec![], false),
            &Lang::new(),
            now,
        );
        let mut p = pkt(vec![], vec![], false);
        p.reset = true;
        a.update(&p, &Lang::new(), now);
        assert!(a.tabs.is_empty());
        assert!(a.selected.is_none());
    }

    #[test]
    fn a_toast_slides_on_the_curve_measured_on_the_real_client() {
        // Real frames: the toast's left edge was 0.040, 0.256, 0.475 and 0.856 of its width in
        // from the end of its slide out, 110, 290, 400 and 540 ms into it (`31_screen_toast_exit`).
        let out_start = TOAST_SLIDE + TOAST_SHOWN;
        for (ms, offset) in [(110, 0.04), (290, 0.256), (400, 0.475), (540, 0.856)] {
            let got = Advancements::toast_offset(out_start + Duration::from_millis(ms));
            assert!((got - offset).abs() < 0.06, "{ms} ms: {got} vs {offset}");
        }
        // The slide in is `1 - p^2`.
        let half = Advancements::toast_offset(TOAST_SLIDE / 2);
        assert!((half - 0.75).abs() < 0.01);
        assert_eq!(
            Advancements::toast_offset(TOAST_SLIDE + TOAST_SHOWN / 2),
            0.0
        );
        assert!(Advancements::toast_offset(TOAST_SLIDE + TOAST_SHOWN + TOAST_SLIDE) > 0.999);
    }
}
