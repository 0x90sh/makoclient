//! The Social Interactions screen (Player Reporting in the pause menu, key P): who is on the
//! server, and whose messages the chat hides. Places and colours are from the real 1.21.11 client
//! (`1.21.11-screens-social`).

use mako_protocol::v774::login::ProfileProperty;
use mako_render::{Ui, Weight, rgb};
use mako_world_v774::PlayerList;
use rustc_hash::FxHashMap;
use winit::event::MouseButton;
use winit::keyboard::KeyCode;

use crate::v774_chat::{FlatSpan, MARK_ITALIC};
use crate::v774_containers::{ContainerTextures, Sprite};
use crate::v774_edit::{Field, Mods};
use crate::v774_focus::{Way, step};
use crate::v774_options::{Lang, compose, draw_button, draw_text_at, shadowed};
use crate::v774_server_hud::draw_spans;
use crate::v774_worlds::draw_hover_text_at;
use crate::widgets::Rect;

const WHITE: u32 = 0xffffff;
const EDGE: u32 = 0xa0a0a0;
const GRAY: u32 = 0xa8a8a8;
const ROW: u32 = 0x4a4a4a;
/// The row of somebody with a line under the name, and how solid that white line is.
const DARK_ROW: u32 = 0x303030;
const STATUS_ALPHA: f32 = 140.0 / 255.0;
const HINT: u32 = 0xa8a8a8;
const TEXT_SIZE: f32 = 8.0;
const MAX_SEARCH: usize = 16;
/// With this many, those who left are forgotten.
const MAX_PEOPLE: usize = 4096;
/// Where "Manage with Microsoft account" leads (run 52355603888).
const ACCOUNT_PAGE: &str = "https://aka.ms/javablocking";
/// The shade over the face of somebody who left, which leaves 65 of 255 of it.
const GONE_SHADE: [f32; 4] = [0.0, 0.0, 0.0, 190.0 / 255.0];

const TITLE_Y: f32 = 12.0;
const LABEL_Y: f32 = 35.0;
const TABS_Y: f32 = 45.0;
const TAB_W: f32 = 73.0;
const TAB_STEP: f32 = 74.0;
const BUTTON_H: f32 = 20.0;
const PANEL_Y: f32 = 64.0;
const PANEL: (f32, f32) = (236.0, 34.0);
const PANEL_BORDER: f32 = 8.0;
const SEARCH_Y: f32 = 74.0;
const LIST_Y: f32 = 88.0;
const FIRST_ROW: f32 = 4.0;
const ROW_H: f32 = 32.0;
const ROW_STEP: f32 = 36.0;
const ROW_W: f32 = 216.0;
const FACE: f32 = 24.0;

/// The list under the search box, measured at windows 240 and 480 high.
fn list_height(height: f32) -> f32 {
    height - 160.0
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tab {
    All,
    Hidden,
    Blocked,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Spot {
    Tab(Tab),
    Search,
    /// The button of this row that hides or shows the messages.
    Hide(usize),
    Account,
    Done,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Person {
    pub uuid: u128,
    pub name: String,
    pub properties: Vec<ProfileProperty>,
    /// The player themselves, whose messages can't be hidden.
    pub own: bool,
    pub hidden: bool,
    /// Whether they are here now. Who left stays in the list as "Offline".
    pub here: bool,
}

/// Everybody who was in the player list since the player joined this server.
#[derive(Debug, Default)]
pub struct Acquaintances {
    generation: u64,
    people: FxHashMap<u128, Person>,
}

impl Acquaintances {
    /// Follows the player list; true when it changed.
    pub fn follow(&mut self, players: &PlayerList, own: Option<u128>) -> bool {
        if self.generation == players.generation() {
            return false;
        }
        self.generation = players.generation();
        for person in self.people.values_mut() {
            person.here = false;
        }
        for player in players.iter() {
            let person = self.people.entry(player.uuid).or_insert_with(|| Person {
                uuid: player.uuid,
                name: player.name.clone(),
                properties: player.properties.clone(),
                own: own == Some(player.uuid),
                hidden: false,
                here: true,
            });
            person.here = true;
            if person.name != player.name {
                person.name.clone_from(&player.name);
            }
        }
        if self.people.len() > MAX_PEOPLE {
            self.people.retain(|_, person| person.here);
        }
        true
    }

    pub fn forget(&mut self) {
        self.people.clear();
    }

    pub fn people(&self) -> impl Iterator<Item = &Person> {
        self.people.values()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SocialAction {
    None,
    Close,
    /// Asks whether to open this page.
    Link(&'static str),
    /// The chat hides or shows this player's messages from now on.
    Hide(u128, String, bool),
}

#[derive(Debug)]
pub struct SocialScreen {
    tab: Tab,
    focus: Option<Spot>,
    search: Field,
    scroll: f32,
    dragged: bool,
    people: Vec<Person>,
    /// The people of the open tab that the search finds.
    shown: Vec<usize>,
    label: String,
    /// Opened with Player Reporting, so closing leads back to the pause menu.
    from_pause: bool,
}

fn italic(text: &str, color: u32) -> FlatSpan {
    FlatSpan {
        events: None,
        text: text.into(),
        color,
        bold: false,
        marks: MARK_ITALIC,
    }
}

/// `social_interactions/background`, whose borders keep their size.
fn draw_panel(ui: &mut Ui, [u0, v0, u1, v1]: [f32; 4], rect: Rect) {
    let (w, h) = PANEL;
    let b = PANEL_BORDER;
    let parts = |size: f32, sheet: f32| {
        [
            (0.0, b, 0.0, b),
            (b, size - 2.0 * b, b, sheet - 2.0 * b),
            (size - b, b, sheet - b, b),
        ]
    };
    for (y, high, v, sheet_high) in parts(rect.h, h) {
        for (x, wide, u, sheet_wide) in parts(rect.w, w) {
            let at = |t: f32, from: f32, to: f32, size: f32| from + (to - from) * t / size;
            let src = [
                at(u, u0, u1, w),
                at(v, v0, v1, h),
                at(u + sheet_wide, u0, u1, w),
                at(v + sheet_high, v0, v1, h),
            ];
            ui.sprite(rect.x + x, rect.y + y, wide, high, src, rgb(WHITE));
        }
    }
}

impl SocialScreen {
    pub fn new(from_pause: bool) -> Self {
        Self {
            tab: Tab::All,
            focus: Some(Spot::Search),
            search: Field::new(MAX_SEARCH),
            scroll: 0.0,
            dragged: false,
            people: Vec::new(),
            shown: Vec::new(),
            label: String::new(),
            from_pause,
        }
    }

    pub fn from_pause(&self) -> bool {
        self.from_pause
    }

    /// Who was here since the player joined; `server` is what the line over the tabs calls this place.
    pub fn set_people(&mut self, mut people: Vec<Person>, server: &str, lang: &Lang) {
        people.sort_by_cached_key(|person| (!person.own, person.name.to_lowercase()));
        let here = people.iter().filter(|person| person.here).count();
        let count = here.to_string();
        let (key, english) = if here == 1 {
            (
                "gui.socialInteractions.server_label.single",
                "%s - %s player",
            )
        } else {
            (
                "gui.socialInteractions.server_label.multiple",
                "%s - %s players",
            )
        };
        self.label.clear();
        let pattern = lang.get(key).map_or(english, String::as_str);
        compose(&mut self.label, pattern, &[server, &count]);
        let same = people.len() == self.people.len()
            && (people.iter().zip(&self.people)).all(|(new, old)| new.uuid == old.uuid);
        self.people = people;
        if !same {
            self.sift();
        }
    }

    fn sift(&mut self) {
        let wanted = self.search.text().to_lowercase();
        self.shown.clear();
        let found = self.people.iter().enumerate().filter(|(_, person)| {
            let listed = match self.tab {
                Tab::All => true,
                Tab::Hidden => person.hidden,
                Tab::Blocked => false,
            };
            listed && person.name.to_lowercase().contains(&wanted)
        });
        self.shown.extend(found.map(|(index, _)| index));
    }

    fn list(size: (f32, f32)) -> Rect {
        let centre = (size.0 / 2.0).floor();
        Rect::new(centre - 108.0, LIST_Y, ROW_W, list_height(size.1))
    }

    fn most_scroll(&self, size: (f32, f32)) -> f32 {
        let rows = self.shown.len() as f32 * ROW_STEP + FIRST_ROW;
        (rows - list_height(size.1)).max(0.0)
    }

    fn row(&self, size: (f32, f32), index: usize) -> Rect {
        let list = Self::list(size);
        let y = list.y + FIRST_ROW + index as f32 * ROW_STEP - self.scroll;
        Rect::new(list.x, y, ROW_W, ROW_H)
    }

    fn hide_button(row: Rect) -> Rect {
        Rect::new(row.x + 168.0, row.y + 6.0, 20.0, 20.0)
    }

    fn report_button(row: Rect) -> Rect {
        Rect::new(row.x + 192.0, row.y + 6.0, 20.0, 20.0)
    }

    fn search_box(size: (f32, f32)) -> Rect {
        Rect::new((size.0 / 2.0).floor() - 91.0, SEARCH_Y, 200.0, 15.0)
    }

    fn done(size: (f32, f32)) -> Rect {
        let x = (size.0 / 2.0).floor() - 100.0;
        Rect::new(x, size.1 - 26.0, 200.0, BUTTON_H)
    }

    fn account(size: (f32, f32)) -> Rect {
        let list = Self::list(size);
        let x = (size.0 / 2.0).floor() - 100.0;
        Rect::new(x, list.y + list.h - 8.0, 200.0, BUTTON_H)
    }

    fn spots(&self, size: (f32, f32)) -> Vec<(Spot, Rect)> {
        let centre = (size.0 / 2.0).floor();
        let mut spots = Vec::with_capacity(self.shown.len() + 6);
        for (index, tab) in [Tab::All, Tab::Hidden, Tab::Blocked]
            .into_iter()
            .enumerate()
        {
            let x = centre - 110.0 + index as f32 * TAB_STEP;
            spots.push((Spot::Tab(tab), Rect::new(x, TABS_Y, TAB_W, BUTTON_H)));
        }
        spots.push((Spot::Search, Self::search_box(size)));
        for (index, person) in self.shown.iter().enumerate() {
            if !self.people[*person].own {
                let button = Self::hide_button(self.row(size, index));
                spots.push((Spot::Hide(index), button));
            }
        }
        if self.tab == Tab::Blocked {
            spots.push((Spot::Account, Self::account(size)));
        }
        spots.push((Spot::Done, Self::done(size)));
        spots
    }

    /// Whether the search box takes this key.
    pub fn writes(&self, code: KeyCode) -> bool {
        self.focus == Some(Spot::Search)
            && !matches!(
                code,
                KeyCode::Escape | KeyCode::Tab | KeyCode::ArrowUp | KeyCode::ArrowDown
            )
    }

    pub fn key(
        &mut self,
        code: KeyCode,
        typed: Option<&str>,
        mods: Mods,
        size: (f32, f32),
    ) -> SocialAction {
        if code == KeyCode::Escape {
            return SocialAction::Close;
        }
        if self.writes(code) {
            if self.search.key(code, typed, mods) {
                self.sift();
                self.scroll = 0.0;
            }
        } else if let Some(way) = Way::of(code, mods.shift) {
            self.focus = step(&self.spots(size), self.focus, way).or(self.focus);
            if let Some(Spot::Hide(index)) = self.focus {
                self.show_row(index, size);
            }
        } else if matches!(code, KeyCode::Enter | KeyCode::NumpadEnter | KeyCode::Space)
            && let Some(spot) = self.focus
        {
            return self.activate(spot);
        }
        SocialAction::None
    }

    fn show_row(&mut self, index: usize, size: (f32, f32)) {
        let top = index as f32 * ROW_STEP;
        let least = top + ROW_STEP + FIRST_ROW - list_height(size.1);
        self.scroll = self.scroll.clamp(least.min(top), top);
    }

    fn activate(&mut self, spot: Spot) -> SocialAction {
        match spot {
            Spot::Tab(tab) => {
                self.tab = tab;
                self.scroll = 0.0;
                self.sift();
            }
            Spot::Hide(index) => {
                let Some(person) = self.shown.get(index).map(|at| &mut self.people[*at]) else {
                    return SocialAction::None;
                };
                // The row stays where it is until the list is made anew.
                person.hidden = !person.hidden;
                return SocialAction::Hide(person.uuid, person.name.clone(), person.hidden);
            }
            Spot::Done => return SocialAction::Close,
            Spot::Account => return SocialAction::Link(ACCOUNT_PAGE),
            Spot::Search => {}
        }
        SocialAction::None
    }

    pub fn press(
        &mut self,
        button: MouseButton,
        cursor: (f32, f32),
        size: (f32, f32),
    ) -> SocialAction {
        if button != MouseButton::Left {
            return SocialAction::None;
        }
        if self.most_scroll(size) > 0.0 && Self::track(size).contains(cursor) {
            self.dragged = true;
            return SocialAction::None;
        }
        let list = Self::list(size);
        let hit = self.spots(size).into_iter().find(|(spot, rect)| {
            rect.contains(cursor) && (!matches!(spot, Spot::Hide(_)) || list.contains(cursor))
        });
        let Some((spot, _)) = hit else {
            return SocialAction::None;
        };
        self.focus = Some(spot);
        self.activate(spot)
    }

    pub fn release(&mut self) {
        self.dragged = false;
    }

    pub fn wheel(&mut self, notches: i32, size: (f32, f32)) {
        let to = self.scroll - notches as f32 * ROW_STEP / 2.0;
        self.scroll = to.clamp(0.0, self.most_scroll(size));
    }

    /// The bar follows the mouse that holds it.
    pub fn drag(&mut self, cursor: (f32, f32), size: (f32, f32)) {
        let most = self.most_scroll(size);
        if self.dragged && most > 0.0 {
            let track = Self::track(size);
            let thumb = Self::thumb(track, most);
            let along = (cursor.1 - track.y - thumb / 2.0) / (track.h - thumb);
            self.scroll = (along * most).clamp(0.0, most);
        }
    }

    fn track(size: (f32, f32)) -> Rect {
        let list = Self::list(size);
        Rect::new(list.x + list.w + 10.0, list.y, 6.0, list.h)
    }

    fn thumb(track: Rect, most: f32) -> f32 {
        (track.h * track.h / (track.h + most)).floor().max(32.0)
    }

    fn draw_search(&self, ui: &mut Ui, textures: &ContainerTextures, hint: &str) {
        let field = Self::search_box(ui.size());
        if let Some(src) = textures.sprite(Sprite::SearchIcon) {
            ui.sprite(field.x - 14.0, field.y + 2.0, 12.0, 12.0, src, rgb(WHITE));
        }
        let focused = self.focus == Some(Spot::Search);
        let edge = if focused { WHITE } else { EDGE };
        ui.rect(field.x, field.y, field.w, field.h, rgb(edge), 0.0);
        let (x, y) = (field.x + 1.0, field.y + 1.0);
        ui.rect(x, y, field.w - 2.0, field.h - 2.0, rgb(0), 0.0);
        let text = (field.x + 4.0, field.y + 3.0);
        if self.search.text().is_empty() && !focused {
            draw_spans(ui, text, &[italic(hint, HINT)], 1.0, true);
        } else {
            let place = (text.0, text.1, field.w - 8.0, 11.0);
            self.search.draw(ui, place, WHITE, 0, focused);
        }
    }

    /// What the button of a row does, under the button.
    fn draw_tooltip(&self, ui: &mut Ui, cursor: (f32, f32), lang: &Lang) {
        let size = ui.size();
        if !Self::list(size).contains(cursor) {
            return;
        }
        for (index, person) in self.shown.iter().enumerate() {
            let person = &self.people[*person];
            let row = self.row(size, index);
            if person.own || !row.contains(cursor) {
                continue;
            }
            let (hide, report) = (Self::hide_button(row), Self::report_button(row));
            let (rect, key, english) = if report.contains(cursor) {
                (
                    report,
                    "gui.socialInteractions.tooltip.report.disabled",
                    "The reporting service is unavailable",
                )
            } else if !hide.contains(cursor) {
                return;
            } else if person.hidden {
                (hide, "gui.socialInteractions.tooltip.show", "Show messages")
            } else {
                (hide, "gui.socialInteractions.tooltip.hide", "Hide messages")
            };
            let text = lang.get(key).map_or(english, String::as_str);
            // The text stands lower the lower the mouse is on the button: 19 below its top with the
            // mouse 1 pixel down, 20 at 5, 22 at 10, 24 at 14 and 27 at 19 (runs 52352191974 and
            // 52355603888). The curve is a fit to these five.
            let down = cursor.1 - rect.y;
            let top = rect.y + (19.0 + down / 5.0 + down * down / 80.0).floor();
            draw_hover_text_at(ui, (cursor.0, top + 12.0), text);
            return;
        }
    }

    fn draw_rows(
        &self,
        ui: &mut Ui,
        cursor: (f32, f32),
        lang: &Lang,
        textures: &ContainerTextures,
        face: &mut dyn FnMut(&mut Ui, &Person, Rect),
    ) {
        let size = ui.size();
        let list = Self::list(size);
        let clip = ui.narrow_clip((list.x, list.y, list.w, list.h));
        for (index, person) in self.shown.iter().enumerate() {
            let person = &self.people[*person];
            let row = self.row(size, index);
            if row.y + row.h <= list.y || row.y >= list.y + list.h {
                continue;
            }
            let status = match (person.hidden, person.here) {
                (false, true) => None,
                (true, true) => Some(("gui.socialInteractions.status_hidden", "Hidden")),
                (false, false) => Some(("gui.socialInteractions.status_offline", "Offline")),
                (true, false) => Some((
                    "gui.socialInteractions.status_hidden_offline",
                    "Hidden - Offline",
                )),
            };
            let ground = if status.is_some() { DARK_ROW } else { ROW };
            ui.rect(row.x, row.y, row.w, row.h, rgb(ground), 0.0);
            let at = Rect::new(row.x + 4.0, row.y + 4.0, FACE, FACE);
            face(ui, person, at);
            if !person.here {
                ui.rect(at.x, at.y, at.w, at.h, GONE_SHADE, 0.0);
            }
            let x = row.x + 32.0;
            if let Some((key, english)) = status {
                shadowed(ui, x, row.y + 7.0, &person.name, WHITE);
                let status = lang.get(key).map_or(english, String::as_str);
                let status = italic(status, WHITE);
                draw_spans(ui, (x, row.y + 19.0), &[status], STATUS_ALPHA, true);
            } else {
                shadowed(ui, x, row.y + 11.0, &person.name, WHITE);
            }
            if person.own {
                continue;
            }
            let hide = Self::hide_button(row);
            let lit = list.contains(cursor) && hide.contains(cursor)
                || self.focus == Some(Spot::Hide(index));
            let sprite = match (person.hidden, lit) {
                (false, false) => Sprite::MuteButton,
                (false, true) => Sprite::MuteButtonHighlighted,
                (true, false) => Sprite::UnmuteButton,
                (true, true) => Sprite::UnmuteButtonHighlighted,
            };
            for (rect, sprite) in [
                (hide, sprite),
                (Self::report_button(row), Sprite::ReportButtonDisabled),
            ] {
                if let Some(src) = textures.sprite(sprite) {
                    ui.sprite(rect.x, rect.y, rect.w, rect.h, src, rgb(WHITE));
                }
            }
        }
        ui.restore_clip(clip);
        let most = self.most_scroll(size);
        if most > 0.0 {
            let track = Self::track(size);
            let thumb = Self::thumb(track, most);
            let top = track.y + (self.scroll / most * (track.h - thumb)).floor();
            ui.rect(track.x, track.y, track.w, track.h, rgb(0), 0.0);
            ui.rect(track.x, top, track.w, thumb, rgb(0x808080), 0.0);
            ui.rect(track.x, top, track.w - 1.0, thumb - 1.0, rgb(0xc0c0c0), 0.0);
        }
    }

    pub fn draw(
        &self,
        ui: &mut Ui,
        cursor: (f32, f32),
        lang: &Lang,
        textures: &ContainerTextures,
        face: &mut dyn FnMut(&mut Ui, &Person, Rect),
    ) {
        let size = ui.size();
        let tr = |key: &str, english: &'static str| {
            lang.get(key).map_or(english, String::as_str).to_owned()
        };
        draw_text_at(
            ui,
            TITLE_Y,
            &tr("gui.socialInteractions.title", "Social Interactions"),
            WHITE,
        );
        let list = Self::list(size);
        shadowed(ui, list.x - 3.0, LABEL_Y, &self.label, WHITE);
        let panel = Rect::new(list.x - 8.0, PANEL_Y, PANEL.0, list.h + 32.0);
        if let Some(src) = textures.sprite(Sprite::SocialPanel) {
            draw_panel(ui, src, panel);
        }
        let hint = tr("gui.socialInteractions.search_hint", "Search...");
        self.draw_search(ui, textures, &hint);
        self.draw_rows(ui, cursor, lang, textures, face);
        for (spot, rect) in self.spots(size) {
            let lit = rect.contains(cursor) || self.focus == Some(spot);
            let (key, english) = match spot {
                Spot::Tab(Tab::All) => ("gui.socialInteractions.tab_all", "All"),
                Spot::Tab(Tab::Hidden) => ("gui.socialInteractions.tab_hidden", "Hidden"),
                Spot::Tab(Tab::Blocked) => ("gui.socialInteractions.tab_blocked", "Blocked"),
                Spot::Account => (
                    "gui.socialInteractions.blocking_hint",
                    "Manage with Microsoft account",
                ),
                Spot::Done => ("gui.done", "Done"),
                Spot::Search | Spot::Hide(_) => continue,
            };
            let label = tr(key, english);
            draw_button(ui, rect, &label, true, lit, WHITE);
            if spot == Spot::Tab(self.tab) {
                let width = ui.text_width(&label, TEXT_SIZE, Weight::Regular);
                let x = rect.x + (rect.w / 2.0).floor() - (width / 2.0).floor();
                ui.rect(x, rect.y + 15.0, width, 1.0, rgb(WHITE), 0.0);
            }
        }
        self.draw_tooltip(ui, cursor, lang);
        if self.shown.is_empty() {
            let (key, english) = if !self.search.text().is_empty() {
                (
                    "gui.socialInteractions.search_empty",
                    "Couldn't find any players with that name",
                )
            } else if self.tab == Tab::Hidden {
                (
                    "gui.socialInteractions.empty_hidden",
                    "No players hidden in chat",
                )
            } else {
                (
                    "gui.socialInteractions.empty_blocked",
                    "No blocked players in chat",
                )
            };
            draw_text_at(
                ui,
                list.y + (list.h / 2.0).floor() - 8.0,
                &tr(key, english),
                GRAY,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use mako_protocol::v774::entities::clientbound::{
        ACTION_ADD_PLAYER, PlayerInfoEntry, PlayerInfoRemove, PlayerInfoUpdate,
    };

    use super::*;

    /// The window of the recording, in GUI pixels.
    const SIZE: (f32, f32) = (427.0, 240.0);
    const LEFT: MouseButton = MouseButton::Left;

    fn person(uuid: u128, name: &str) -> Person {
        Person {
            uuid,
            name: name.into(),
            properties: Vec::new(),
            own: uuid == 1,
            hidden: false,
            here: true,
        }
    }

    fn screen(names: &[&str]) -> SocialScreen {
        let mut screen = SocialScreen::new(false);
        let people = names.iter().zip(1..).map(|(name, id)| person(id, name));
        screen.set_people(people.collect(), "A server", &Lang::new());
        screen
    }

    fn names(screen: &SocialScreen) -> Vec<&str> {
        let name = |index: &usize| screen.people[*index].name.as_str();
        screen.shown.iter().map(name).collect()
    }

    fn write(screen: &mut SocialScreen, text: &str) {
        for letter in text.chars() {
            let typed = letter.to_string();
            screen.key(KeyCode::KeyA, Some(&typed), Mods::default(), SIZE);
        }
    }

    #[test]
    fn the_own_player_comes_first_and_the_line_counts_everybody() {
        let screen = screen(&["MakoOracle", "Steve", "Alex"]);
        assert_eq!(names(&screen), ["MakoOracle", "Alex", "Steve"]);
        assert_eq!(screen.label, "A server - 3 players");
        assert_eq!(self::screen(&["MakoOracle"]).label, "A server - 1 player");
    }

    /// Run 52355603888: somebody who left stays in the list, whether they said something or not,
    /// and the line over the tabs counts only who is here.
    #[test]
    fn who_left_stays_in_the_list_but_is_not_counted() {
        let mut players = PlayerList::new();
        let mut known = Acquaintances::default();
        let joined = |(uuid, name): (u128, &str)| PlayerInfoEntry {
            uuid,
            name: Some(name.into()),
            ..PlayerInfoEntry::default()
        };
        players.apply_update(&PlayerInfoUpdate {
            actions: ACTION_ADD_PLAYER,
            entries: [(1, "Me"), (2, "Zuri"), (3, "Bruno")].map(joined).into(),
        });
        assert!(known.follow(&players, Some(1)));
        assert!(!known.follow(&players, Some(1)), "nothing changed");
        players.apply_remove(&PlayerInfoRemove { players: vec![3] });
        assert!(known.follow(&players, Some(1)));
        let mut screen = screen(&["Me"]);
        screen.set_people(known.people().cloned().collect(), "A server", &Lang::new());
        assert_eq!(names(&screen), ["Me", "Bruno", "Zuri"]);
        assert_eq!(screen.label, "A server - 2 players");
        let here = screen.people.iter().map(|person| person.here);
        assert_eq!(here.collect::<Vec<_>>(), [true, false, true]);
        known.forget();
        assert_eq!(known.people().count(), 0);
    }

    #[test]
    fn the_search_box_has_the_focus_and_sifts_the_list() {
        let mut screen = screen(&["MakoOracle", "Steve", "Alex"]);
        write(&mut screen, "aLE");
        assert_eq!(names(&screen), ["Alex"]);
        write(&mut screen, "z");
        assert!(names(&screen).is_empty());
    }

    #[test]
    fn a_hidden_player_moves_to_the_second_tab() {
        let mut screen = screen(&["MakoOracle", "Steve", "Alex"]);
        // Recorded: the button of the second row at 273..293 x 134..154, the first row has none.
        assert_eq!(screen.press(LEFT, (283.0, 108.0), SIZE), SocialAction::None);
        let hide = screen.press(LEFT, (283.0, 144.0), SIZE);
        assert_eq!(hide, SocialAction::Hide(3, "Alex".into(), true));
        assert_eq!(screen.press(LEFT, (213.0, 55.0), SIZE), SocialAction::None);
        assert_eq!(names(&screen), ["Alex"]);
        let show = screen.press(LEFT, (283.0, 108.0), SIZE);
        assert_eq!(show, SocialAction::Hide(3, "Alex".into(), false));
        // Recorded: the row stays until the tab is opened again (`social_hide`, `shown_again`).
        assert_eq!(names(&screen), ["Alex"]);
        screen.press(LEFT, (213.0, 55.0), SIZE);
        assert!(names(&screen).is_empty());
    }

    #[test]
    fn the_list_scrolls_only_as_far_as_it_goes() {
        let mut screen = screen(&["MakoOracle", "Steve", "Alex"]);
        let track = SocialScreen::track(SIZE);
        assert_eq!((track.x, track.y, track.h), (331.0, 88.0, 80.0));
        let most = screen.most_scroll(SIZE);
        assert_eq!(SocialScreen::thumb(track, most), 57.0);
        screen.wheel(-100, SIZE);
        assert_eq!(screen.scroll, most);
        screen.wheel(100, SIZE);
        assert_eq!(screen.scroll, 0.0);
        // What the list cuts off can't be clicked: the third row starts at 164, its button at 170.
        assert_eq!(screen.press(LEFT, (283.0, 172.0), SIZE), SocialAction::None);
    }

    #[test]
    fn escape_and_done_close_it() {
        let mut screen = screen(&["MakoOracle"]);
        let escape = screen.key(KeyCode::Escape, None, Mods::default(), SIZE);
        assert_eq!(escape, SocialAction::Close);
        assert_eq!(
            screen.press(LEFT, (213.0, 224.0), SIZE),
            SocialAction::Close
        );
    }
}
