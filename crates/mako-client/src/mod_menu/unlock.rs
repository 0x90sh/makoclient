//! The part of an item's page in the Store that says how to unlock it and how far the player is.

use std::borrow::Cow;

use mako_auth::{Unlock, UnlockStep};
use mako_render::{Color, Ui, Weight, rgb, rgba};

use super::locker::{COIN, tile};
use super::shop::{more_like_h, share_bar};
use super::{CLAIM_ERROR, Hit, ModMenu, STORE_BUTTON_H, TEXT, alpha, fit, wrap};
use crate::unlocks::{self, Link};
use crate::widgets::Rect;

/// Up to this many friends get a place of their own.
const MAX_PLACES: u32 = 12;
const PLACE_GAP: f32 = 4.0;
const PLACE_H: f32 = 40.0;
const PLACE_MAX_H: f32 = 54.0;
const PLACE_MIN_H: f32 = 22.0;
const GAP: f32 = 9.0;
const MAX_GAP: f32 = 15.0;
const STEP_TEXT: f32 = 5.6;
const HOW_GAP: f32 = 6.0;
const HOW_PAD: f32 = 8.0;
const HOW_TITLE: f32 = 5.8;
const HOW_TEXT: f32 = 5.0;
const HOW_LINES: usize = 3;
const HOW: [(&str, &str); 3] = [
    (
        "Invite friends",
        "Make an invite in our Discord that never expires.",
    ),
    (
        "They join our Discord",
        "They use your invite and stay in the Discord.",
    ),
    (
        "They link it in Mako",
        "They play Mako and link their Discord in the launcher.",
    ),
];

pub(super) const BY_ITSELF: &str = "It unlocks by itself when you are done.";

/// The texts above the steps.
pub(super) struct Head<'a> {
    pub name: &'a str,
    pub sub: &'a str,
    pub about: &'a str,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Place {
    /// Joined our Discord and linked it.
    Done,
    /// Joined our Discord only.
    Soon,
    Open,
}

fn place(step: &UnlockStep, n: u32) -> Place {
    if n < step.have {
        Place::Done
    } else if n < step.have + step.soon {
        Place::Soon
    } else {
        Place::Open
    }
}

/// How the height of the page is shared out.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Heights {
    places: f32,
    gap: f32,
    how: bool,
}

/// `free` is the height for the places, the three cards of the height `how` and the gap after each of them.
/// `more` is what the row with other items would need below.
fn share_out(free: f32, how: f32, more: f32) -> Heights {
    let least = PLACE_MIN_H + GAP + how + GAP;
    if free < least {
        let places = (free - GAP).min(PLACE_H);
        return Heights {
            places,
            gap: GAP,
            how: false,
        };
    }
    let free = free - how;
    let normal = PLACE_H + GAP * 2.0;
    if free < normal || free >= normal + more {
        let places = (free - GAP * 2.0).min(PLACE_H);
        return Heights {
            places,
            gap: GAP,
            how: true,
        };
    }
    let places = (free - GAP * 2.0).min(PLACE_MAX_H);
    let gap = ((free - places) / 2.0).min(MAX_GAP);
    Heights {
        places,
        gap,
        how: true,
    }
}

/// What the bottom of the page offers.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Next {
    /// Everything is done, the server only has to notice.
    Nothing(&'static str),
    Link(Option<String>),
    Linking,
    Invite,
}

fn next(unlock: &Unlock, linked: bool, link: Link) -> Next {
    if unlock.checking {
        return Next::Nothing("All done. We check it, and then it is yours.");
    }
    if unlock.steps.iter().all(|step| step.have >= step.need) {
        return Next::Nothing("All done. It unlocks in a moment.");
    }
    if !linked && unlocks::needs_discord(unlock) {
        return match link {
            Link::Requested | Link::Waiting => Next::Linking,
            Link::Failed(text) => Next::Link(Some(text)),
            Link::Idle => Next::Link(None),
        };
    }
    if unlocks::friends(unlock).is_some_and(|step| step.have < step.need) {
        return Next::Invite;
    }
    Next::Nothing(BY_ITSELF)
}

/// A head and shoulders in the middle of `rect`.
fn friend(ui: &mut Ui, rect: Rect, color: Color) {
    let head = (rect.h * 0.3).min(rect.w * 0.42).round();
    let body_w = (head * 1.75).round();
    let body_h = (head * 0.8).round();
    let gap = (head * 0.16).max(1.0);
    let x = rect.x + rect.w / 2.0;
    let y = rect.y + (rect.h - head - gap - body_h) / 2.0;
    ui.rect(x - head / 2.0, y, head, head, color, head * 0.22);
    let body = y + head + gap;
    ui.rect(x - body_w / 2.0, body, body_w, body_h, color, body_h * 0.38);
}

fn place_colors(place: Place) -> (Color, Color) {
    match place {
        Place::Done => (rgba(COIN, 0.2), rgb(COIN)),
        Place::Soon => (rgba(COIN, 0.07), rgba(COIN, 0.42)),
        Place::Open => (rgba(0xffffff, 0.045), rgba(0xffffff, 0.13)),
    }
}

fn places(ui: &mut Ui, area: Rect, step: &UnlockStep) {
    let count = step.need as f32;
    let w = (area.w - PLACE_GAP * (count - 1.0)) / count;
    for n in 0..step.need {
        let x = area.x + n as f32 * (w + PLACE_GAP);
        let rect = Rect::new(x, area.y, w, area.h);
        let (back, front) = place_colors(place(step, n));
        ui.rect(rect.x, rect.y, rect.w, rect.h, back, 5.0);
        friend(ui, rect, front);
    }
}

/// What the colours of the places mean, with the numbers.
fn legend(step: &UnlockStep) -> [(Place, Option<String>); 3] {
    let open = step.need - step.have - step.soon;
    let some = |count: u32, text: String| (count > 0).then_some(text);
    [
        (
            Place::Done,
            some(
                step.have,
                format!("{} joined Discord and linked", step.have),
            ),
        ),
        (
            Place::Soon,
            some(
                step.soon,
                format!("{} joined Discord, not linked yet", step.soon),
            ),
        ),
        (Place::Open, some(open, format!("{open} to go"))),
    ]
}

fn right_text(ui: &mut Ui, right: f32, y: f32, text: &str, size: f32, weight: Weight, c: Color) {
    let w = ui.text_width(text, size, weight);
    ui.text(right - w, y, text, size, weight, c);
}

fn how_card_w(w: f32) -> f32 {
    (w - HOW_GAP * 2.0) / HOW.len() as f32
}

fn how_h(ui: &Ui, texts: &[Vec<String>; 3]) -> f32 {
    let lines = texts.iter().map(Vec::len).max().unwrap_or(0);
    let lines = lines.min(HOW_LINES) as f32 * ui.line_height(HOW_TEXT);
    HOW_PAD * 2.0 + ui.line_height(HOW_TITLE) + 2.0 + lines
}

impl ModMenu {
    /// Draws the page of a locked item into `area`. The height below the steps that is still free comes back.
    pub(super) fn draw_unlock(
        &mut self,
        ui: &mut Ui,
        area: Rect,
        head: &Head<'_>,
        unlock: &Unlock,
    ) -> Rect {
        let Rect { x, w, .. } = area;
        let muted = self.palette.muted;
        let friends = unlocks::friends(unlock).filter(|step| step.need <= MAX_PLACES);
        let main = friends.or(match &unlock.steps[..] {
            [step] if step.need > 1 => Some(step),
            _ => None,
        });
        let mut y = area.y;
        let big = main.map_or_else(|| unlocks::short(unlock), unlocks::count);
        let big_w = ui.text_width(&big, 12.0, Weight::SemiBold);
        let name = fit(ui, head.name, 12.0, Weight::SemiBold, w - big_w - 8.0);
        ui.text(x, y, &name, 12.0, Weight::SemiBold, rgb(TEXT));
        right_text(ui, x + w, y, &big, 12.0, Weight::SemiBold, rgb(COIN));
        y += ui.line_height(12.0) + 1.0;
        let sub: Cow<'_, str> = match &unlock.ends_on {
            Some(day) => Cow::Owned(format!("{}, until {day}", head.sub)),
            None => Cow::Borrowed(head.sub),
        };
        let unit = if friends.is_some() { "friends" } else { "" };
        let unit_w = ui.text_width(unit, 5.0, Weight::Regular);
        let sub = fit(ui, &sub, 5.0, Weight::Regular, w - unit_w - 8.0);
        ui.text(x, y, &sub, 5.0, Weight::Regular, muted);
        right_text(ui, x + w, y, unit, 5.0, Weight::Regular, muted);
        y += ui.line_height(5.0) + 5.0;

        let line = ui.line_height(5.0);
        let next = next(unlock, unlocks::discord_linked(), unlocks::link());
        let end = area.y + area.h;
        let foot = match next {
            Next::Nothing(_) => end - line - 8.0,
            _ => end - STORE_BUTTON_H - line - 8.0,
        };
        for text in wrap(ui, head.about, 5.0, w).iter().take(3) {
            ui.text(x, y, text, 5.0, Weight::Regular, muted);
            y += line;
        }
        y += GAP;

        let how_texts =
            HOW.map(|(_, about)| wrap(ui, about, HOW_TEXT, how_card_w(w) - HOW_PAD * 2.0));
        let how_h = how_h(ui, &how_texts);
        let row_h = ui.line_height(STEP_TEXT) + 6.0;
        let rows = unlock.steps.len() - usize::from(friends.is_some());
        let around = ui.line_height(6.0) + 4.0 + 5.0 + ui.line_height(4.8);
        let free = foot - y - around - rows as f32 * (row_h + GAP);
        let heights = share_out(free, how_h, more_like_h(ui));
        for step in &unlock.steps {
            if friends.is_some_and(|main| main == step) {
                y = self.draw_friends(ui, Rect::new(x, y, w, heights.places), step) + heights.gap;
            } else if y + row_h <= foot {
                self.draw_step(ui, Rect::new(x, y, w, row_h), step);
                y += row_h + GAP;
            }
        }
        if friends.is_some() && heights.how {
            self.draw_how(ui, Rect::new(x, y, w, how_h), &how_texts);
            y += how_h + heights.gap;
        }
        let note = unlock.steps.iter().find(|step| !step.note.is_empty());
        let note = note.map_or("", |step| &*step.note);
        let button = Rect::new(x, end - STORE_BUTTON_H, w, STORE_BUTTON_H);
        self.draw_next(ui, button, next, note);
        Rect::new(x, y, w, (foot - y).max(0.0))
    }

    /// The height of `area` is that of the places. The end of the line below them comes back.
    fn draw_friends(&self, ui: &mut Ui, area: Rect, step: &UnlockStep) -> f32 {
        let size = 6.0;
        let mut y = area.y;
        let title = fit(ui, &step.text, size, Weight::SemiBold, area.w);
        ui.text(area.x, y, &title, size, Weight::SemiBold, rgb(TEXT));
        y += ui.line_height(size) + 4.0;
        if area.h >= PLACE_MIN_H {
            places(ui, Rect::new(area.x, y, area.w, area.h), step);
            y += area.h + 5.0;
        } else {
            let share = step.have as f32 / step.need as f32;
            share_bar(ui, Rect::new(area.x, y, area.w, 3.0), share);
            y += 8.0;
        }
        let line = ui.line_height(4.8);
        let mut x = area.x;
        for (place, text) in legend(step) {
            let Some(text) = text else { continue };
            let d = 4.0;
            let (_, color) = place_colors(place);
            let w = ui.text_width(&text, 4.8, Weight::Regular);
            if x + d + 3.0 + w > area.x + area.w {
                break;
            }
            ui.rect(x, y + (line - d) / 2.0, d, d, color, 1.2);
            let muted = self.palette.muted;
            ui.text(x + d + 3.0, y, &text, 4.8, Weight::Regular, muted);
            x += d + 3.0 + w + 10.0;
        }
        y + line
    }

    /// One condition as a line: what, how much of it, and a bar.
    fn draw_step(&self, ui: &mut Ui, area: Rect, step: &UnlockStep) {
        let size = STEP_TEXT;
        let right = area.x + area.w;
        let done = step.have >= step.need;
        let count = match (step.need, done) {
            (1, false) => "Not yet".into(),
            (_, true) => "Done".into(),
            _ => unlocks::count(step),
        };
        let color = if done { rgb(COIN) } else { self.palette.muted };
        let count_w = ui.text_width(&count, size, Weight::SemiBold);
        right_text(ui, right, area.y, &count, size, Weight::SemiBold, color);
        let room = area.w - count_w - 8.0;
        let text = fit(ui, &step.text, size, Weight::SemiBold, room);
        ui.text(area.x, area.y, &text, size, Weight::SemiBold, rgb(TEXT));
        let share = step.have as f32 / step.need as f32;
        let bar = Rect::new(area.x, area.y + area.h - 3.0, area.w, 3.0);
        share_bar(ui, bar, share);
    }

    /// The three things that have to happen for a friend to count.
    fn draw_how(&self, ui: &mut Ui, area: Rect, texts: &[Vec<String>; 3]) {
        let w = how_card_w(area.w);
        let room = w - HOW_PAD * 2.0;
        for (n, ((title, _), lines)) in HOW.into_iter().zip(texts).enumerate() {
            let card = area.x + n as f32 * (w + HOW_GAP);
            ui.rect(card, area.y, w, area.h, tile(false), 6.0);
            let (x, mut y) = (card + HOW_PAD, area.y + HOW_PAD);
            let title = fit(ui, title, HOW_TITLE, Weight::SemiBold, room);
            ui.text(x, y, &title, HOW_TITLE, Weight::SemiBold, rgb(TEXT));
            y += ui.line_height(HOW_TITLE) + 2.0;
            for line in lines.iter().take(HOW_LINES) {
                let muted = self.palette.muted;
                ui.text(x, y, line, HOW_TEXT, Weight::Regular, muted);
                y += ui.line_height(HOW_TEXT);
            }
        }
    }

    fn draw_next(&mut self, ui: &mut Ui, button: Rect, next: Next, note: &str) {
        let line = ui.line_height(5.0);
        let above = button.y - line - 4.0;
        let center = |ui: &mut Ui, y: f32, text: &str, color: Color| {
            let text = fit(ui, text, 5.0, Weight::Regular, button.w);
            let w = ui.text_width(&text, 5.0, Weight::Regular);
            let x = button.x + (button.w - w) / 2.0;
            ui.text(x, y, &text, 5.0, Weight::Regular, color);
        };
        let muted = alpha(self.palette.muted, 0.85);
        match next {
            Next::Nothing(text) => center(ui, button.y + button.h - line, text, muted),
            Next::Link(problem) => {
                match &problem {
                    Some(text) => center(ui, above, text, rgb(CLAIM_ERROR)),
                    None => center(
                        ui,
                        above,
                        "Link your own Discord first, so your friends count.",
                        muted,
                    ),
                }
                self.button(ui, button, Hit::LinkDiscord, "Link your Discord", true);
            }
            Next::Linking => {
                center(ui, above, "Say yes to Discord in your browser.", muted);
                self.button(ui, button, Hit::LinkCancel, "Cancel", false);
            }
            Next::Invite => {
                center(ui, above, note, muted);
                self.button(ui, button, Hit::StoreJoin, "Open the Mako Discord", true);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn step(kind: &str, have: u32, need: u32, soon: u32) -> UnlockStep {
        UnlockStep {
            kind: kind.into(),
            text: "Text".into(),
            note: String::new(),
            have,
            need,
            soon,
        }
    }

    fn unlock(steps: &[UnlockStep]) -> Unlock {
        Unlock {
            steps: steps.to_vec(),
            ..Unlock::default()
        }
    }

    #[test]
    fn every_friend_has_the_right_place() {
        let friends = step("invites_linked", 2, 5, 1);
        let all: Vec<Place> = (0..5).map(|n| place(&friends, n)).collect();
        assert_eq!(
            all,
            [
                Place::Done,
                Place::Done,
                Place::Soon,
                Place::Open,
                Place::Open
            ]
        );
        let texts: Vec<String> = legend(&friends)
            .into_iter()
            .filter_map(|entry| entry.1)
            .collect();
        assert_eq!(
            texts,
            [
                "2 joined Discord and linked",
                "1 joined Discord, not linked yet",
                "2 to go"
            ]
        );
        let none = legend(&step("invites_linked", 0, 5, 0));
        assert!(none[0].1.is_none() && none[1].1.is_none());
    }

    #[test]
    fn the_page_fills_its_height_and_drops_what_does_not_fit() {
        let (how, more) = (30.0, 100.0);
        let small = share_out(50.0, how, more);
        assert!(!small.how && small.places <= PLACE_H);
        assert!(share_out(20.0, how, more).places < PLACE_MIN_H);
        for free in 70..250 {
            let free = free as f32;
            let page = share_out(free, how, more);
            let used = page.places + how + page.gap * 2.0;
            assert!(page.how && used <= free + 0.01, "{free}: {page:?}");
            assert!((PLACE_MIN_H..=PLACE_MAX_H).contains(&page.places));
        }
        let some = share_out(110.0, how, more);
        assert_eq!(some.places, PLACE_MAX_H);
        assert!(some.gap > GAP);
        let much = share_out(PLACE_H + GAP * 2.0 + how + more, how, more);
        assert_eq!((much.places, much.gap), (PLACE_H, GAP));
    }

    #[test]
    fn the_next_thing_to_do_fits_the_state() {
        let friends = unlock(&[step("invites_linked", 2, 5, 1)]);
        let failed = Link::Failed("No".into());
        assert_eq!(next(&friends, false, Link::Idle), Next::Link(None));
        assert_eq!(next(&friends, false, Link::Waiting), Next::Linking);
        assert_eq!(
            next(&friends, false, failed.clone()),
            Next::Link(Some("No".into()))
        );
        assert_eq!(next(&friends, true, failed), Next::Invite);
        let days = unlock(&[step("play_days", 2, 5, 0)]);
        assert!(matches!(next(&days, false, Link::Idle), Next::Nothing(_)));
        let done = unlock(&[step("invites_linked", 5, 5, 0)]);
        assert!(matches!(next(&done, false, Link::Idle), Next::Nothing(_)));
        let mut checked = friends;
        checked.checking = true;
        assert!(matches!(next(&checked, true, Link::Idle), Next::Nothing(_)));
    }
}
