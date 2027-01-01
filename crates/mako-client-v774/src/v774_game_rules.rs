//! The Game Rules screen of Create New World, in units of the scaled screen
//! (`1.21.11-game-rules`, runs 53168833465 and 53169709778).

use mako_integrated_server::v774::{Heading, Rule, RuleKind, Rules};
use mako_render::{Ui, Weight};
use winit::keyboard::KeyCode;

use crate::v774_chat::{FlatSpan, draw_tooltip, spans_width, wrap_spans};
use crate::v774_edit::{Field, Mods};
use crate::v774_focus::{Way, step};
use crate::v774_frames::{self, Behind};
use crate::v774_options::{Lang, draw_button, shadowed};
use crate::v774_pack_screen::wrap_text;
use crate::v774_server_hud::draw_spans;
use crate::widgets::Rect;

/// The list lies this far below the top and above the bottom of the screen.
const EDGE: f32 = 33.0;
const ROW_H: f32 = 24.0;
/// Empty above the first row.
const HEAD: f32 = 4.0;
const ROW_W: f32 = 220.0;
const LABEL_X: f32 = -108.0;
/// The button or the box of a rule.
const CONTROL: (f32, f32, f32) = (63.0, 44.0, 20.0);
/// A label of 167 stays in one line, one of 183 does not: it has room up to the button.
const LABEL_W: f32 = CONTROL.0 - LABEL_X;
/// A line of 148 stays whole in a tooltip, one of 152 does not.
const TIP_W: f32 = 150.0;
const BAR_X: f32 = 118.0;
const MAX_TEXT: usize = 32;
const TEXT_SIZE: f32 = 8.0;

const WHITE: u32 = 0xffffff;
const TEXT: u32 = 0xe0e0e0;
const YELLOW: u32 = 0xffff55;
const GREY: u32 = 0xaaaaaa;
const WRONG: u32 = 0xff0000;

/// What a click or a key did.
pub(crate) enum Answer {
    Stay,
    Done(Box<Rules>),
    Cancel,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Part {
    Rule(Rule),
    Done,
    Cancel,
}

enum Row {
    Heading(Heading),
    Rule(Rule),
}

pub(crate) struct RulesPage {
    rows: Vec<Row>,
    /// The truth values. Numbers count as they stand in their boxes.
    rules: Rules,
    boxes: Vec<(Rule, Field)>,
    focus: Option<Part>,
    scroll: f32,
    /// How far below the top of the scroll bar's thumb the mouse holds it.
    bar_held: Option<f32>,
}

impl RulesPage {
    pub fn new(rules: &Rules) -> Self {
        let (mut rows, mut boxes) = (Vec::new(), Vec::new());
        let mut heading = None;
        for rule in Rule::all() {
            if heading.replace(rule.heading()) != Some(rule.heading()) {
                rows.push(Row::Heading(rule.heading()));
            }
            rows.push(Row::Rule(rule));
            if let RuleKind::Number { .. } = rule.kind() {
                let mut text = Field::new(MAX_TEXT);
                text.set(&rule.shown(rules.number(rule)));
                boxes.push((rule, text));
            }
        }
        Self {
            rows,
            rules: *rules,
            boxes,
            focus: None,
            scroll: 0.0,
            bar_held: None,
        }
    }

    /// The rules as they stand here, unless a box holds something its rule does not allow.
    fn chosen(&self) -> Option<Rules> {
        let mut rules = self.rules;
        for (rule, text) in &self.boxes {
            rules.set(*rule, number(*rule, text.text())?);
        }
        Some(rules)
    }

    fn row_y(&self, row: usize) -> f32 {
        EDGE + HEAD + row as f32 * ROW_H - self.scroll.floor()
    }

    fn controls(&self, width: f32) -> impl Iterator<Item = (Part, Rect)> + '_ {
        let (x, w, h) = CONTROL;
        let x = centre(width) + x;
        let rows = self.rows.iter().enumerate();
        rows.filter_map(move |(index, row)| match row {
            Row::Heading(_) => None,
            Row::Rule(rule) => {
                let rect = Rect::new(x, self.row_y(index), w, h);
                Some((Part::Rule(*rule), rect))
            }
        })
    }

    fn max_scroll(&self, height: f32) -> f32 {
        let content = self.rows.len() as f32 * ROW_H + HEAD;
        (content - list_height(height)).max(0.0)
    }

    /// The scroll bar's track and the top and height of its thumb, as on the world list.
    fn bar(&self, (w, h): (f32, f32)) -> Option<(Rect, f32, f32)> {
        let max = self.max_scroll(h);
        if max <= 0.0 {
            return None;
        }
        let track = list_height(h);
        let thumb = (track * track / (track + max))
            .floor()
            .clamp(32.0, (track - 8.0).max(32.0));
        let y = EDGE + ((track - thumb) * self.scroll / max).floor();
        Some((Rect::new(centre(w) + BAR_X, EDGE, 6.0, track), y, thumb))
    }

    pub fn press(&mut self, cursor: (f32, f32), size: (f32, f32)) -> Answer {
        for (part, rect) in footer(size) {
            if rect.contains(cursor) {
                return self.activate(part);
            }
        }
        if !in_list(cursor.1, size.1) {
            return Answer::Stay;
        }
        if let Some((track, y, thumb)) = self.bar(size)
            && track.contains(cursor)
        {
            let on_thumb = (y..y + thumb).contains(&cursor.1);
            self.bar_held = Some(if on_thumb { cursor.1 - y } else { thumb / 2.0 });
            self.drag(cursor, size);
            return Answer::Stay;
        }
        let hit = self
            .controls(size.0)
            .find(|(_, rect)| rect.contains(cursor));
        let Some((part, _)) = hit else {
            return Answer::Stay;
        };
        self.focus = Some(part);
        self.activate(part)
    }

    fn activate(&mut self, part: Part) -> Answer {
        match part {
            Part::Done => {
                let chosen = self.chosen().map(Box::new);
                return chosen.map_or(Answer::Stay, Answer::Done);
            }
            Part::Cancel => return Answer::Cancel,
            Part::Rule(rule) => {
                if let RuleKind::Truth(_) = rule.kind() {
                    self.rules.set(rule, i32::from(!self.rules.truth(rule)));
                }
            }
        }
        Answer::Stay
    }

    pub fn key(&mut self, code: KeyCode, typed: Option<&str>, height: f32) -> Answer {
        if code == KeyCode::Escape {
            return Answer::Cancel;
        }
        let focus = self.focus;
        let mut boxes = self.boxes.iter_mut();
        let written = boxes.find(|(rule, _)| focus == Some(Part::Rule(*rule)));
        let way = Way::of(code, false)
            .filter(|way| written.is_none() || !matches!(way, Way::Left | Way::Right));
        if let Some(way) = way {
            self.walk(way, height);
        } else if let Some((_, text)) = written {
            text.key(code, typed, Mods::default());
        } else if matches!(code, KeyCode::Enter | KeyCode::NumpadEnter | KeyCode::Space)
            && let Some(part) = focus
        {
            return self.activate(part);
        }
        Answer::Stay
    }

    /// Up and down go through the list row by row, and the list follows.
    fn walk(&mut self, way: Way, height: f32) {
        let list: Vec<(Part, Rect)> = self.controls(0.0).collect();
        let at = |part| list.iter().position(|(other, _)| *other == part);
        let beside = self.focus.and_then(at).and_then(|at| match way {
            Way::Up => list.get(at.checked_sub(1)?),
            Way::Down => list.get(at + 1),
            _ => None,
        });
        let next = beside.map(|(part, _)| *part).or_else(|| {
            let mut spots = list.clone();
            if !way.is_tab() {
                spots.retain(|(_, rect)| in_list(rect.y, height));
            }
            spots.extend(footer((0.0, height)));
            spots.retain(|(part, _)| *part != Part::Done || self.chosen().is_some());
            step(&spots, self.focus, way)
        });
        let Some(next) = next else { return };
        self.focus = Some(next);
        let row = self
            .rows
            .iter()
            .position(|row| matches!(row, Row::Rule(rule) if Part::Rule(*rule) == next));
        if let Some(row) = row {
            let top = row as f32 * ROW_H;
            let lowest = (top + ROW_H + HEAD - list_height(height)).min(top);
            self.scroll = self.scroll.clamp(lowest, top);
        }
    }

    /// Half a row a notch.
    pub fn scroll(&mut self, notches: f32, height: f32) {
        let next = self.scroll - notches * ROW_H / 2.0;
        self.scroll = next.clamp(0.0, self.max_scroll(height));
    }

    pub fn drag(&mut self, cursor: (f32, f32), size: (f32, f32)) {
        if let Some(held) = self.bar_held
            && let Some((track, _, thumb)) = self.bar(size)
        {
            let share = (cursor.1 - held - track.y) / (track.h - thumb).max(1.0);
            self.scroll = share.clamp(0.0, 1.0) * self.max_scroll(size.1);
        }
    }

    pub fn release(&mut self) {
        self.bar_held = None;
    }

    pub fn draw(&self, ui: &mut Ui, cursor: (f32, f32), lang: &Lang) {
        let (w, h) = ui.size();
        let title = tr(lang, "editGamerule.title", "Edit Game Rules");
        let width = ui.text_width(title, TEXT_SIZE, Weight::Regular);
        shadowed(ui, ((w - width) / 2.0).floor(), 12.0, title, WHITE);
        let list = Rect::new(0.0, EDGE, w, list_height(h));
        v774_frames::list(ui, Behind::Title, list, self.scroll);
        v774_frames::header_line(ui, Behind::Title, (0.0, EDGE, w));
        v774_frames::footer_line(ui, Behind::Title, (0.0, h - EDGE, w));
        ui.set_clip(Some((0.0, EDGE, w, list.h)));
        let pointed = in_list(cursor.1, h);
        let mut tip = None;
        for (index, row) in self.rows.iter().enumerate() {
            let y = self.row_y(index);
            if y + ROW_H < EDGE || y > h - EDGE {
                continue;
            }
            match row {
                Row::Heading(heading) => draw_heading(ui, y, *heading, lang),
                Row::Rule(rule) => {
                    self.draw_rule(ui, y, *rule, cursor, lang);
                    let row = Rect::new(centre(w) - ROW_W / 2.0, y, ROW_W, ROW_H);
                    if pointed && row.contains(cursor) {
                        tip = Some(*rule);
                    }
                }
            }
        }
        ui.set_clip(None);
        if let Some((track, y, thumb)) = self.bar((w, h)) {
            v774_frames::scroll_bar(ui, track, y, thumb);
        }
        let complete = self.chosen().is_some();
        for (part, rect) in footer((w, h)) {
            let (label, works) = if part == Part::Done {
                (tr(lang, "gui.done", "Done"), complete)
            } else {
                (tr(lang, "gui.cancel", "Cancel"), true)
            };
            let lit = rect.contains(cursor) || self.focus == Some(part);
            draw_button(ui, rect, label, works, works && lit, TEXT);
        }
        if let Some(rule) = tip {
            draw_tip(ui, rule, cursor, lang);
        }
    }

    fn draw_rule(&self, ui: &mut Ui, y: f32, rule: Rule, cursor: (f32, f32), lang: &Lang) {
        let (w, h) = ui.size();
        let left = centre(w);
        let label = tr(lang, rule.language_key(), rule.name());
        let lines = wrap_text(ui, label, LABEL_W);
        let first = if lines.len() == 1 { y + 5.0 } else { y };
        for (index, line) in lines.iter().enumerate() {
            let y = first + 10.0 * index as f32;
            shadowed(ui, left + LABEL_X, y, line, WHITE);
        }
        let rect = Rect::new(left + CONTROL.0, y, CONTROL.1, CONTROL.2);
        let focused = self.focus == Some(Part::Rule(rule));
        if let Some((_, text)) = self.boxes.iter().find(|(other, _)| *other == rule) {
            v774_frames::field(ui, rect, focused);
            let good = number(rule, text.text()).is_some();
            let place = (rect.x + 4.0, rect.y + 6.0, rect.w - 8.0, 11.0);
            text.draw(ui, place, if good { TEXT } else { WRONG }, 0, focused);
            return;
        }
        let state = if self.rules.truth(rule) {
            tr(lang, "options.on", "ON")
        } else {
            tr(lang, "options.off", "OFF")
        };
        let lit = focused || (in_list(cursor.1, h) && rect.contains(cursor));
        draw_button(ui, rect, state, true, lit, TEXT);
    }
}

/// What a box holds: a whole number the rule allows. A plus sign is none of it.
fn number(rule: Rule, text: &str) -> Option<i32> {
    let RuleKind::Number { min, max, .. } = rule.kind() else {
        return None;
    };
    let value = text.parse().ok().filter(|_| !text.starts_with('+'))?;
    (min..=max).contains(&value).then_some(value)
}

fn centre(width: f32) -> f32 {
    (width / 2.0).floor()
}

fn list_height(height: f32) -> f32 {
    height - 2.0 * EDGE
}

fn in_list(y: f32, height: f32) -> bool {
    (EDGE..height - EDGE).contains(&y)
}

fn footer((w, h): (f32, f32)) -> [(Part, Rect); 2] {
    let at = |x| Rect::new(centre(w) + x, h - 26.0, 150.0, 20.0);
    [(Part::Done, at(-154.0)), (Part::Cancel, at(4.0))]
}

fn tr<'a>(lang: &'a Lang, key: &str, fallback: &'a str) -> &'a str {
    lang.get(key).map_or(fallback, String::as_str)
}

fn span(text: &str, color: u32, bold: bool) -> FlatSpan {
    FlatSpan {
        text: text.to_owned(),
        color,
        bold,
        marks: 0,
        events: None,
        look: None,
    }
}

fn draw_heading(ui: &mut Ui, y: f32, heading: Heading, lang: &Lang) {
    let key = format!("gamerule.category.{}", heading.name());
    let text = [span(tr(lang, &key, heading.name()), YELLOW, true)];
    let width = spans_width(ui, &text);
    let x = centre(ui.size().0) - (width / 2.0).floor();
    draw_spans(ui, (x, y + 5.0), &text, 1.0, true);
}

fn draw_tip(ui: &mut Ui, rule: Rule, cursor: (f32, f32), lang: &Lang) {
    let mut lines = vec![vec![span(rule.name(), YELLOW, false)]];
    if let Some(text) = lang.get(&format!("{}.description", rule.language_key())) {
        let mut text = wrap_spans(ui, &[span(text, WHITE, false)], TIP_W);
        // The space a line was broken at would make the box wider.
        for last in text.iter_mut().filter_map(|line| line.last_mut()) {
            last.text.truncate(last.text.trim_end().len());
        }
        lines.extend(text);
    }
    let default = rule.shown(Rules::default().number(rule));
    let text = tr(lang, "editGamerule.default", "Default: %s").replacen("%s", &default, 1);
    lines.push(vec![span(&text, GREY, false)]);
    draw_tooltip(ui, &lines, cursor);
}
