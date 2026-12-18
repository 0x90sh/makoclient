//! Advancements on the 1.21.11 client: the state from Update Advancements,
//! the toasts ("Advancement Made!") and the advancements screen.
//!
//! The packet layout and the toast and frame names follow the Minecraft Wiki
//! (Advancement, Java Edition protocol). Frames and the window are drawn flat
//! for now: the sprites are not in the atlas yet. Everything a server sends is
//! capped in the packet decoder; here the tab and node counts are capped once
//! more so one packet cannot make the screen slow.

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

use crate::v774_chat::{FlatSpan, draw_tooltip, flatten, wrap_spans};
use crate::v774_containers::draw_item;
use crate::v774_hud::SlotIcon;
use crate::v774_server_hud::draw_spans;
use crate::v774_server_screens::{Outcome, ScreenSend};
use crate::widgets::Rect;

type Lang = HashMap<String, String>;

const MAX_TABS: usize = 32;
const TOAST_W: f32 = 160.0;
const TOAST_H: f32 = 32.0;
const TOAST_SHOWN: Duration = Duration::from_millis(5000);
const TOAST_SLIDE: Duration = Duration::from_millis(600);
const MAX_TOASTS: usize = 16;
const WINDOW_W: f32 = 252.0;
const WINDOW_H: f32 = 140.0;
const NODE: f32 = 26.0;
const GRID_X: f32 = 28.0;
const GRID_Y: f32 = 27.0;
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

struct Hover {
    node: usize,
    lines: Vec<Vec<FlatSpan>>,
}

#[derive(Default)]
pub struct Advancements {
    nodes: Vec<Node>,
    index: HashMap<String, usize>,
    selected: Option<String>,
    toasts: VecDeque<Toast>,
    open: bool,
    scroll: (f32, f32),
    drag: Option<(f32, f32)>,
    hover: Option<Hover>,
    tab_rects: Vec<(Rect, usize)>,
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

    fn frame_color(frame: i32) -> u32 {
        match frame {
            FRAME_CHALLENGE => 0xa24bd6,
            FRAME_GOAL => 0xd6b04b,
            _ => 0xb0b0b0,
        }
    }

    pub fn draw_toasts(&mut self, ui: &mut Ui, now: Instant) {
        while self
            .toasts
            .front()
            .is_some_and(|t| now.saturating_duration_since(t.shown) > TOAST_SHOWN + TOAST_SLIDE)
        {
            self.toasts.pop_front();
        }
        let (w, _) = ui.size();
        for (row, toast) in self.toasts.iter().take(5).enumerate() {
            let age = now.saturating_duration_since(toast.shown);
            let slide = (age.as_secs_f32() / TOAST_SLIDE.as_secs_f32()).min(1.0);
            let out = age.saturating_sub(TOAST_SHOWN).as_secs_f32() / TOAST_SLIDE.as_secs_f32();
            let shift = TOAST_W * (1.0 - slide.min(1.0 - out.min(1.0)).max(0.0));
            let x = w - TOAST_W + shift;
            let y = row as f32 * TOAST_H;
            ui.rect(x, y, TOAST_W, TOAST_H, rgb(0x2b2b2b), 0.0);
            ui.stroke(
                x,
                y,
                TOAST_W,
                TOAST_H,
                rgb(Self::frame_color(toast.frame)),
                0.0,
                1.0,
            );
            ui.text(
                x + 30.0,
                y + 7.0,
                &toast.title,
                TEXT_SIZE,
                Weight::Regular,
                rgb(if toast.frame == FRAME_CHALLENGE {
                    0xff55ff
                } else {
                    0xffff00
                }),
            );
            draw_spans(ui, (x + 30.0, y + 18.0), &toast.name, 1.0, true);
            if let Some(icon) = toast.icon {
                draw_item(ui, x + 8.0, y + 8.0, icon);
            }
        }
    }

    pub fn draw(&mut self, ui: &mut Ui, cursor: (f32, f32), lang: &Lang) {
        if !self.open {
            return;
        }
        let (w, h) = ui.size();
        ui.rect(0.0, 0.0, w, h, rgba(0x101010, 0.7), 0.0);
        let left = ((w - WINDOW_W) / 2.0).floor();
        let top = ((h - WINDOW_H) / 2.0).floor();
        ui.rect(left, top, WINDOW_W, WINDOW_H, rgb(0x2a2a2a), 0.0);
        ui.stroke(left, top, WINDOW_W, WINDOW_H, rgb(0x707070), 0.0, 1.0);
        let title = tr(lang, "gui.advancements", "Advancements");
        ui.text(
            left + 8.0,
            top + 6.0,
            title,
            TEXT_SIZE,
            Weight::Regular,
            rgb(0x404040),
        );
        self.tab_rects.clear();
        for (i, &node) in self.tabs.iter().enumerate() {
            let rect = Rect::new(
                left + i as f32 * (TAB_W + 1.0),
                top - TAB_H + 4.0,
                TAB_W,
                TAB_H - 4.0,
            );
            let on = self.selected.as_deref() == Some(self.nodes[node].id.as_str());
            ui.rect(
                rect.x,
                rect.y,
                rect.w,
                rect.h,
                rgb(if on { 0x4a4a4a } else { 0x333333 }),
                0.0,
            );
            if let Some(Some(icon)) = self.nodes[node].display.as_ref().map(|d| d.icon) {
                draw_item(ui, rect.x + 6.0, rect.y + 8.0, icon);
            }
            self.tab_rects.push((rect, node));
        }
        let area = Rect::new(left + 9.0, top + 18.0, 234.0, 113.0);
        ui.set_clip(Some((area.x, area.y, area.w, area.h)));
        let Some(root) = self
            .selected
            .as_ref()
            .and_then(|id| self.index.get(id))
            .copied()
        else {
            ui.set_clip(None);
            return;
        };
        let origin = (
            area.x + 117.0 - NODE / 2.0 + self.scroll.0,
            area.y + 56.0 - NODE / 2.0 + self.scroll.1,
        );
        let mut hovered = None;
        // Parent lines first so the frames sit on top.
        for node in &self.nodes {
            let Some(d) = &node.display else { continue };
            let Some(parent) = node.parent.as_ref().and_then(|p| self.index.get(p)) else {
                continue;
            };
            if !self.in_tab(node, root) {
                continue;
            }
            let Some(pd) = &self.nodes[*parent].display else {
                continue;
            };
            let (ax, ay) = (
                origin.0 + pd.x * GRID_X + NODE / 2.0,
                origin.1 + pd.y * GRID_Y + NODE / 2.0,
            );
            let (bx, by) = (
                origin.0 + d.x * GRID_X + NODE / 2.0,
                origin.1 + d.y * GRID_Y + NODE / 2.0,
            );
            ui.line(
                (ax, ay),
                (bx, by),
                2.0,
                rgb(if node.done() { 0xffffff } else { 0x606060 }),
            );
        }
        for (i, node) in self.nodes.iter().enumerate() {
            let Some(d) = &node.display else { continue };
            if !self.in_tab(node, root) || (d.hidden && !node.done()) {
                continue;
            }
            let (x, y) = (origin.0 + d.x * GRID_X, origin.1 + d.y * GRID_Y);
            let color = Self::frame_color(d.frame);
            let shade = if node.done() { color } else { 0x505050 };
            ui.rect(x, y, NODE, NODE, rgb(shade), 0.0);
            ui.rect(x + 2.0, y + 2.0, NODE - 4.0, NODE - 4.0, rgb(0x303030), 0.0);
            if let Some(icon) = d.icon {
                draw_item(ui, x + 5.0, y + 5.0, icon);
            }
            if Rect::new(x, y, NODE, NODE).contains(cursor) && area.contains(cursor) {
                hovered = Some(i);
            }
        }
        ui.set_clip(None);
        if let Some(i) = hovered {
            if self.hover.as_ref().map(|h| h.node) != Some(i) {
                self.hover = Some(Hover {
                    node: i,
                    lines: self.tooltip(ui, i),
                });
            }
            if let Some(hover) = &self.hover {
                draw_tooltip(ui, &hover.lines, cursor);
            }
        } else {
            self.hover = None;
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

    fn tooltip(&self, ui: &mut Ui, i: usize) -> Vec<Vec<FlatSpan>> {
        let node = &self.nodes[i];
        let Some(d) = &node.display else {
            return Vec::new();
        };
        let mut lines = vec![d.title.clone()];
        lines.extend(wrap_spans(ui, &d.description, 160.0));
        let (done, all) = node.counts();
        if all > 1 {
            lines.push(vec![FlatSpan {
                text: format!("{done}/{all}"),
                color: 0xaaaaaa,
                bold: false,
                marks: 0,
                events: None,
            }]);
        }
        lines
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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
        a.draw(&mut ui, (100.0, 100.0), &Lang::new());
        a.draw_toasts(&mut ui, now);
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
}
