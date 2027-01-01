// Singleplayer world screen for 1.21.11: pick a saved world, create one
// (name, game mode, world type) or delete one. The game loop starts the
// integrated server for the chosen folder.
//
// The list and the delete confirmation follow real 1.21.11 frames (oracle run
// 50950549213, scenarios `1.21.11-worlds`).

use std::path::PathBuf;
use std::time::{Duration, Instant};

use mako_integrated_server::v774::{SavesV774, WorldEntryV774, WorldMetaV774, WorldTypeV774};
use mako_integrated_server::{GameMode, LastSave, UnsavedWorld, told, unsaved_worlds};
use mako_render::{Ui, Weight, rgb, rgba};
use winit::keyboard::KeyCode;

use crate::v774_chat::{FlatSpan, MARK_ITALIC, wrap_spans};
use crate::v774_containers::{ContainerTextures, Sprite};
use crate::v774_edit::{Field, Mods};
use crate::v774_focus::{Way, step};
use crate::v774_frames::{self, Behind};
use crate::v774_option_tips;
use crate::v774_options::Lang;
use crate::v774_options::{draw_button, shadowed};
use crate::v774_server_hud::draw_span;
use crate::v774_toasts::{ToastSounds, Toasts};
use crate::widgets::Rect;

const TEXT_SIZE: f32 = 8.0;
const LINE_H: f32 = 9.0;
/// The most lines of a message over the list.
const MESSAGE_LINES: usize = 6;
const GAME_VERSION: &str = "1.21.11";
/// The list lies between this height and 60 above the bottom of the screen.
const LIST_TOP: f32 = 49.0;
const LIST_FOOT: f32 = 60.0;
const ENTRY_W: f32 = 270.0;
const ENTRY_H: f32 = 36.0;
const ICON: f32 = 32.0;
const TEXT_X: f32 = 37.0;
const NARROW_SPACE: f32 = 5.0;
const BUTTON_H: f32 = 20.0;
const HALF_W: f32 = 150.0;
const SMALL_W: f32 = 71.0;
const FULL_W: f32 = 200.0;
/// Save and Cancel on the edit screen.
const EDIT_W: f32 = 98.0;
/// What a name, a seed or a search holds at most; the real client cuts a longer paste there, too.
const MAX_TEXT: usize = 32;
const DOUBLE_CLICK: Duration = Duration::from_millis(400);

const WHITE: u32 = 0xffffff;
const GREY: u32 = 0x808080;
const HINT: u32 = 0xa8a8a8;
const TEXT: u32 = 0xe0e0e0;
const DISABLED: u32 = 0xa0a0a0;
const ERROR: u32 = 0xff5555;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WorldAction {
    None,
    Play(String),
    /// Show a world's folder in the system's file manager.
    OpenFolder(PathBuf),
    /// Pack the world in this folder into a zip.
    Backup(PathBuf),
    Quit,
}

/// The create screen's three tabs (real frames of oracle run 50960239749).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tab {
    Game,
    World,
    More,
}

const TABS: [(Tab, &str, &str); 3] = [
    (Tab::Game, "createWorld.tab.game.title", "Game"),
    (Tab::World, "createWorld.tab.world.title", "World"),
    (Tab::More, "createWorld.tab.more.title", "More"),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    Survival,
    Hardcore,
    Creative,
}

/// The real list of world types; only the first two can be made here.
const WORLD_TYPES: [(&str, &str, Option<WorldTypeV774>); 5] = [
    (
        "generator.minecraft.normal",
        "Default",
        Some(WorldTypeV774::Generated),
    ),
    (
        "generator.minecraft.flat",
        "Superflat",
        Some(WorldTypeV774::Flat),
    ),
    ("generator.minecraft.large_biomes", "Large Biomes", None),
    ("generator.minecraft.amplified", "AMPLIFIED", None),
    (
        "generator.minecraft.single_biome_surface",
        "Single Biome",
        None,
    ),
];

const DIFFICULTIES: [&str; 4] = ["peaceful", "easy", "normal", "hard"];
/// "Hardcore Mode" in the list (`w1_list`, run 52142243787).
const HARDCORE: u32 = 0xff0000;
const UNSUPPORTED: &str = "Not supported by this client yet";

#[derive(Debug, Clone, PartialEq)]
struct Draft {
    tab: Tab,
    name: Field,
    seed: Field,
    mode: Mode,
    difficulty: u8,
    /// Whether commands are allowed, once the player has chosen.
    commands: Option<bool>,
    world_type: usize,
}

#[derive(Debug, Clone, PartialEq)]
enum Page {
    List,
    Create(Draft),
    /// The text in the name field.
    Edit(Field),
    Delete,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Button {
    Play,
    Create,
    Edit,
    Delete,
    Recreate,
    Quit,
    Mode,
    Difficulty,
    Commands,
    Type,
    Customize,
    Structures,
    BonusChest,
    GameRules,
    Experiments,
    DataPacks,
    ResetIcon,
    Folder,
    Backup,
    BackupsFolder,
    Optimize,
    Save,
    Confirm,
    Cancel,
}

/// What can have the keyboard.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Spot {
    /// The text box of the page.
    Box,
    /// The worlds in the list, which are one stop.
    List,
    /// The tabs of the create screen, which are one stop.
    Tabs,
    Button(Button),
}

pub struct WorldScreen {
    saves: SavesV774,
    worlds: Vec<WorldEntryV774>,
    /// Each world's date as the list shows it.
    dates: Vec<String>,
    /// The world picked in the list, as an index into `worlds`.
    selected: Option<usize>,
    scroll: f32,
    search: Field,
    /// The mouse was pressed in a text box and selects its letters.
    text_held: bool,
    /// How far below the top of the scroll bar's thumb the mouse holds it.
    bar_held: Option<f32>,
    focus: Option<Spot>,
    /// What opened the page, which has the keyboard again when the list is back.
    opener: Option<Spot>,
    /// The last input was a key, so what it is on explains itself (`b1_game-01` to `-03`).
    by_key: bool,
    /// A key pressed a button, or a tab was turned to.
    clicked: bool,
    /// The slot of the picture of a world without one of its own in the icon sheet.
    icon_slot: Option<u16>,
    page: Page,
    message: Option<String>,
    /// The worlds of this list whose last save failed, until the player has seen how it ended.
    unsaved: Vec<UnsavedWorld>,
    /// The folder of the one the player wanted something from.
    wanted: Option<PathBuf>,
    last_click: Option<(usize, Instant)>,
    opened: Instant,
}

impl WorldScreen {
    pub fn new(saves: SavesV774) -> Self {
        let mut screen = Self {
            saves,
            worlds: Vec::new(),
            dates: Vec::new(),
            selected: None,
            scroll: 0.0,
            search: text_box(""),
            text_held: false,
            bar_held: None,
            focus: Some(Spot::Box),
            opener: None,
            by_key: false,
            clicked: false,
            icon_slot: None,
            page: Page::List,
            message: None,
            unsaved: Vec::new(),
            wanted: None,
            last_click: None,
            opened: Instant::now(),
        };
        screen.refresh();
        if screen.worlds.is_empty() {
            screen.open(Self::create_page());
        }
        screen.follow_saves();
        screen
    }

    /// Looks how the last saves of closed worlds go. Only in the list: what the player types on
    /// another page is not disturbed.
    pub fn follow_saves(&mut self) {
        if self.page != Page::List {
            return;
        }
        let mut worlds = unsaved_worlds();
        worlds.retain(|world| {
            let folder = world.dir.file_name().and_then(|name| name.to_str());
            folder.is_some_and(|folder| self.saves.dir(folder).is_ok_and(|dir| dir == world.dir))
        });
        if worlds == self.unsaved {
            return;
        }
        let saved = worlds.iter().any(|world| world.state == LastSave::Saved);
        self.unsaved = worlds;
        // The world has another date now.
        if saved && self.selected.is_none() && self.search.text().is_empty() {
            self.read_worlds();
        }
    }

    /// Back to the list, which asks whether to quit without a world that is not saved.
    pub fn show_list(&mut self) {
        if self.page != Page::List {
            self.refresh();
            self.page = Page::List;
        }
        self.follow_saves();
    }

    /// Lets go of what the player has seen: worlds that are saved by now or never will be.
    fn saw_saves(&mut self) {
        self.unsaved.retain(|world| {
            if world.state != LastSave::Trying {
                told(world);
            }
            world.state == LastSave::Trying
        });
    }

    /// The picked world is not saved yet, so nothing may happen to it. The list says why.
    fn is_held(&mut self) -> bool {
        let entry = self.selected.and_then(|index| self.worlds.get(index));
        let dir = entry.and_then(|entry| self.saves.dir(&entry.folder).ok());
        let holds = |world: &UnsavedWorld| {
            world.state == LastSave::Trying && Some(&world.dir) == dir.as_ref()
        };
        let held = unsaved_worlds().iter().any(holds);
        self.wanted = dir.filter(|_| held);
        held
    }

    fn play(&mut self) -> WorldAction {
        match self.selected_folder() {
            Some(folder) if !self.is_held() => {
                self.saw_saves();
                WorldAction::Play(folder)
            }
            _ => WorldAction::None,
        }
    }

    fn create_page() -> Page {
        Page::Create(Draft {
            tab: Tab::Game,
            name: text_box("New World"),
            seed: text_box(""),
            mode: Mode::Survival,
            difficulty: 2,
            commands: None,
            world_type: 0,
        })
    }

    pub fn show_error(&mut self, message: String) {
        self.refresh();
        self.page = Page::List;
        self.message = Some(message);
    }

    #[cfg(test)]
    pub fn message(&self) -> Option<String> {
        let mut unsaved = self.unsaved.iter().map(UnsavedWorld::notice);
        unsaved.next().or_else(|| self.message.clone())
    }

    /// What the list shows over its buttons. The notice about the world the player wanted comes
    /// first, and each is shown whole or, without room, later. A server's reason can be too long.
    fn message_lines(&self, ui: &mut Ui) -> Vec<String> {
        let room = ui.size().0 - 20.0;
        let mut lines = Vec::new();
        let wanted = |world: &&UnsavedWorld| Some(&world.dir) == self.wanted.as_ref();
        let first = self.unsaved.iter().filter(wanted);
        let others = self.unsaved.iter().filter(|world| !wanted(world));
        for world in first.chain(others) {
            let notice = crate::v774_pack_screen::wrap_text(ui, &world.notice(), room);
            if lines.is_empty() || lines.len() + notice.len() <= MESSAGE_LINES {
                lines.extend(notice);
            }
        }
        if let Some(message) = &self.message {
            lines.extend(crate::v774_pack_screen::wrap_text(ui, message, room));
        }
        lines.truncate(MESSAGE_LINES);
        lines
    }

    /// What the text box of the page holds and where its cursor is.
    #[cfg(test)]
    fn typed(&self) -> Option<(String, usize)> {
        let field = match &self.page {
            Page::List => &self.search,
            Page::Edit(name) => name,
            Page::Create(draft) => match draft.tab {
                Tab::Game => &draft.name,
                Tab::World => &draft.seed,
                Tab::More => return None,
            },
            Page::Delete => return None,
        };
        Some((field.text().to_owned(), field.cursor()))
    }

    /// What the keyboard is on.
    #[cfg(test)]
    fn focused(&self) -> String {
        match self.focus {
            Some(Spot::Box) => "box".to_owned(),
            // The real list has it only together with a world.
            Some(Spot::List) if self.selected.is_none() => "none".to_owned(),
            Some(Spot::List) => "list".to_owned(),
            Some(Spot::Tabs) => "tabs".to_owned(),
            Some(Spot::Button(button)) => format!("{button:?}"),
            None => "none".to_owned(),
        }
    }

    fn refresh(&mut self) {
        self.read_worlds();
        self.selected = None;
        self.scroll = 0.0;
        self.focus = Some(Spot::Box);
        self.search.clear();
    }

    /// Opens a page. The question before a world is deleted starts with the keyboard nowhere: the
    /// real client puts it on Delete when a key opened the question, where the same key pressed
    /// twice deletes a world.
    fn open(&mut self, page: Page) {
        self.opener = self.focus;
        self.focus = (page != Page::Delete).then_some(Spot::Box);
        self.page = page;
    }

    /// Whether a button was pressed by a key, or a tab turned to, since the last call.
    pub fn take_click(&mut self) -> bool {
        std::mem::take(&mut self.clicked)
    }

    /// The list again as it was left, with the same world picked and the same search.
    fn back_to_list(&mut self) {
        let picked = self.selected.and_then(|index| self.worlds.get(index));
        let picked = picked.map(|entry| entry.folder.clone());
        self.read_worlds();
        let mut shown = self.shown();
        let still = shown.find(|(_, entry)| Some(&entry.folder) == picked.as_ref());
        let still = still.map(|(index, _)| index);
        drop(shown);
        self.selected = still;
        self.page = Page::List;
        self.focus = self.opener;
    }

    fn read_worlds(&mut self) {
        self.worlds = self.saves.list();
        self.dates = self
            .worlds
            .iter()
            .map(|entry| {
                entry
                    .meta
                    .as_ref()
                    .map_or_else(|_| String::new(), |meta| date(meta.last_played))
            })
            .collect();
    }

    /// Gives the default world picture its slot in the icon sheet, once. `resolve` takes the name
    /// and the file of a picture.
    pub fn resolve_icons(&mut self, resolve: &mut dyn FnMut(&str, &str) -> Option<u16>) {
        let file = "assets/minecraft/textures/misc/unknown_server.png";
        self.icon_slot = resolve("world:default", file);
    }

    fn selected_folder(&self) -> Option<String> {
        let entry = self.worlds.get(self.selected?)?;
        entry.meta.is_ok().then(|| entry.folder.clone())
    }

    /// The worlds the search box leaves, by name or folder.
    fn shown(&self) -> impl Iterator<Item = (usize, &WorldEntryV774)> + '_ {
        let query = self.search.text().to_lowercase();
        self.worlds.iter().enumerate().filter(move |(_, entry)| {
            query.is_empty()
                || display_name(entry).to_lowercase().contains(&query)
                || entry.folder.to_lowercase().contains(&query)
        })
    }

    fn entry_rect(&self, width: f32, row: usize) -> Rect {
        Rect::new(
            (width / 2.0).floor() - ENTRY_W / 2.0,
            LIST_TOP + 2.0 + row as f32 * ENTRY_H - self.scroll.floor(),
            ENTRY_W,
            ENTRY_H,
        )
    }

    fn max_scroll(&self, height: f32) -> f32 {
        let content = self.shown().count() as f32 * ENTRY_H + 4.0;
        (content - (height - LIST_FOOT - LIST_TOP)).max(0.0)
    }

    fn buttons(&self, (w, h): (f32, f32)) -> Vec<(Button, Rect)> {
        let centre = (w / 2.0).floor();
        let at = |x: f32, y: f32, w: f32| Rect::new(centre + x, y, w, BUTTON_H);
        match &self.page {
            Page::List => vec![
                (Button::Play, at(-154.0, h - 52.0, HALF_W)),
                (Button::Create, at(4.0, h - 52.0, HALF_W)),
                (Button::Edit, at(-154.0, h - 28.0, SMALL_W)),
                (Button::Delete, at(-75.0, h - 28.0, SMALL_W)),
                (Button::Recreate, at(4.0, h - 28.0, SMALL_W)),
                (Button::Quit, at(83.0, h - 28.0, SMALL_W)),
            ],
            Page::Create(draft) => {
                let moved = |x: f32, y: f32, w: f32| at(x, y + create_shift(h), w);
                let row = |b, y| (b, moved(-105.0, y, 210.0));
                let mut buttons = match draft.tab {
                    Tab::Game => vec![
                        row(Button::Mode, 76.0),
                        row(Button::Difficulty, 104.0),
                        row(Button::Commands, 132.0),
                    ],
                    Tab::World => vec![
                        (Button::Type, moved(-155.0, 35.0, HALF_W)),
                        (Button::Customize, moved(5.0, 35.0, HALF_W)),
                        (Button::Structures, moved(111.0, 108.0, 44.0)),
                        (Button::BonusChest, moved(111.0, 132.0, 44.0)),
                    ],
                    Tab::More => vec![
                        row(Button::GameRules, 41.0),
                        row(Button::Experiments, 69.0),
                        row(Button::DataPacks, 97.0),
                    ],
                };
                buttons.push((Button::Confirm, at(-154.0, h - 26.0, HALF_W)));
                buttons.push((Button::Cancel, at(4.0, h - 26.0, HALF_W)));
                buttons
            }
            Page::Edit(_) => {
                let shift = edit_shift(h);
                let row = |b, y| (b, at(-100.0, y + shift, FULL_W));
                vec![
                    row(Button::ResetIcon, 67.0),
                    row(Button::Folder, 92.0),
                    row(Button::Backup, 117.0),
                    row(Button::BackupsFolder, 142.0),
                    row(Button::Optimize, 167.0),
                    (Button::Save, at(-100.0, 217.0 + shift, EDIT_W)),
                    (Button::Cancel, at(2.0, 217.0 + shift, EDIT_W)),
                ]
            }
            Page::Delete => {
                let y = confirm_top(h) + 50.0;
                vec![
                    (Button::Confirm, at(-152.0, y, HALF_W)),
                    (Button::Cancel, at(2.0, y, HALF_W)),
                ]
            }
        }
    }

    fn enabled(&self, button: Button) -> bool {
        match (&self.page, button) {
            (Page::List, Button::Play) => self.selected_folder().is_some(),
            (Page::List, Button::Delete) => self.selected.is_some(),
            (Page::List, Button::Edit | Button::Recreate) => self.selected_folder().is_some(),
            (Page::Edit(name), Button::Save) => !name.text().trim().is_empty(),
            (Page::Edit(_), Button::ResetIcon | Button::Optimize) => false,
            (Page::Create(draft), Button::Confirm) => draft.playable(),
            (Page::Create(draft), Button::Difficulty | Button::Commands) => {
                draft.mode != Mode::Hardcore
            }
            (
                Page::Create(_),
                Button::Customize
                | Button::Structures
                | Button::BonusChest
                | Button::GameRules
                | Button::Experiments
                | Button::DataPacks,
            ) => false,
            _ => true,
        }
    }

    pub fn press(&mut self, cursor: (f32, f32), size: (f32, f32)) -> WorldAction {
        self.by_key = false;
        if let Some((button, _)) = self
            .buttons(size)
            .into_iter()
            .find(|(_, rect)| rect.contains(cursor))
        {
            if !self.enabled(button) {
                return WorldAction::None;
            }
            self.focus = Some(Spot::Button(button));
            return self.click(button);
        }
        if let Page::Create(draft) = &mut self.page
            && let Some(index) = (0..TABS.len()).find(|&i| tab_rect(size.0, i).contains(cursor))
        {
            self.clicked = std::mem::replace(&mut draft.tab, TABS[index].0) != TABS[index].0;
            // The bar takes the keyboard only when nothing had it (`1.21.11-worlds-keys2`, `e1_tabs`).
            self.focus = matches!(self.focus, None | Some(Spot::Tabs)).then_some(Spot::Tabs);
            return WorldAction::None;
        }
        if self
            .text_box(size)
            .is_some_and(|(_, rect)| rect.contains(cursor))
        {
            self.focus = Some(Spot::Box);
        }
        if self.point_at(cursor, size, false) {
            self.text_held = true;
            return WorldAction::None;
        }
        if self.page != Page::List {
            return WorldAction::None;
        }
        if let Some((track, thumb_y, thumb)) = self.bar(size)
            && track.contains(cursor)
        {
            self.bar_held = Some(if (thumb_y..thumb_y + thumb).contains(&cursor.1) {
                cursor.1 - thumb_y
            } else {
                thumb / 2.0
            });
            self.drag(cursor, size);
            return WorldAction::None;
        }
        if cursor.1 < LIST_TOP || cursor.1 >= size.1 - LIST_FOOT {
            return WorldAction::None;
        }
        let hit = self.shown().enumerate().find_map(|(row, (index, _))| {
            let rect = self.entry_rect(size.0, row);
            rect.contains(cursor).then_some((index, rect))
        });
        let Some((index, rect)) = hit else {
            return WorldAction::None;
        };
        let now = Instant::now();
        let double = self
            .last_click
            .is_some_and(|(last, at)| last == index && now.duration_since(at) <= DOUBLE_CLICK);
        self.selected = Some(index);
        self.focus = Some(Spot::List);
        self.last_click = Some((index, now));
        // The arrow drawn over the picture plays at once.
        if double || icon_rect(rect).contains(cursor) {
            return self.play();
        }
        WorldAction::None
    }

    /// The text box of the page and where it is.
    fn text_box(&mut self, size: (f32, f32)) -> Option<(&mut Field, Rect)> {
        match &mut self.page {
            Page::List => Some((&mut self.search, search_rect(size.0))),
            Page::Edit(name) => Some((name, edit_field(size))),
            Page::Create(draft) => match draft.tab {
                Tab::Game => Some((&mut draft.name, name_field(size))),
                Tab::World => Some((&mut draft.seed, seed_field(size))),
                Tab::More => None,
            },
            Page::Delete => None,
        }
    }

    /// The same while it has the keyboard.
    fn box_in_use(&mut self, size: (f32, f32)) -> Option<(&mut Field, Rect)> {
        if self.focus != Some(Spot::Box) {
            return None;
        }
        self.text_box(size)
    }

    /// Puts the cursor of the box with the keyboard under the mouse. With `select` (shift) it
    /// selects up to there. False beside the box.
    pub fn point_at(&mut self, cursor: (f32, f32), size: (f32, f32), select: bool) -> bool {
        match self.box_in_use(size) {
            Some((field, rect)) if rect.contains(cursor) => {
                field.point_at(cursor.0, select);
                true
            }
            _ => false,
        }
    }

    fn click(&mut self, button: Button) -> WorldAction {
        self.message = None;
        self.saw_saves();
        if matches!(button, Button::Edit | Button::Delete | Button::Recreate) && self.is_held() {
            return WorldAction::None;
        }
        match (&mut self.page, button) {
            (Page::List, Button::Play) => self.play(),
            (Page::List, Button::Create) => {
                self.open(Self::create_page());
                WorldAction::None
            }
            (Page::List, Button::Delete) => {
                self.open(Page::Delete);
                WorldAction::None
            }
            (Page::List, Button::Edit) => {
                if let Some(meta) = self.selected_meta() {
                    self.open(Page::Edit(text_box(&meta.name)));
                }
                WorldAction::None
            }
            (Page::List, Button::Recreate) => {
                if let Some(meta) = self.selected_meta() {
                    self.open(Page::Create(Draft::of(meta)));
                }
                WorldAction::None
            }
            (Page::Edit(_), Button::Folder) => self
                .selected_folder()
                .and_then(|folder| self.saves.dir(&folder).ok())
                .map_or(WorldAction::None, WorldAction::OpenFolder),
            (Page::Edit(_), Button::Backup) => {
                let world = self.selected_folder();
                self.back_to_list();
                world
                    .and_then(|folder| self.saves.dir(&folder).ok())
                    .map_or(WorldAction::None, WorldAction::Backup)
            }
            (Page::Edit(_), Button::BackupsFolder) => self
                .selected_folder()
                .and_then(|folder| self.saves.dir(&folder).ok())
                .and_then(|world| Some(crate::v774_world_backup::folder(world.parent()?)))
                .map_or(WorldAction::None, WorldAction::OpenFolder),
            (Page::Edit(_), Button::Save) => {
                self.rename();
                WorldAction::None
            }
            (Page::List, Button::Quit) => WorldAction::Quit,
            (Page::Create(draft), Button::Mode) => {
                draft.mode = match draft.mode {
                    Mode::Survival => Mode::Hardcore,
                    Mode::Hardcore => Mode::Creative,
                    Mode::Creative => Mode::Survival,
                };
                WorldAction::None
            }
            (Page::Create(draft), Button::Difficulty) => {
                draft.difficulty = (draft.difficulty + 1) % DIFFICULTIES.len() as u8;
                WorldAction::None
            }
            (Page::Create(draft), Button::Commands) => {
                draft.commands = Some(!draft.allows_commands());
                WorldAction::None
            }
            (Page::Create(draft), Button::Type) => {
                draft.world_type = (draft.world_type + 1) % WORLD_TYPES.len();
                WorldAction::None
            }
            (Page::Create(_), Button::Confirm) => self.create(),
            (_, Button::Cancel) => {
                self.back_to_list();
                WorldAction::None
            }
            (Page::Delete, Button::Confirm) => {
                if let Some(entry) = self.selected.and_then(|i| self.worlds.get(i))
                    && let Err(error) = self.saves.delete(&entry.folder)
                {
                    self.message = Some(format!("Cannot delete the world: {error}"));
                }
                self.selected = None;
                self.scroll = 0.0;
                self.back_to_list();
                WorldAction::None
            }
            _ => WorldAction::None,
        }
    }

    fn selected_meta(&self) -> Option<&WorldMetaV774> {
        self.worlds.get(self.selected?)?.meta.as_ref().ok()
    }

    fn rename(&mut self) {
        let Page::Edit(name) = &self.page else {
            return;
        };
        let renamed = self.selected_folder().map(|folder| {
            // The real list shows the folder in the place of a blank name. Worlds of ours have none.
            let short: String = folder.chars().take(MAX_TEXT).collect();
            let blank = name.text().trim().is_empty();
            let name = if blank { short.as_str() } else { name.text() };
            self.saves.rename(&folder, name)
        });
        self.back_to_list();
        if let Some(Err(error)) = renamed {
            self.message = Some(format!("Cannot rename the world: {error}"));
        }
    }

    fn create(&mut self) -> WorldAction {
        let Page::Create(draft) = &self.page else {
            return WorldAction::None;
        };
        let Some(world_type) = WORLD_TYPES[draft.world_type].2.filter(|_| draft.playable()) else {
            return WorldAction::None;
        };
        let mode = if draft.mode == Mode::Creative {
            GameMode::Creative
        } else {
            GameMode::Survival
        };
        let (difficulty, hardcore) = (draft.difficulty, draft.mode == Mode::Hardcore);
        let commands = draft.allows_commands();
        let created = self.saves.create(
            draft.name.text().trim(),
            seed_of(draft.seed.text()),
            mode,
            world_type,
            mako_integrated_server::now_ms(),
        );
        match created.and_then(|(folder, _)| {
            let marked = if hardcore {
                self.saves.set_hardcore(&folder)
            } else {
                self.saves
                    .set_difficulty(&folder, difficulty)
                    .and_then(|()| self.saves.set_commands(&folder, commands))
            };
            // A world that is not what was asked for does not stay in the list.
            marked.inspect_err(|_| drop(self.saves.delete(&folder)))?;
            Ok(folder)
        }) {
            Ok(folder) => WorldAction::Play(folder),
            Err(error) => {
                self.message = Some(format!("Cannot create the world: {error}"));
                WorldAction::None
            }
        }
    }

    /// Keyboard on the world screen; `text` is what the key typed.
    pub fn key(
        &mut self,
        code: KeyCode,
        text: Option<&str>,
        mods: Mods,
        size: (f32, f32),
    ) -> WorldAction {
        self.by_key = true;
        let writing = self.focus == Some(Spot::Box);
        if code == KeyCode::Escape {
            return match self.page {
                Page::List => WorldAction::Quit,
                _ => self.click(Button::Cancel),
            };
        }
        if let Some(tab) = self.tab_by_key(code, mods) {
            self.turn_to(tab);
            return WorldAction::None;
        }
        let way = Way::of(code, mods.shift)
            .filter(|way| !writing || !matches!(way, Way::Left | Way::Right));
        if let Some(way) = way {
            self.walk(way, size);
            return WorldAction::None;
        }
        match (code, self.focus) {
            (
                KeyCode::Enter | KeyCode::NumpadEnter | KeyCode::Space,
                Some(Spot::Button(button)),
            ) => {
                if self.enabled(button) {
                    self.clicked = true;
                    return self.click(button);
                }
            }
            (KeyCode::Enter | KeyCode::NumpadEnter, _) => match self.page {
                Page::Create(_) => return self.create(),
                Page::Edit(_) => self.rename(),
                Page::List => return self.play(),
                Page::Delete => {}
            },
            _ => {
                let typed = self
                    .box_in_use(size)
                    .is_some_and(|(field, _)| field.key(code, text, mods));
                if typed && self.page == Page::List {
                    self.searched();
                }
            }
        }
        WorldAction::None
    }

    /// Whether this key acts once each time it is pressed, however long it is held: otherwise the
    /// key that opened a page would also answer it.
    pub fn acts_once(&self, code: KeyCode) -> bool {
        match code {
            KeyCode::Enter | KeyCode::NumpadEnter => true,
            KeyCode::Space => self.focus != Some(Spot::Box),
            _ => false,
        }
    }

    /// Everything the keyboard can go to, in the order of Tab. It may be on a button that went grey,
    /// such as Delete after the world is gone, and leaves from there.
    fn spots(&mut self, size: (f32, f32)) -> Vec<(Spot, Rect)> {
        let text = self.text_box(size).map(|(_, rect)| rect);
        let mut spots: Vec<_> = self
            .buttons(size)
            .into_iter()
            .filter(|(button, _)| {
                self.enabled(*button) || self.focus == Some(Spot::Button(*button))
            })
            .map(|(button, rect)| (Spot::Button(button), rect))
            .collect();
        let creating = match &self.page {
            Page::Create(draft) => Some(draft.tab),
            _ => None,
        };
        if self.page == Page::List && self.shown().next().is_some() {
            let list = Rect::new(0.0, LIST_TOP, size.0, size.1 - LIST_FOOT - LIST_TOP);
            spots.insert(0, (Spot::List, list));
        }
        if let Some(rect) = text {
            // The seed comes after the world's type.
            let before = usize::from(creating == Some(Tab::World));
            spots.insert(before, (Spot::Box, rect));
        }
        if creating.is_some() {
            let (first, end) = (tab_rect(size.0, 0), tab_rect(size.0, TABS.len()));
            let tabs = Rect::new(first.x, first.y, end.x - first.x, first.h);
            spots.insert(0, (Spot::Tabs, tabs));
        }
        spots
    }

    fn walk(&mut self, way: Way, size: (f32, f32)) {
        if self.focus == Some(Spot::List) && !way.is_tab() {
            let by = match way {
                Way::Up => -1,
                Way::Down => 1,
                _ => 0,
            };
            if by != 0 && self.step(by, size.1) {
                return;
            }
            // An arrow that leads out of the list lets go of the world, to the left and right too,
            // where nothing lies (`1.21.11-worlds-list`, `l1_arrows`).
            self.selected = None;
            if by == 0 {
                return;
            }
        }
        let spots = self.spots(size);
        let creating = matches!(self.page, Page::Create(_));
        let next = match (self.focus, way) {
            (Some(Spot::Tabs), Way::Left | Way::Right) => {
                self.turn_by(if way == Way::Left { -1 } else { 1 });
                None
            }
            (Some(Spot::Tabs), Way::Down) => spots.get(1).map(|(spot, _)| *spot),
            // `1.21.11-worlds-keys2`, `e1_tabs-00` to `-04`.
            (None, Way::Up) if creating => {
                let create = Spot::Button(Button::Confirm);
                let shown = spots.iter().any(|(spot, _)| *spot == create);
                shown.then_some(create)
            }
            (None, Way::Down | Way::Left | Way::Right) if creating => Some(Spot::Tabs),
            _ => step(&spots, self.focus, way),
        };
        self.focus = next.or(self.focus);
        if next == Some(Spot::List) {
            self.enter_list(way == Way::Up, size.1);
        }
    }

    /// The keyboard comes to the list: to the world that is picked, or else to the last one from
    /// below and the first one from elsewhere.
    fn enter_list(&mut self, from_below: bool, height: f32) {
        let end = if from_below {
            self.shown().last()
        } else {
            self.shown().next()
        };
        let end = end.map(|(index, _)| index);
        self.pick(self.selected.or(end), height);
    }

    /// The tab that Ctrl with Tab or a number leads to.
    fn tab_by_key(&self, code: KeyCode, mods: Mods) -> Option<Tab> {
        let Page::Create(draft) = &self.page else {
            return None;
        };
        let at = TABS.iter().position(|(tab, ..)| *tab == draft.tab)?;
        let index = match code {
            _ if !mods.ctrl => return None,
            KeyCode::Tab if mods.shift => (at + TABS.len() - 1) % TABS.len(),
            KeyCode::Tab => (at + 1) % TABS.len(),
            KeyCode::Digit1 => 0,
            KeyCode::Digit2 => 1,
            KeyCode::Digit3 => 2,
            _ => return None,
        };
        Some(TABS[index].0)
    }

    /// The arrows on the bar turn to the tab beside the shown one; behind the last is none.
    fn turn_by(&mut self, by: isize) {
        let Page::Create(draft) = &self.page else {
            return;
        };
        let at = TABS.iter().position(|(tab, ..)| *tab == draft.tab);
        let next = at.and_then(|at| at.checked_add_signed(by));
        if let Some((tab, ..)) = next.and_then(|next| TABS.get(next)) {
            self.turn_to(*tab);
        }
    }

    /// The keyboard leaves what goes away with the old tab.
    fn turn_to(&mut self, tab: Tab) {
        let Page::Create(draft) = &mut self.page else {
            return;
        };
        if draft.tab == tab {
            return;
        }
        draft.tab = tab;
        self.clicked = true;
        self.focus = self.focus.filter(|spot| {
            matches!(
                spot,
                Spot::Tabs | Spot::Button(Button::Confirm | Button::Cancel)
            )
        });
    }

    fn searched(&mut self) {
        self.scroll = 0.0;
        if self
            .selected
            .is_some_and(|selected| self.shown().all(|(index, _)| index != selected))
        {
            self.selected = None;
        }
    }

    /// The arrow keys move through the worlds the search leaves. False at the end of the list.
    fn step(&mut self, by: isize, height: f32) -> bool {
        let Some(selected) = self.selected else {
            self.enter_list(by < 0, height);
            return true;
        };
        let shown: Vec<usize> = self.shown().map(|(index, _)| index).collect();
        let at = shown.iter().position(|index| *index == selected);
        let next = at
            .and_then(|at| at.checked_add_signed(by))
            .and_then(|next| shown.get(next).copied());
        self.pick(next, height);
        next.is_some()
    }

    /// Picks the world and scrolls until the whole entry is in the list, going up and going down.
    fn pick(&mut self, index: Option<usize>, height: f32) {
        let Some(row) = self.shown().position(|(shown, _)| Some(shown) == index) else {
            return;
        };
        self.selected = index;
        let top = row as f32 * ENTRY_H;
        let view = height - LIST_FOOT - LIST_TOP;
        self.scroll = self
            .scroll
            .clamp((top + ENTRY_H + 4.0 - view).min(top), top);
    }

    /// Half an entry a notch (measured with 5, 7 and 40 worlds, run 51050914126; the same frames
    /// give the scroll bar thumb: view squared over content, cut to whole pixels, at least 32).
    pub fn scroll(&mut self, notches: f32, height: f32) {
        let next = self.scroll - notches * ENTRY_H / 2.0;
        self.scroll = next.clamp(0.0, self.max_scroll(height));
    }

    /// The scroll bar's track and the top and height of its thumb, when the list scrolls.
    fn bar(&self, (w, h): (f32, f32)) -> Option<(Rect, f32, f32)> {
        let max = self.max_scroll(h);
        if max <= 0.0 {
            return None;
        }
        let track = h - LIST_FOOT - LIST_TOP;
        let thumb = (track * track / (track + max))
            .floor()
            .clamp(32.0, (track - 8.0).max(32.0));
        let y = LIST_TOP + ((track - thumb) * self.scroll / max).floor();
        let x = (w / 2.0).floor() + ENTRY_W / 2.0 + 8.0;
        Some((Rect::new(x, LIST_TOP, 6.0, track), y, thumb))
    }

    /// The pointer moved, perhaps with the button down on the scroll bar or in a text.
    pub fn drag(&mut self, cursor: (f32, f32), size: (f32, f32)) {
        if self.text_held
            && let Some((field, _)) = self.box_in_use(size)
        {
            field.point_at(cursor.0, true);
        }
        if let Some(held) = self.bar_held
            && let Some((track, _, thumb)) = self.bar(size)
        {
            let share = (cursor.1 - held - track.y) / (track.h - thumb).max(1.0);
            self.scroll = share.clamp(0.0, 1.0) * self.max_scroll(size.1);
        }
    }

    pub fn release(&mut self) {
        self.bar_held = None;
        self.text_held = false;
    }

    /// How long the screen has been up, which turns the panorama behind it.
    pub fn seconds(&self) -> f64 {
        self.opened.elapsed().as_secs_f64()
    }

    /// `backdrop` says the renderer draws the panorama or the blurred world underneath.
    fn draw(
        &self,
        ui: &mut Ui,
        cursor: (f32, f32),
        lang: &Lang,
        textures: &ContainerTextures,
        backdrop: bool,
    ) {
        let (w, h) = ui.size();
        if !backdrop {
            ui.gradient_rect(
                (0.0, 0.0, w, h),
                (rgba(0x1a2433, 1.0), rgba(0x0b0f16, 1.0)),
                0.0,
            );
        } else if matches!(self.page, Page::Create(_)) {
            v774_frames::menu_below(ui, Behind::Title, TABS_H);
        } else {
            v774_frames::menu(ui, Behind::Title);
        }
        match &self.page {
            Page::List => {
                centred(
                    ui,
                    w,
                    8.0,
                    tr(lang, "selectWorld.title", "Select World"),
                    WHITE,
                );
                self.draw_list(ui, cursor, lang, textures);
            }
            Page::Create(draft) => self.draw_create(ui, draft, lang, cursor),
            Page::Edit(name) => {
                centred(
                    ui,
                    w,
                    15.0,
                    tr(lang, "selectWorld.edit.title", "Edit World"),
                    WHITE,
                );
                let label = tr(lang, "selectWorld.enterName", "World Name");
                let y = 28.0 + edit_shift(h);
                shadowed(ui, (w / 2.0).floor() - 100.0, y, label, DISABLED);
                draw_field(ui, edit_field((w, h)), name, self.focus == Some(Spot::Box));
            }
            Page::Delete => {
                let top = confirm_top(h);
                let question = tr(
                    lang,
                    "selectWorld.deleteQuestion",
                    "Are you sure you want to delete this world?",
                );
                centred(ui, w, top, question, WHITE);
                let name = self
                    .selected
                    .and_then(|i| self.worlds.get(i))
                    .map_or_else(String::new, display_name);
                let warning = tr(
                    lang,
                    "selectWorld.deleteWarning",
                    "'%s' will be lost forever! (A long time!)",
                )
                .replacen("%s", &name, 1);
                centred(ui, w, top + 17.0, &warning, WHITE);
            }
        }
        for (button, rect) in self.buttons((w, h)) {
            let enabled = self.enabled(button);
            let lit = rect.contains(cursor) || self.focus == Some(Spot::Button(button));
            let label = self.label(button, lang);
            draw_button(ui, rect, &label, enabled, enabled && lit, TEXT);
        }
        if self.message.is_some() || !self.unsaved.is_empty() {
            // The last line stays above the footer.
            let lines = self.message_lines(ui);
            let top = h - LIST_FOOT - 3.0 - LINE_H * lines.len() as f32;
            if lines.len() > 1 || !self.unsaved.is_empty() {
                let height = LINE_H * lines.len() as f32 + 3.0;
                ui.rect(0.0, top - 3.0, w, height, [0.0, 0.0, 0.0, 0.8], 0.0);
            }
            for (row, line) in lines.iter().enumerate() {
                centred(ui, w, top + LINE_H * row as f32, line, ERROR);
            }
        }
        self.draw_tooltip(ui, cursor, lang);
    }

    /// A frame of the world screens with the toasts over them, and what those sound like.
    pub fn draw_frame(
        &self,
        ui: &mut Ui,
        cursor: (f32, f32),
        (lang, textures): (&Lang, &ContainerTextures),
        backdrop: bool,
        (toasts, now, time): (&mut Toasts, Instant, f32),
    ) -> ToastSounds {
        self.draw(ui, cursor, lang, textures, backdrop);
        let sounds = toasts.update(now, time);
        toasts.draw(ui, now, textures);
        sounds
    }

    fn draw_create(&self, ui: &mut Ui, draft: &Draft, lang: &Lang, cursor: (f32, f32)) {
        let (w, h) = ui.size();
        let centre = (w / 2.0).floor();
        let shift = create_shift(h);
        let tabs = (tab_rect(w, 0).x, tab_rect(w, TABS.len()).x);
        v774_frames::tab_bar(ui, Behind::Title, tabs, TABS_H);
        v774_frames::footer_line(ui, Behind::Title, (0.0, h - 35.0, w));
        for (index, (tab, key, fallback)) in TABS.into_iter().enumerate() {
            let rect = tab_rect(w, index);
            let selected = tab == draft.tab;
            let lit = rect.contains(cursor) || selected && self.focus == Some(Spot::Tabs);
            v774_frames::tab(ui, rect, selected, lit);
            let label = tr(lang, key, fallback);
            let width = ui.text_width(label, TEXT_SIZE, Weight::Regular);
            let x = rect.x + (rect.w / 2.0).floor() - (width / 2.0).floor();
            let y = if selected { 8.0 } else { 10.0 };
            shadowed(ui, x, y, label, WHITE);
            if selected {
                ui.rect(x, 22.0, width, 1.0, rgb(WHITE), 0.0);
            }
        }
        let typing = self.focus == Some(Spot::Box);
        match draft.tab {
            Tab::Game => {
                let label = tr(lang, "selectWorld.enterName", "World Name");
                shadowed(ui, centre - 104.0, 35.0 + shift, label, WHITE);
                let field = name_field((w, h));
                draw_field(ui, field, &draft.name, typing);
            }
            Tab::World => {
                let label = tr(
                    lang,
                    "selectWorld.enterSeed",
                    "Seed for the world generator",
                );
                shadowed(ui, centre - 155.0, 63.0 + shift, label, WHITE);
                let field = seed_field((w, h));
                draw_field(ui, field, &draft.seed, typing);
                if draft.seed.text().is_empty() && !typing {
                    let hint = tr(
                        lang,
                        "selectWorld.seedInfo",
                        "Leave blank for a random seed",
                    );
                    shadowed(ui, field.x + 4.0, field.y + 6.0, hint, 0x555555);
                }
                let structures = tr(lang, "selectWorld.mapFeatures", "Generate Structures");
                shadowed(ui, centre - 155.0, 114.0 + shift, structures, WHITE);
                let chest = tr(lang, "selectWorld.bonusItems", "Bonus Chest");
                shadowed(ui, centre - 155.0, 138.0 + shift, chest, WHITE);
            }
            Tab::More => {}
        }
    }

    /// The explanation of the button under the mouse, or else of the one a key went to, as the real
    /// widgets show it.
    fn draw_tooltip(&self, ui: &mut Ui, cursor: (f32, f32), lang: &Lang) {
        let buttons = self.buttons(ui.size());
        let under = buttons.iter().find(|(_, rect)| rect.contains(cursor));
        if let Some((button, rect)) = under {
            if let Some(text) = self.explanation(*button, lang) {
                draw_hover_text(ui, cursor, *rect, text);
            }
            return;
        }
        let focused = |button| self.by_key && self.focus == Some(Spot::Button(button));
        if let Some((button, rect)) = buttons.iter().find(|(button, _)| focused(*button))
            && let Some(text) = self.explanation(*button, lang)
        {
            v774_option_tips::draw_focused(ui, text, *rect);
        }
    }

    fn explanation<'a>(&self, button: Button, lang: &'a Lang) -> Option<&'a str> {
        let Page::Create(draft) = &self.page else {
            let missing = matches!(self.page, Page::Edit(_)) && button != Button::Save;
            return (missing && !self.enabled(button)).then_some(UNSUPPORTED);
        };
        let key = match button {
            Button::Difficulty => format!(
                "options.difficulty.{}.info",
                DIFFICULTIES[usize::from(draft.shown_difficulty())]
            ),
            Button::Mode => format!("selectWorld.gameMode.{}.info", draft.mode.key()),
            Button::Commands => "selectWorld.allowCommands.info".into(),
            _ => String::new(),
        };
        let unavailable = !self.enabled(button) && button != Button::Difficulty;
        if unavailable {
            return Some(UNSUPPORTED);
        }
        lang.get(&key).map(String::as_str)
    }

    fn draw_list(
        &self,
        ui: &mut Ui,
        cursor: (f32, f32),
        lang: &Lang,
        textures: &ContainerTextures,
    ) {
        let (w, h) = ui.size();
        let foot = h - LIST_FOOT;
        let searching = self.focus == Some(Spot::Box);
        draw_field(ui, search_rect(w), &self.search, searching);
        if self.search.text().is_empty() && !searching {
            let hint = tr(lang, "gui.selectWorld.search", "Search...");
            draw_hint(ui, search_rect(w), hint);
        }
        let list = Rect::new(0.0, LIST_TOP, w, foot - LIST_TOP);
        v774_frames::list(ui, Behind::Title, list, self.scroll);
        v774_frames::header_line(ui, Behind::Title, (0.0, LIST_TOP, w));
        v774_frames::footer_line(ui, Behind::Title, (0.0, foot, w));
        ui.set_clip(Some((0.0, LIST_TOP, w, foot - LIST_TOP)));
        let in_list = cursor.1 >= LIST_TOP && cursor.1 < foot;
        for (row, (index, entry)) in self.shown().enumerate() {
            let rect = self.entry_rect(w, row);
            if rect.y + rect.h < LIST_TOP || rect.y > foot {
                continue;
            }
            if self.selected == Some(index) {
                let edge = if self.focus == Some(Spot::List) {
                    WHITE
                } else {
                    GREY
                };
                ui.rect(rect.x, rect.y, rect.w, rect.h, rgb(edge), 0.0);
                ui.rect(
                    rect.x + 1.0,
                    rect.y + 1.0,
                    rect.w - 2.0,
                    rect.h - 2.0,
                    rgb(0),
                    0.0,
                );
            }
            let icon = icon_rect(rect);
            match self.icon_slot {
                Some(slot) => ui.icon(icon.x, icon.y, icon.w, icon.h, slot, rgb(WHITE)),
                None => ui.rect(icon.x, icon.y, icon.w, icon.h, rgb(0x202020), 0.0),
            }
            if in_list && rect.contains(cursor) {
                ui.rect(
                    icon.x,
                    icon.y,
                    icon.w,
                    icon.h,
                    rgba(0x909090, 160.0 / 255.0),
                    0.0,
                );
                let sprite = if icon.contains(cursor) {
                    Sprite::WorldJoinHighlighted
                } else {
                    Sprite::WorldJoin
                };
                if let Some(src) = textures.sprite(sprite) {
                    ui.sprite(icon.x, icon.y, icon.w, icon.h, src, rgb(WHITE));
                }
            }
            self.draw_entry(ui, lang, index, entry, rect);
        }
        ui.set_clip(None);
        if let Some((track, y, thumb)) = self.bar((w, h)) {
            v774_frames::scroll_bar(ui, track, y, thumb);
        }
    }

    fn draw_entry(
        &self,
        ui: &mut Ui,
        lang: &Lang,
        index: usize,
        entry: &WorldEntryV774,
        rect: Rect,
    ) {
        let x = rect.x + TEXT_X;
        let room = ENTRY_W - TEXT_X - 2.0;
        let name = fit(ui, &display_name(entry), room);
        shadowed(ui, x, rect.y + 3.0, &name, WHITE);
        match &entry.meta {
            Ok(meta) => {
                let played = format!("{} ({})", entry.folder, self.dates[index]);
                let played = fit(ui, &played, room);
                draw_dated(ui, x, rect.y + 14.0, &played);
                let mode = match meta.game_mode {
                    _ if meta.hardcore => tr(lang, "gameMode.hardcore", "Hardcore Mode"),
                    GameMode::Survival => tr(lang, "gameMode.survival", "Survival Mode"),
                    GameMode::Creative => tr(lang, "gameMode.creative", "Creative Mode"),
                };
                let commands = if meta.allows_commands() {
                    format!(", {}", tr(lang, "selectWorld.commands", "Commands"))
                } else {
                    String::new()
                };
                let line = format!(
                    "{mode}{commands}, {} {}",
                    tr(lang, "selectWorld.version", "Version:"),
                    GAME_VERSION,
                );
                let line = fit(ui, &line, room);
                let red = if meta.hardcore && line.starts_with(mode) {
                    mode.len()
                } else {
                    0
                };
                let (red, rest) = line.split_at(red);
                shadowed(ui, x, rect.y + 23.0, red, HARDCORE);
                let after = x + ui.text_width(red, TEXT_SIZE, Weight::Regular);
                shadowed(ui, after, rect.y + 23.0, rest, GREY);
            }
            Err(error) => {
                shadowed(ui, x, rect.y + 14.0, &entry.folder, GREY);
                let line = fit(ui, error, room);
                shadowed(ui, x, rect.y + 23.0, &line, ERROR);
            }
        }
    }

    fn label(&self, button: Button, lang: &Lang) -> String {
        let (key, fallback) = match (&self.page, button) {
            (_, Button::Play) => ("selectWorld.select", "Play Selected World"),
            (_, Button::Create) => ("selectWorld.create", "Create New World"),
            (_, Button::Edit) => ("selectWorld.edit", "Edit"),
            (_, Button::Delete) => ("selectWorld.delete", "Delete"),
            (_, Button::Recreate) => ("selectWorld.recreate", "Re-Create"),
            (_, Button::Quit) => ("gui.back", "Back"),
            (Page::Create(draft), Button::Mode) => {
                let mode = match draft.mode {
                    Mode::Survival => tr(lang, "selectWorld.gameMode.survival", "Survival"),
                    Mode::Hardcore => tr(lang, "selectWorld.gameMode.hardcore", "Hardcore"),
                    Mode::Creative => tr(lang, "selectWorld.gameMode.creative", "Creative"),
                };
                return format!("{}: {mode}", tr(lang, "selectWorld.gameMode", "Game Mode"));
            }
            (Page::Create(draft), Button::Difficulty) => {
                let level = usize::from(draft.shown_difficulty());
                let key = format!("options.difficulty.{}", DIFFICULTIES[level]);
                let fallback = ["Peaceful", "Easy", "Normal", "Hard"][level];
                return format!(
                    "{}: {}",
                    tr(lang, "options.difficulty", "Difficulty"),
                    tr(lang, &key, fallback)
                );
            }
            (Page::Create(draft), Button::Commands) => {
                let state = if draft.allows_commands() {
                    tr(lang, "options.on", "ON")
                } else {
                    tr(lang, "options.off", "OFF")
                };
                let name = tr(lang, "selectWorld.allowCommands.new", "Allow Commands");
                return format!("{name}: {state}");
            }
            (Page::Create(draft), Button::Type) => {
                let (key, fallback, _) = WORLD_TYPES[draft.world_type];
                return format!(
                    "{}: {}",
                    tr(lang, "selectWorld.mapType", "World Type"),
                    tr(lang, key, fallback)
                );
            }
            (_, Button::Customize) => ("selectWorld.customizeType", "Customize"),
            (_, Button::Structures | Button::BonusChest) => ("options.off", "OFF"),
            (_, Button::GameRules) => ("selectWorld.gameRules", "Game Rules"),
            (_, Button::Experiments) => ("selectWorld.experiments", "Experiments"),
            (_, Button::DataPacks) => ("selectWorld.dataPacks", "Data Packs"),
            (_, Button::ResetIcon) => ("selectWorld.edit.resetIcon", "Reset Icon"),
            (_, Button::Folder) => ("selectWorld.edit.openFolder", "Open World Folder"),
            (_, Button::Backup) => ("selectWorld.edit.backup", "Make Backup"),
            (_, Button::BackupsFolder) => ("selectWorld.edit.backupFolder", "Open Backups Folder"),
            (_, Button::Optimize) => ("selectWorld.edit.optimize", "Optimize World"),
            (_, Button::Save) => ("selectWorld.edit.save", "Save"),
            (Page::Delete, Button::Confirm) => ("selectWorld.deleteButton", "Delete"),
            (_, Button::Confirm) => ("selectWorld.create", "Create New World"),
            (_, Button::Cancel) => ("gui.cancel", "Cancel"),
            _ => ("", ""),
        };
        tr(lang, key, fallback).to_owned()
    }
}

impl Mode {
    fn key(self) -> &'static str {
        match self {
            Self::Survival => "survival",
            Self::Hardcore => "hardcore",
            Self::Creative => "creative",
        }
    }
}

impl Draft {
    /// The create screen filled with a world's own settings (real frames of Re-Create, oracle
    /// run 50995912492: same name, mode, type and seed).
    fn of(meta: &WorldMetaV774) -> Self {
        let mode = match meta.game_mode {
            GameMode::Survival if meta.hardcore => Mode::Hardcore,
            GameMode::Survival => Mode::Survival,
            GameMode::Creative => Mode::Creative,
        };
        let world_type = WORLD_TYPES
            .iter()
            .position(|(_, _, kind)| *kind == Some(meta.world_type))
            .unwrap_or(0);
        Self {
            tab: Tab::Game,
            name: text_box(&meta.name),
            seed: text_box(&meta.seed.to_string()),
            mode,
            difficulty: meta.difficulty.min(3),
            commands: Some(meta.allows_commands()),
            world_type,
        }
    }

    /// Off in Hardcore, on in Creative until the player chooses (`1.21.11-worlds-more`).
    fn allows_commands(&self) -> bool {
        self.mode != Mode::Hardcore && self.commands.unwrap_or(self.mode == Mode::Creative)
    }

    /// Hardcore is always hard.
    fn shown_difficulty(&self) -> u8 {
        if self.mode == Mode::Hardcore {
            3
        } else {
            self.difficulty
        }
    }

    fn playable(&self) -> bool {
        !self.name.text().trim().is_empty() && WORLD_TYPES[self.world_type].2.is_some()
    }
}

/// An empty seed is random, a number is itself and any other text is turned into a number with
/// Java's `String.hashCode` (Minecraft Wiki, "World seed"; it also says spaces around a seed are
/// trimmed), so a seed typed here makes the same world number as in the real game.
fn seed_of(text: &str) -> i64 {
    let text = text.trim();
    if text.is_empty() {
        return std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos() as i64);
    }
    text.parse().unwrap_or_else(|_| {
        i64::from(text.encode_utf16().fold(0i32, |hash, unit| {
            hash.wrapping_mul(31).wrapping_add(i32::from(unit))
        }))
    })
}

fn draw_hover_text(ui: &mut Ui, cursor: (f32, f32), widget: Rect, text: &str) {
    let span = FlatSpan {
        events: None,
        text: text.to_owned(),
        color: WHITE,
        bold: false,
        marks: 0,
        look: None,
    };
    // Real tooltips (runs 50960239749, 50995912492) keep a 170 wide line and never one of 178.
    let lines = wrap_spans(ui, &[span], 170.0);
    let at = (cursor.0, widget.y + widget.h + 16.0);
    crate::v774_chat::draw_tooltip(ui, &lines, at);
}

/// The edit screen's column stays in the middle of a taller window; the title does not move
/// (frames 240 and 480 high, runs 50950549213 and 51051886082).
fn edit_shift(height: f32) -> f32 {
    ((height - 240.0) / 2.0).floor().max(0.0)
}

fn edit_field((width, height): (f32, f32)) -> Rect {
    let y = 42.0 + edit_shift(height);
    Rect::new((width / 2.0).floor() - 100.0, y, FULL_W, BUTTON_H)
}

/// How high the tab bar is.
const TABS_H: f32 = 24.0;

fn tab_rect(width: f32, index: usize) -> Rect {
    // Three 124 wide tabs, centred (measured at 427 and 854 wide); narrower windows share
    // the width, which the real client's window cannot show here.
    let tab = (width / 3.0).floor().min(124.0);
    let left = ((width - 3.0 * tab) / 2.0).ceil();
    Rect::new(left + index as f32 * tab, 0.0, tab, TABS_H)
}

/// How far a taller window moves the create screen's tab contents down: a sixth of the extra
/// height (frames 240 and 480 high, runs 50960239749 and 51050963934).
fn create_shift(height: f32) -> f32 {
    ((height - 240.0) / 6.0).floor().max(0.0)
}

fn name_field((width, height): (f32, f32)) -> Rect {
    let y = 48.0 + create_shift(height);
    Rect::new((width / 2.0).floor() - 104.0, y, 208.0, BUTTON_H)
}

fn seed_field((width, height): (f32, f32)) -> Rect {
    let y = 76.0 + create_shift(height);
    Rect::new((width / 2.0).floor() - 155.0, y, 308.0, BUTTON_H)
}

fn tr<'a>(lang: &'a Lang, key: &str, fallback: &'a str) -> &'a str {
    lang.get(key).map_or(fallback, String::as_str)
}

fn display_name(entry: &WorldEntryV774) -> String {
    entry
        .meta
        .as_ref()
        .map_or_else(|_| entry.folder.clone(), |meta| meta.name.clone())
}

/// A date as the real list writes it in US English: `12/17/25, 7:33 PM` with a narrow space
/// before `PM`, local time.
fn date(ms: i64) -> String {
    jiff::Timestamp::from_millisecond(ms).map_or_else(
        |_| String::new(),
        |at| {
            at.to_zoned(jiff::tz::TimeZone::system())
                .strftime("%-m/%-d/%y, %-I:%M\u{202f}%p")
                .to_string()
        },
    )
}

/// The game's font has no narrow no-break space: the real list draws it 5 pixels wide (real
/// frame `w1_list`).
fn draw_dated(ui: &mut Ui, x: f32, y: f32, line: &str) {
    let Some((time, rest)) = line.split_once('\u{202f}') else {
        shadowed(ui, x, y, line, GREY);
        return;
    };
    shadowed(ui, x, y, time, GREY);
    let width = ui.text_width(time, TEXT_SIZE, Weight::Regular);
    shadowed(ui, x + width + NARROW_SPACE, y, rest, GREY);
}

/// The grey italic word in an empty search box that does not have the keyboard.
pub(crate) fn draw_hint(ui: &mut Ui, rect: Rect, text: &str) {
    let hint = FlatSpan {
        events: None,
        text: text.to_owned(),
        color: HINT,
        bold: false,
        marks: MARK_ITALIC,
        look: None,
    };
    let (x, y) = (rect.x + 4.0, rect.y + 6.0);
    let dark = rgb((HINT >> 2) & 0x3f3f3f);
    draw_span(ui, x + 1.0, y + 1.0, &hint, Weight::Regular, dark);
    draw_span(ui, x, y, &hint, Weight::Regular, rgb(HINT));
}

/// A box with the cursor behind its text.
fn text_box(text: &str) -> Field {
    let mut field = Field::new(MAX_TEXT).with_gap(1.0).with_inverted_selection();
    field.set(text);
    field
}

fn search_rect(width: f32) -> Rect {
    Rect::new((width / 2.0).floor() - 100.0, 21.0, FULL_W, BUTTON_H)
}

fn icon_rect(entry: Rect) -> Rect {
    Rect::new(entry.x + 2.0, entry.y + 2.0, ICON, ICON)
}

/// The confirmation's column is centred: question, 8 px, warning, 24 px, buttons.
fn confirm_top(height: f32) -> f32 {
    ((height - 70.0) / 2.0).floor().max(0.0)
}

fn draw_field(ui: &mut Ui, rect: Rect, field: &Field, focused: bool) {
    v774_frames::field(ui, rect, focused);
    let place = (rect.x + 4.0, rect.y + 6.0, rect.w - 8.0, 11.0);
    field.draw(ui, place, TEXT, 0, focused);
}

/// The text cut to `width` with three dots.
fn fit(ui: &mut Ui, text: &str, width: f32) -> String {
    let measure = |ui: &mut Ui, text: &str| ui.text_width(text, TEXT_SIZE, Weight::Regular);
    if measure(ui, text) <= width {
        return text.to_owned();
    }
    let mut cut = text.to_owned();
    while cut.pop().is_some() {
        let dotted = format!("{cut}...");
        if measure(ui, &dotted) <= width {
            return dotted;
        }
    }
    String::new()
}

fn centred(ui: &mut Ui, width: f32, y: f32, text: &str, color: u32) {
    let w = ui.text_width(text, TEXT_SIZE, Weight::Regular);
    shadowed(
        ui,
        (width / 2.0).floor() - (w / 2.0).floor(),
        y,
        text,
        color,
    );
}

#[cfg(test)]
#[path = "v774_worlds_tests.rs"]
mod recorded;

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
        assert!(matches!(screen.page, Page::Create(_)));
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

    /// `c1_backup` of `1.21.11-worlds-keys` (run 53165702962): the toast slides in over the world
    /// screens and leaves after 5.6 seconds.
    #[test]
    fn the_toast_of_a_backup_lies_over_the_world_screens() {
        let dir = tempfile::tempdir().unwrap();
        let screen = screen(dir.path());
        let textures = ContainerTextures::empty();
        let lang = Lang::new();
        let t0 = Instant::now();
        let frame = |toasts: &mut Toasts, ms: u64| {
            let mut ui = Ui::new();
            ui.begin(854, 480, 2.0);
            let over = (toasts, t0 + Duration::from_millis(ms), 1.0);
            let sounds = screen.draw_frame(&mut ui, (0.0, 0.0), (&lang, &textures), false, over);
            (ui.vertex_count(), sounds)
        };
        let (bare, _) = frame(&mut Toasts::default(), 0);
        let mut toasts = Toasts::default();
        toasts.result("Backed up: mako-beta".into(), "size: 1 MB".into());
        assert!(frame(&mut toasts, 0).1.appears, "the sound");
        assert!(frame(&mut toasts, 700).0 > bare, "the toast is drawn");
        assert!(frame(&mut toasts, 5500).0 > bare);
        assert!(frame(&mut toasts, 5650).1.leaves);
        frame(&mut toasts, 6300);
        assert!(toasts.is_empty());
    }

    /// `c1_backup`: the list is back at once, with the world still picked.
    #[test]
    fn make_backup_goes_back_to_the_list() {
        let dir = tempfile::tempdir().unwrap();
        let saves = SavesV774::new(Some(dir.path().join("saves-1.21.11")));
        for (name, played) in [("Alpha", 2), ("Beta", 1)] {
            saves
                .create(name, 1, GameMode::Creative, WorldTypeV774::Flat, played)
                .unwrap();
        }
        let mut screen = screen(dir.path());
        screen.key(KeyCode::ArrowDown, None, Mods::default(), SIZE);
        screen.key(KeyCode::ArrowDown, None, Mods::default(), SIZE);
        screen.press(centre_of(&screen, Button::Edit), SIZE);
        assert_eq!(screen.page, Page::Edit(text_box("Beta")));
        assert_eq!(
            screen.press(centre_of(&screen, Button::Backup), SIZE),
            WorldAction::Backup(saves.dir("Beta").unwrap())
        );
        assert_eq!(screen.page, Page::List);
        assert_eq!(screen.selected_folder().as_deref(), Some("Beta"));
    }

    #[test]
    fn typing_names_the_world_and_toggles_change_mode_and_type() {
        let dir = tempfile::tempdir().unwrap();
        let mut screen = screen(dir.path());
        for _ in 0.."New World".len() {
            screen.key(KeyCode::Backspace, None, Mods::default(), SIZE);
        }
        screen.key(KeyCode::KeyA, Some("Base"), Mods::default(), SIZE);
        screen.press(centre_of(&screen, Button::Mode), SIZE);
        screen.press(centre_of(&screen, Button::Mode), SIZE);
        screen.press(tab_centre(1), SIZE);
        screen.press(centre_of(&screen, Button::Type), SIZE);
        let action = screen.press(centre_of(&screen, Button::Confirm), SIZE);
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
        // Nothing is picked until a world is.
        assert!(!screen.enabled(Button::Play) && !screen.enabled(Button::Delete));
        screen.key(KeyCode::ArrowDown, None, Mods::default(), SIZE);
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
    fn edit_renames_and_re_create_keeps_the_worlds_settings() {
        let dir = tempfile::tempdir().unwrap();
        let saves = SavesV774::new(Some(dir.path().join("saves-1.21.11")));
        let (folder, _) = saves
            .create("Old", 7, GameMode::Creative, WorldTypeV774::Flat, 1)
            .unwrap();
        let mut screen = screen(dir.path());
        assert!(!screen.enabled(Button::Edit) && !screen.enabled(Button::Recreate));
        screen.key(KeyCode::ArrowDown, None, Mods::default(), SIZE);
        screen.press(centre_of(&screen, Button::Edit), SIZE);
        assert_eq!(screen.page, Page::Edit(text_box("Old")));
        screen.key(KeyCode::KeyA, Some(" two"), Mods::default(), SIZE);
        screen.press(centre_of(&screen, Button::Save), SIZE);
        assert_eq!(screen.page, Page::List);
        let worlds = saves.list();
        assert_eq!(worlds[0].folder, folder);
        assert_eq!(worlds[0].meta.as_ref().unwrap().name, "Old two");

        screen.key(KeyCode::ArrowDown, None, Mods::default(), SIZE);
        screen.press(centre_of(&screen, Button::Recreate), SIZE);
        let Page::Create(draft) = &screen.page else {
            panic!("expected the create screen, got {:?}", screen.page);
        };
        assert_eq!(
            (draft.name.text(), draft.seed.text(), draft.mode),
            ("Old two", "7", Mode::Creative)
        );
        assert_eq!(WORLD_TYPES[draft.world_type].2, Some(WorldTypeV774::Flat));
    }

    fn save_fails(dir: &std::path::Path) -> mako_integrated_server::StillSaving {
        let source = std::io::ErrorKind::StorageFull.into();
        let what = "world file";
        let error = mako_integrated_server::SaveError::Io { what, source };
        mako_integrated_server::StillSaving::new("Old", dir, &error)
    }

    const NOT_SAVED: &str = "'Old' could not be saved: the disk is full. Mako keeps trying.";

    #[test]
    fn a_world_that_is_not_saved_yet_is_left_alone_until_it_is() {
        let dir = tempfile::tempdir().unwrap();
        let saves = SavesV774::new(Some(dir.path().join("saves-1.21.11")));
        for (name, played) in [("Old", 2), ("Other", 1)] {
            saves
                .create(name, 1, GameMode::Creative, WorldTypeV774::Flat, played)
                .unwrap();
        }
        let saving = save_fails(&saves.dir("Old").unwrap());
        let mut screen = screen(dir.path());
        assert_eq!(screen.message().as_deref(), Some(NOT_SAVED));
        for button in [Button::Play, Button::Edit, Button::Delete, Button::Recreate] {
            screen.selected = Some(0);
            let action = screen.press(centre_of(&screen, button), SIZE);
            assert_eq!(action, WorldAction::None, "{button:?}");
            assert_eq!(screen.page, Page::List, "{button:?}");
            assert_eq!(screen.message().as_deref(), Some(NOT_SAVED));
        }
        let entry = screen.entry_rect(SIZE.0, 0);
        let picture = icon_rect(entry);
        let on_picture = (picture.x + 1.0, picture.y + 1.0);
        assert_eq!(screen.press(on_picture, SIZE), WorldAction::None);
        let action = screen.key(KeyCode::Enter, None, Mods::default(), SIZE);
        assert_eq!(action, WorldAction::None);
        screen.key(KeyCode::ArrowDown, None, Mods::default(), SIZE);
        let action = screen.key(KeyCode::Enter, None, Mods::default(), SIZE);
        assert_eq!(action, WorldAction::Play("Other".into()));

        saving.end(LastSave::Saved);
        screen.follow_saves();
        assert_eq!(
            screen.message().as_deref(),
            Some("'Old' is saved now."),
            "in the same place"
        );
        screen.selected = Some(0);
        let action = screen.press(centre_of(&screen, Button::Play), SIZE);
        assert_eq!(action, WorldAction::Play("Old".into()));
        screen.follow_saves();
        assert_eq!(screen.message(), None, "told once");
    }

    #[test]
    fn a_notice_that_was_read_does_not_come_back_whatever_starts_the_world() {
        for double_click in [false, true] {
            let dir = tempfile::tempdir().unwrap();
            let saves = SavesV774::new(Some(dir.path().join("saves-1.21.11")));
            saves
                .create("Old", 1, GameMode::Creative, WorldTypeV774::Flat, 1)
                .unwrap();
            save_fails(&saves.dir("Old").unwrap()).end(LastSave::Saved);
            let mut list = screen(dir.path());
            assert_eq!(list.message().as_deref(), Some("'Old' is saved now."));
            let action = if double_click {
                let entry = list.entry_rect(SIZE.0, 0);
                let name = (entry.x + entry.w - 4.0, entry.y + 4.0);
                assert_eq!(list.press(name, SIZE), WorldAction::None);
                list.press(name, SIZE)
            } else {
                list.key(KeyCode::ArrowDown, None, Mods::default(), SIZE);
                list.key(KeyCode::Enter, None, Mods::default(), SIZE)
            };
            assert_eq!(action, WorldAction::Play("Old".into()));
            assert_eq!(screen(dir.path()).message(), None);
        }
    }

    #[test]
    fn a_notice_is_never_cut_in_the_smallest_window() {
        let dir = tempfile::tempdir().unwrap();
        let saves = SavesV774::new(Some(dir.path().join("saves-1.21.11")));
        let name = "W".repeat(MAX_TEXT);
        let source = std::io::ErrorKind::PermissionDenied.into();
        let what = "container file";
        let error = mako_integrated_server::SaveError::Io { what, source };
        let saving: Vec<_> = ["a", "b", "c"]
            .iter()
            .map(|folder| {
                let (folder, _) = saves
                    .create(folder, 1, GameMode::Creative, WorldTypeV774::Flat, 1)
                    .unwrap();
                let dir = saves.dir(&folder).unwrap();
                let name = format!("{folder}{}", &name[1..]);
                mako_integrated_server::StillSaving::new(&name, &dir, &error)
            })
            .collect();
        let screen = screen(dir.path());
        assert_eq!(screen.unsaved.len(), saving.len());
        let mut ui = Ui::new();
        ui.begin(640, 480, 2.0);
        let lines = screen.message_lines(&mut ui);
        let notice = screen.unsaved[0].notice();
        assert!(lines.len() <= MESSAGE_LINES);
        let shown = lines.join(" ");
        assert!(shown.starts_with(&notice), "{shown}");
        assert!(shown.ends_with(". Mako keeps trying."), "{shown}");
        // The last one has no room until the player asks for it.
        let mut screen = screen;
        let last = screen.unsaved[2].dir.clone();
        let notice = screen.unsaved[2].notice();
        screen.selected = screen
            .worlds
            .iter()
            .position(|world| last.ends_with(&world.folder));
        assert_eq!(screen.play(), WorldAction::None);
        let lines = screen.message_lines(&mut ui);
        assert!(lines.join(" ").starts_with(&notice), "{lines:?}");
        let top = ui.size().1 - LIST_FOOT - 6.0 - LINE_H * lines.len() as f32;
        let search = search_rect(ui.size().0);
        assert!(top > search.y + search.h, "over the search box");
    }

    #[test]
    fn a_failed_save_does_not_disturb_who_types_a_new_world() {
        let dir = tempfile::tempdir().unwrap();
        let saves = SavesV774::new(Some(dir.path().join("saves-1.21.11")));
        let (folder, _) = saves
            .create("Old", 1, GameMode::Creative, WorldTypeV774::Flat, 1)
            .unwrap();
        let mut screen = screen(dir.path());
        screen.press(centre_of(&screen, Button::Create), SIZE);
        let typed = screen.page.clone();
        let saving = save_fails(&saves.dir(&folder).unwrap());
        screen.follow_saves();
        assert_eq!((&screen.page, screen.message()), (&typed, None));
        screen.press(centre_of(&screen, Button::Cancel), SIZE);
        screen.follow_saves();
        assert_eq!(screen.message().as_deref(), Some(NOT_SAVED));
        drop(saving);
        screen.follow_saves();
        assert_eq!(screen.message(), None, "nobody tries any more");
    }

    #[test]
    fn the_list_draws_in_a_window_lower_than_a_scroll_thumb() {
        let dir = tempfile::tempdir().unwrap();
        let saves = SavesV774::new(Some(dir.path().join("saves-1.21.11")));
        for name in ["One", "Two", "Three"] {
            saves
                .create(name, 1, GameMode::Creative, WorldTypeV774::Flat, 1)
                .unwrap();
        }
        let screen = screen(dir.path());
        let mut ui = Ui::new();
        ui.begin(640, 120, 2.0);
        let textures = ContainerTextures::empty();
        screen.draw(&mut ui, (0.0, 0.0), &Lang::new(), &textures, false);
        assert!(screen.max_scroll(ui.size().1) > 0.0);
    }

    #[test]
    fn an_empty_name_cannot_be_created() {
        let dir = tempfile::tempdir().unwrap();
        let mut screen = screen(dir.path());
        for _ in 0..20 {
            screen.key(KeyCode::Backspace, None, Mods::default(), SIZE);
        }
        assert_eq!(
            screen.press(centre_of(&screen, Button::Confirm), SIZE),
            WorldAction::None
        );
        assert_eq!(
            screen.key(KeyCode::Enter, None, Mods::default(), SIZE),
            WorldAction::None
        );
    }

    #[test]
    fn typing_searches_until_a_world_is_clicked() {
        let dir = tempfile::tempdir().unwrap();
        let saves = SavesV774::new(Some(dir.path().join("saves-1.21.11")));
        for name in ["Alpha", "Beta"] {
            saves
                .create(name, 1, GameMode::Creative, WorldTypeV774::Flat, 1)
                .unwrap();
        }
        let mut screen = screen(dir.path());
        screen.key(KeyCode::KeyB, Some("bet"), Mods::default(), SIZE);
        assert_eq!(screen.shown().count(), 1);
        let row = screen.entry_rect(SIZE.0, 0);
        screen.press((row.x + 100.0, row.y + 5.0), SIZE);
        screen.key(KeyCode::KeyZ, Some("z"), Mods::default(), SIZE);
        assert_eq!(screen.shown().count(), 1);
        let picture = icon_rect(screen.entry_rect(SIZE.0, 0));
        assert!(matches!(
            screen.press((picture.x + 5.0, picture.y + 5.0), SIZE),
            WorldAction::Play(_)
        ));
    }

    fn tab_centre(index: usize) -> (f32, f32) {
        let rect = tab_rect(SIZE.0, index);
        (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0)
    }

    /// The presses of `1.21.11-worlds-more`, `commands` and `creative`.
    #[test]
    fn commands_are_allowed_in_creative_until_the_player_chooses() {
        let Page::Create(mut draft) = WorldScreen::create_page() else {
            panic!("no create page");
        };
        assert!(!draft.allows_commands());
        draft.mode = Mode::Creative;
        assert!(draft.allows_commands());
        draft.commands = Some(!draft.allows_commands());
        assert!(!draft.allows_commands());
        draft.mode = Mode::Survival;
        assert!(!draft.allows_commands(), "the choice stays");
        draft.commands = Some(true);
        draft.mode = Mode::Hardcore;
        assert!(!draft.allows_commands());
        draft.mode = Mode::Creative;
        assert!(draft.allows_commands());
    }

    #[test]
    fn a_hardcore_world_is_hard_and_re_created_as_one() {
        let dir = tempfile::tempdir().unwrap();
        let mut screen = screen(dir.path());
        screen.press(centre_of(&screen, Button::Mode), SIZE);
        assert!(matches!(
            screen.press(centre_of(&screen, Button::Confirm), SIZE),
            WorldAction::Play(_)
        ));
        let worlds = SavesV774::new(Some(dir.path().join("saves-1.21.11"))).list();
        let meta = worlds[0].meta.as_ref().unwrap();
        assert_eq!((meta.hardcore, meta.difficulty), (true, 3));
        assert_eq!(meta.game_mode, GameMode::Survival);
        assert_eq!(Draft::of(meta).mode, Mode::Hardcore);
    }

    #[test]
    fn the_searched_world_list_drags_by_its_scroll_bar() {
        let dir = tempfile::tempdir().unwrap();
        let saves = SavesV774::new(Some(dir.path().join("saves-1.21.11")));
        for i in 0..8 {
            saves
                .create(
                    &format!("World {i}"),
                    0,
                    GameMode::Survival,
                    WorldTypeV774::Flat,
                    i,
                )
                .unwrap();
        }
        let mut screen = screen(dir.path());
        screen.key(KeyCode::KeyW, Some("world"), Mods::default(), SIZE);
        let max = screen.max_scroll(SIZE.1);
        assert!(max > 0.0);
        let (track, _, _) = screen.bar(SIZE).unwrap();
        let x = track.x + 1.0;
        screen.press((x, track.y + 1.0), SIZE);
        screen.drag((x, track.y + track.h), SIZE);
        assert_eq!(screen.scroll, max);
        screen.release();
        screen.drag((x, track.y), SIZE);
        assert_eq!(screen.scroll, max, "no drag after release");
        assert_eq!(screen.selected, None, "no world was clicked");
    }

    #[test]
    fn a_typed_seed_and_difficulty_are_saved() {
        let dir = tempfile::tempdir().unwrap();
        let mut screen = screen(dir.path());
        screen.press(centre_of(&screen, Button::Difficulty), SIZE);
        screen.press(tab_centre(1), SIZE);
        let field = seed_field(SIZE);
        screen.press((field.x + 5.0, field.y + 5.0), SIZE);
        screen.key(KeyCode::KeyG, Some("glacier"), Mods::default(), SIZE);
        assert!(matches!(
            screen.key(KeyCode::Enter, None, Mods::default(), SIZE),
            WorldAction::Play(_)
        ));
        let worlds = SavesV774::new(Some(dir.path().join("saves-1.21.11"))).list();
        let meta = worlds[0].meta.as_ref().unwrap();
        assert_eq!(meta.difficulty, 3);
        assert_eq!(meta.seed, seed_of("glacier"));
        assert_eq!(seed_of("hello"), 99_162_322);
        assert_eq!(seed_of("-42"), -42);
    }

    #[test]
    fn what_this_server_cannot_make_cannot_be_created() {
        let dir = tempfile::tempdir().unwrap();
        let mut screen = screen(dir.path());
        screen.press(centre_of(&screen, Button::Mode), SIZE);
        assert!(screen.enabled(Button::Confirm) && !screen.enabled(Button::Difficulty));
        screen.press(tab_centre(1), SIZE);
        screen.press(centre_of(&screen, Button::Type), SIZE);
        screen.press(centre_of(&screen, Button::Type), SIZE);
        assert!(!screen.enabled(Button::Confirm));
        let field = seed_field(SIZE);
        screen.press((field.x + 5.0, field.y + 5.0), SIZE);
        assert_eq!(
            screen.key(KeyCode::Enter, None, Mods::default(), SIZE),
            WorldAction::None
        );
    }

    #[test]
    fn the_arrows_keep_the_selected_world_in_view() {
        let dir = tempfile::tempdir().unwrap();
        let saves = SavesV774::new(Some(dir.path().join("saves-1.21.11")));
        for name in ["A", "B", "C", "D", "E", "F"] {
            saves
                .create(name, 1, GameMode::Creative, WorldTypeV774::Flat, 1)
                .unwrap();
        }
        let mut screen = screen(dir.path());
        let in_view = |screen: &WorldScreen| {
            let rect = screen.entry_rect(SIZE.0, screen.selected.unwrap());
            rect.y >= LIST_TOP && rect.y + rect.h <= SIZE.1 - LIST_FOOT
        };
        for _ in 0..6 {
            screen.key(KeyCode::ArrowDown, None, Mods::default(), SIZE);
            assert!(in_view(&screen), "scroll {}", screen.scroll);
        }
        assert!(screen.scroll > 0.0);
        for _ in 0..5 {
            screen.key(KeyCode::ArrowUp, None, Mods::default(), SIZE);
            assert!(in_view(&screen), "scroll {}", screen.scroll);
        }
        assert_eq!(screen.scroll, 0.0);
    }
}
