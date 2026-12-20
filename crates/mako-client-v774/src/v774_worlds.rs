// Singleplayer world screen for 1.21.11: pick a saved world, create one
// (name, game mode, world type) or delete one. The game loop starts the
// integrated server for the chosen folder.
//
// Layout follows the vanilla Select World and Create New World screens:
// a centred list, two rows of 150-wide buttons at the bottom.

use std::time::{Duration, Instant};

use mako_integrated_server::GameMode;
use mako_integrated_server::v774::{SavesV774, WorldEntryV774, WorldTypeV774};
use mako_render::{Ui, Weight, rgb, rgba};
use winit::keyboard::KeyCode;

use crate::widgets::Rect;

const TEXT_SIZE: f32 = 8.0;
const ROW_H: f32 = 42.0;
const LIST_W: f32 = 270.0;
const LIST_TOP: f32 = 32.0;
const BUTTON_H: f32 = 20.0;
const HALF_W: f32 = 150.0;
const FULL_W: f32 = 200.0;
const MAX_NAME: usize = 32;
const DOUBLE_CLICK: Duration = Duration::from_millis(400);

const WHITE: u32 = 0xffffff;
const GREY: u32 = 0x808080;
const TEXT: u32 = 0xe0e0e0;
const HOVER: u32 = 0xffffa0;
const DISABLED: u32 = 0xa0a0a0;
const ERROR: u32 = 0xff5555;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WorldAction {
    None,
    Play(String),
    Quit,
}

#[derive(Debug, Clone, PartialEq)]
enum Page {
    List,
    Create {
        name: String,
        mode: GameMode,
        world_type: WorldTypeV774,
    },
    Delete,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Button {
    Play,
    Create,
    Delete,
    Quit,
    Mode,
    Type,
    Confirm,
    Cancel,
}

pub struct WorldScreen {
    saves: SavesV774,
    worlds: Vec<WorldEntryV774>,
    selected: Option<usize>,
    scroll: usize,
    page: Page,
    message: Option<String>,
    last_click: Option<(usize, Instant)>,
    opened: Instant,
    back_to_title: bool,
}

impl WorldScreen {
    pub fn new(saves: SavesV774) -> Self {
        let mut screen = Self {
            saves,
            worlds: Vec::new(),
            selected: None,
            scroll: 0,
            page: Page::List,
            message: None,
            last_click: None,
            opened: Instant::now(),
            back_to_title: false,
        };
        screen.refresh();
        if screen.worlds.is_empty() {
            screen.page = Self::create_page();
        }
        screen
    }

    /// Opened from the title screen: the quit button goes back there.
    pub fn set_back_to_title(&mut self) {
        self.back_to_title = true;
    }

    fn create_page() -> Page {
        Page::Create {
            name: "New World".into(),
            mode: GameMode::Survival,
            world_type: WorldTypeV774::Generated,
        }
    }

    pub fn show_error(&mut self, message: String) {
        self.refresh();
        self.page = Page::List;
        self.message = Some(message);
    }

    fn refresh(&mut self) {
        self.worlds = self.saves.list();
        self.selected = (!self.worlds.is_empty()).then_some(0);
        self.scroll = 0;
    }

    fn selected_folder(&self) -> Option<String> {
        let entry = self.worlds.get(self.selected?)?;
        entry.meta.is_ok().then(|| entry.folder.clone())
    }

    fn visible_rows(height: f32) -> usize {
        (((height - 64.0 - LIST_TOP) / ROW_H).floor().max(1.0)) as usize
    }

    fn row_rect(width: f32, index: usize) -> Rect {
        Rect::new(
            (width / 2.0).floor() - LIST_W / 2.0,
            LIST_TOP + index as f32 * ROW_H,
            LIST_W,
            ROW_H - 4.0,
        )
    }

    fn buttons(&self, (w, h): (f32, f32)) -> Vec<(Button, Rect)> {
        let centre = (w / 2.0).floor();
        let left = |y: f32| Rect::new(centre - 154.0, y, HALF_W, BUTTON_H);
        let right = |y: f32| Rect::new(centre + 4.0, y, HALF_W, BUTTON_H);
        let full = |y: f32| Rect::new(centre - FULL_W / 2.0, y, FULL_W, BUTTON_H);
        match &self.page {
            Page::List => vec![
                (Button::Play, left(h - 52.0)),
                (Button::Create, right(h - 52.0)),
                (Button::Delete, left(h - 28.0)),
                (Button::Quit, right(h - 28.0)),
            ],
            Page::Create { .. } => vec![
                (Button::Mode, full(100.0)),
                (Button::Type, full(124.0)),
                (Button::Confirm, left(h - 28.0)),
                (Button::Cancel, right(h - 28.0)),
            ],
            Page::Delete => vec![
                (Button::Confirm, left(h / 2.0 + 20.0)),
                (Button::Cancel, right(h / 2.0 + 20.0)),
            ],
        }
    }

    fn enabled(&self, button: Button) -> bool {
        match (&self.page, button) {
            (Page::List, Button::Play) => self.selected_folder().is_some(),
            (Page::List, Button::Delete) => self.selected.is_some(),
            (Page::Create { name, .. }, Button::Confirm) => !name.trim().is_empty(),
            _ => true,
        }
    }

    pub fn press(&mut self, cursor: (f32, f32), size: (f32, f32)) -> WorldAction {
        if let Some((button, _)) = self
            .buttons(size)
            .into_iter()
            .find(|(_, rect)| rect.contains(cursor))
        {
            if !self.enabled(button) {
                return WorldAction::None;
            }
            return self.click(button);
        }
        if self.page == Page::List {
            let rows = Self::visible_rows(size.1);
            for row in 0..rows {
                let index = self.scroll + row;
                if index >= self.worlds.len() {
                    break;
                }
                if Self::row_rect(size.0, row).contains(cursor) {
                    let now = Instant::now();
                    let double = self.last_click.is_some_and(|(last, at)| {
                        last == index && now.duration_since(at) <= DOUBLE_CLICK
                    });
                    self.selected = Some(index);
                    self.last_click = Some((index, now));
                    if double && let Some(folder) = self.selected_folder() {
                        return WorldAction::Play(folder);
                    }
                    return WorldAction::None;
                }
            }
        }
        WorldAction::None
    }

    fn click(&mut self, button: Button) -> WorldAction {
        self.message = None;
        match (&mut self.page, button) {
            (Page::List, Button::Play) => self
                .selected_folder()
                .map_or(WorldAction::None, WorldAction::Play),
            (Page::List, Button::Create) => {
                self.page = Self::create_page();
                WorldAction::None
            }
            (Page::List, Button::Delete) => {
                self.page = Page::Delete;
                WorldAction::None
            }
            (Page::List, Button::Quit) => WorldAction::Quit,
            (Page::Create { mode, .. }, Button::Mode) => {
                *mode = match mode {
                    GameMode::Survival => GameMode::Creative,
                    GameMode::Creative => GameMode::Survival,
                };
                WorldAction::None
            }
            (Page::Create { world_type, .. }, Button::Type) => {
                *world_type = match world_type {
                    WorldTypeV774::Generated => WorldTypeV774::Flat,
                    WorldTypeV774::Flat => WorldTypeV774::Generated,
                };
                WorldAction::None
            }
            (Page::Create { .. }, Button::Confirm) => self.create(),
            (Page::Create { .. }, Button::Cancel) | (Page::Delete, Button::Cancel) => {
                self.refresh();
                self.page = Page::List;
                WorldAction::None
            }
            (Page::Delete, Button::Confirm) => {
                if let Some(entry) = self.selected.and_then(|i| self.worlds.get(i))
                    && let Err(error) = self.saves.delete(&entry.folder)
                {
                    self.message = Some(format!("Cannot delete the world: {error}"));
                }
                self.refresh();
                self.page = Page::List;
                WorldAction::None
            }
            _ => WorldAction::None,
        }
    }

    fn create(&mut self) -> WorldAction {
        let Page::Create {
            name,
            mode,
            world_type,
        } = &self.page
        else {
            return WorldAction::None;
        };
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos() as i64);
        match self.saves.create(
            name.trim(),
            seed,
            *mode,
            *world_type,
            mako_integrated_server::now_ms(),
        ) {
            Ok((folder, _)) => WorldAction::Play(folder),
            Err(error) => {
                self.message = Some(format!("Cannot create the world: {error}"));
                WorldAction::None
            }
        }
    }

    /// Keyboard on the world screen; `text` is what the key typed.
    pub fn key(&mut self, code: KeyCode, text: Option<&str>) -> WorldAction {
        match &mut self.page {
            Page::Create { name, .. } => match code {
                KeyCode::Backspace => {
                    name.pop();
                }
                KeyCode::Enter | KeyCode::NumpadEnter if !name.trim().is_empty() => {
                    return self.create();
                }
                KeyCode::Escape => return self.click(Button::Cancel),
                _ => {
                    for c in text.unwrap_or("").chars() {
                        if !c.is_control() && name.chars().count() < MAX_NAME {
                            name.push(c);
                        }
                    }
                }
            },
            Page::Delete if code == KeyCode::Escape => return self.click(Button::Cancel),
            Page::List => match code {
                KeyCode::ArrowUp => {
                    self.selected = self.selected.map(|i| i.saturating_sub(1));
                }
                KeyCode::ArrowDown if !self.worlds.is_empty() => {
                    self.selected = Some(
                        self.selected
                            .map_or(0, |i| (i + 1).min(self.worlds.len() - 1)),
                    );
                }
                KeyCode::Enter | KeyCode::NumpadEnter => {
                    if let Some(folder) = self.selected_folder() {
                        return WorldAction::Play(folder);
                    }
                }
                _ => {}
            },
            Page::Delete => {}
        }
        WorldAction::None
    }

    pub fn scroll(&mut self, notches: i32, height: f32) {
        let rows = Self::visible_rows(height);
        let max = self.worlds.len().saturating_sub(rows);
        let next = self.scroll as i64 - i64::from(notches);
        self.scroll = next.clamp(0, max as i64) as usize;
    }

    pub fn draw(&self, ui: &mut Ui, cursor: (f32, f32)) {
        let (w, h) = ui.size();
        ui.gradient_rect(
            (0.0, 0.0, w, h),
            (rgba(0x1a2433, 1.0), rgba(0x0b0f16, 1.0)),
            0.0,
        );
        let title = match &self.page {
            Page::List => "Select World",
            Page::Create { .. } => "Create New World",
            Page::Delete => "Delete World",
        };
        centred(ui, w, 14.0, title, rgb(WHITE));
        match &self.page {
            Page::List => self.draw_list(ui, cursor),
            Page::Create { name, .. } => {
                let field = Rect::new((w / 2.0).floor() - FULL_W / 2.0, 60.0, FULL_W, BUTTON_H);
                ui.text(
                    field.x,
                    field.y - 12.0,
                    "World Name",
                    TEXT_SIZE,
                    Weight::Regular,
                    rgb(DISABLED),
                );
                ui.stroke(
                    field.x - 1.0,
                    field.y - 1.0,
                    field.w + 2.0,
                    field.h + 2.0,
                    rgba(0xa0a0a0, 1.0),
                    0.0,
                    1.0,
                );
                ui.rect(field.x, field.y, field.w, field.h, rgba(0, 1.0), 0.0);
                let caret = if (self.opened.elapsed().as_millis() / 500).is_multiple_of(2) {
                    "_"
                } else {
                    ""
                };
                let shown = format!("{name}{caret}");
                let y = field.y + ((field.h - ui.line_height(TEXT_SIZE)) / 2.0).floor();
                ui.text(
                    field.x + 4.0,
                    y,
                    &shown,
                    TEXT_SIZE,
                    Weight::Regular,
                    rgb(TEXT),
                );
            }
            Page::Delete => {
                let name = self
                    .selected
                    .and_then(|i| self.worlds.get(i))
                    .map_or_else(String::new, display_name);
                centred(
                    ui,
                    w,
                    h / 2.0 - 30.0,
                    "Are you sure you want to delete this world?",
                    rgb(WHITE),
                );
                centred(
                    ui,
                    w,
                    h / 2.0 - 16.0,
                    &format!("'{name}' will be lost forever!"),
                    rgb(DISABLED),
                );
            }
        }
        for (button, rect) in self.buttons((w, h)) {
            let enabled = self.enabled(button);
            let hover = enabled && rect.contains(cursor);
            let label = self.label(button);
            draw_button(ui, rect, &label, enabled, hover);
        }
        if let Some(message) = &self.message {
            centred(ui, w, h - 66.0, message, rgb(ERROR));
        }
    }

    fn draw_list(&self, ui: &mut Ui, cursor: (f32, f32)) {
        let (w, h) = ui.size();
        if self.worlds.is_empty() {
            centred(
                ui,
                w,
                h / 2.0 - 20.0,
                "No worlds yet. Create one!",
                rgb(DISABLED),
            );
            return;
        }
        for row in 0..Self::visible_rows(h) {
            let index = self.scroll + row;
            let Some(entry) = self.worlds.get(index) else {
                break;
            };
            let rect = Self::row_rect(w, row);
            if self.selected == Some(index) {
                ui.stroke(
                    rect.x - 1.0,
                    rect.y - 1.0,
                    rect.w + 2.0,
                    rect.h + 2.0,
                    rgba(0xa0a0a0, 1.0),
                    0.0,
                    1.0,
                );
                ui.rect(rect.x, rect.y, rect.w, rect.h, rgba(0, 0.8), 0.0);
            } else if rect.contains(cursor) {
                ui.rect(rect.x, rect.y, rect.w, rect.h, rgba(0xffffff, 0.08), 0.0);
            }
            let x = rect.x + 4.0;
            ui.text(
                x,
                rect.y + 2.0,
                &display_name(entry),
                TEXT_SIZE,
                Weight::Regular,
                rgb(WHITE),
            );
            let (detail, color) = match &entry.meta {
                Ok(meta) => (
                    format!(
                        "{}, {}",
                        match meta.game_mode {
                            GameMode::Survival => "Survival Mode",
                            GameMode::Creative => "Creative Mode",
                        },
                        match meta.world_type {
                            WorldTypeV774::Generated => "Default",
                            WorldTypeV774::Flat => "Superflat",
                        }
                    ),
                    GREY,
                ),
                Err(error) => (format!("Cannot read this world: {error}"), ERROR),
            };
            ui.text(
                x,
                rect.y + 2.0 + ui.line_height(TEXT_SIZE),
                &entry.folder,
                TEXT_SIZE,
                Weight::Regular,
                rgb(GREY),
            );
            ui.text(
                x,
                rect.y + 2.0 + 2.0 * ui.line_height(TEXT_SIZE),
                &detail,
                TEXT_SIZE,
                Weight::Regular,
                rgb(color),
            );
        }
    }

    fn label(&self, button: Button) -> String {
        match (&self.page, button) {
            (_, Button::Play) => "Play Selected World".into(),
            (_, Button::Create) => "Create New World".into(),
            (_, Button::Delete) => "Delete".into(),
            (_, Button::Quit) if self.back_to_title => "Back".into(),
            (_, Button::Quit) => "Quit to Launcher".into(),
            (Page::Create { mode, .. }, Button::Mode) => format!(
                "Game Mode: {}",
                match mode {
                    GameMode::Survival => "Survival",
                    GameMode::Creative => "Creative",
                }
            ),
            (Page::Create { world_type, .. }, Button::Type) => format!(
                "World Type: {}",
                match world_type {
                    WorldTypeV774::Generated => "Default",
                    WorldTypeV774::Flat => "Superflat",
                }
            ),
            (Page::Delete, Button::Confirm) => "Delete".into(),
            (_, Button::Confirm) => "Create New World".into(),
            (_, Button::Cancel) => "Cancel".into(),
            _ => String::new(),
        }
    }
}

fn display_name(entry: &WorldEntryV774) -> String {
    entry
        .meta
        .as_ref()
        .map_or_else(|_| entry.folder.clone(), |meta| meta.name.clone())
}

fn centred(ui: &mut Ui, width: f32, y: f32, text: &str, color: mako_render::Color) {
    let w = ui.text_width(text, TEXT_SIZE, Weight::Regular);
    ui.text(
        (width / 2.0 - w / 2.0).floor(),
        y,
        text,
        TEXT_SIZE,
        Weight::Regular,
        color,
    );
}

fn draw_button(ui: &mut Ui, rect: Rect, label: &str, enabled: bool, hover: bool) {
    ui.stroke(
        rect.x - 1.0,
        rect.y - 1.0,
        rect.w + 2.0,
        rect.h + 2.0,
        rgba(0, 0.5),
        0.0,
        1.0,
    );
    let fill = match (enabled, hover) {
        (false, _) => rgba(0x2a2a2a, 0.6),
        (true, false) => rgba(0x3a3a3a, 0.8),
        (true, true) => rgba(0x4a4a4a, 0.9),
    };
    ui.rect(rect.x, rect.y, rect.w, rect.h, fill, 0.0);
    let width = ui.text_width(label, TEXT_SIZE, Weight::Regular);
    let x = rect.x + ((rect.w - width) / 2.0).floor();
    let y = rect.y + ((rect.h - ui.line_height(TEXT_SIZE)) / 2.0).floor();
    let color = match (enabled, hover) {
        (false, _) => DISABLED,
        (true, true) => HOVER,
        (true, false) => TEXT,
    };
    ui.text(x, y, label, TEXT_SIZE, Weight::Regular, rgb(color));
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: (f32, f32) = (427.0, 240.0);

    fn screen(dir: &std::path::Path) -> WorldScreen {
        WorldScreen::new(SavesV774::new(Some(dir.join("saves-1.21.11"))))
    }

    fn centre_of(screen: &WorldScreen, button: Button) -> (f32, f32) {
        let (_, rect) = screen
            .buttons(SIZE)
            .into_iter()
            .find(|(b, _)| *b == button)
            .unwrap();
        (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0)
    }

    #[test]
    fn no_worlds_opens_create_and_creating_plays_a_survival_default_world() {
        let dir = tempfile::tempdir().unwrap();
        let mut screen = screen(dir.path());
        assert!(matches!(screen.page, Page::Create { .. }));
        let action = screen.press(centre_of(&screen, Button::Confirm), SIZE);
        let WorldAction::Play(folder) = action else {
            panic!("expected Play, got {action:?}");
        };
        let saves = SavesV774::new(Some(dir.path().join("saves-1.21.11")));
        let worlds = saves.list();
        assert_eq!(worlds.len(), 1);
        assert_eq!(worlds[0].folder, folder);
        let meta = worlds[0].meta.as_ref().unwrap();
        assert_eq!(meta.name, "New World");
        assert_eq!(meta.game_mode, GameMode::Survival);
        assert_eq!(meta.world_type, WorldTypeV774::Generated);
    }

    #[test]
    fn typing_names_the_world_and_toggles_change_mode_and_type() {
        let dir = tempfile::tempdir().unwrap();
        let mut screen = screen(dir.path());
        for _ in 0.."New World".len() {
            screen.key(KeyCode::Backspace, None);
        }
        screen.key(KeyCode::KeyA, Some("Base"));
        screen.press(centre_of(&screen, Button::Mode), SIZE);
        screen.press(centre_of(&screen, Button::Type), SIZE);
        let action = screen.key(KeyCode::Enter, None);
        assert!(matches!(action, WorldAction::Play(_)));
        let worlds = SavesV774::new(Some(dir.path().join("saves-1.21.11"))).list();
        let meta = worlds[0].meta.as_ref().unwrap();
        assert_eq!(meta.name, "Base");
        assert_eq!(meta.game_mode, GameMode::Creative);
        assert_eq!(meta.world_type, WorldTypeV774::Flat);
    }

    #[test]
    fn the_list_plays_and_deletes_the_selected_world() {
        let dir = tempfile::tempdir().unwrap();
        let saves = SavesV774::new(Some(dir.path().join("saves-1.21.11")));
        let (folder, _) = saves
            .create("Old", 1, GameMode::Creative, WorldTypeV774::Flat, 1)
            .unwrap();
        let mut screen = screen(dir.path());
        assert_eq!(screen.page, Page::List);
        assert_eq!(
            screen.press(centre_of(&screen, Button::Play), SIZE),
            WorldAction::Play(folder)
        );
        screen.press(centre_of(&screen, Button::Delete), SIZE);
        assert_eq!(screen.page, Page::Delete);
        screen.press(centre_of(&screen, Button::Confirm), SIZE);
        assert!(saves.list().is_empty());
        assert_eq!(screen.page, Page::List);
        assert_eq!(
            screen.press(centre_of(&screen, Button::Quit), SIZE),
            WorldAction::Quit
        );
    }

    #[test]
    fn an_empty_name_cannot_be_created() {
        let dir = tempfile::tempdir().unwrap();
        let mut screen = screen(dir.path());
        for _ in 0..20 {
            screen.key(KeyCode::Backspace, None);
        }
        assert_eq!(
            screen.press(centre_of(&screen, Button::Confirm), SIZE),
            WorldAction::None
        );
        assert_eq!(screen.key(KeyCode::Enter, None), WorldAction::None);
    }
}
