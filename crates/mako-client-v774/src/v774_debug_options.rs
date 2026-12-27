//! The debug options of F3+F6: which entries the debug screen shows, always or only while it is
//! open, and the screen that picks them. Entries, defaults, sizes, places and colours are read
//! from the real client's screen (oracle runs 52136582654 and 52139258582, scenarios
//! `1.21.11-shots-debug-options`); what the Performance profile sets is on the Minecraft Wiki
//! ("Debug screen").

use std::cell::Cell;
use std::path::{Path, PathBuf};

use mako_render::{Ui, Weight, rgb, rgba};
use serde_json::{Map, Value, json};

use crate::v774_edit::{Field, Mods};
use crate::v774_options::Lang;
use crate::v774_options::{draw_button, draw_list_chrome, draw_low_frame, shadowed};
use crate::v774_recipe_book::{HINT, HINT_SHADOW};
use crate::widgets::Rect;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Show {
    #[default]
    Never,
    InOverlay,
    Always,
}

impl Show {
    const ALL: [Self; 3] = [Self::Never, Self::InOverlay, Self::Always];

    fn name(self) -> &'static str {
        match self {
            Self::Never => "never",
            Self::InOverlay => "inOverlay",
            Self::Always => "alwaysOn",
        }
    }

    fn of(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|show| show.name() == name)
    }
}

macro_rules! entries {
    ($($name:ident $id:literal $default:ident $performance:ident $reduced:literal;)*) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum Entry { $($name),* }

        impl Entry {
            pub const ALL: [Self; ENTRIES] = [$(Self::$name),*];

            pub fn id(self) -> &'static str {
                match self { $(Self::$name => $id),* }
            }

            fn default(self) -> Show {
                match self { $(Self::$name => Show::$default),* }
            }

            fn performance(self) -> Show {
                match self { $(Self::$name => Show::$performance),* }
            }

            /// Whether Reduced Debug Info leaves the entry on.
            fn with_reduced_info(self) -> bool {
                match self { $(Self::$name => $reduced),* }
            }
        }
    };
}

const ENTRIES: usize = 39;
/// The first entries are lines of text, the others are drawn into the world.
const TEXTS: usize = 24;

entries! {
    Biome "biome" Never Never false;
    ChunkGenerationStats "chunk_generation_stats" Never Never false;
    ChunkRenderStats "chunk_render_stats" Never Never true;
    ChunkSourceStats "chunk_source_stats" Never Never false;
    EntityRenderStats "entity_render_stats" Never Never true;
    EntitySpawnCounts "entity_spawn_counts" Never Never false;
    Fps "fps" InOverlay Always true;
    GameVersion "game_version" InOverlay Never true;
    GpuUtilization "gpu_utilization" Never InOverlay true;
    Heightmap "heightmap" Never Never false;
    LightLevels "light_levels" Never Never false;
    LocalDifficulty "local_difficulty" Never Never false;
    LookingAtBlock "looking_at_block" Never Never false;
    LookingAtEntity "looking_at_entity" Never Never false;
    LookingAtFluid "looking_at_fluid" Never Never false;
    Memory "memory" InOverlay InOverlay true;
    ParticleRenderStats "particle_render_stats" Never Never false;
    PlayerPosition "player_position" InOverlay Never false;
    PlayerSectionPosition "player_section_position" InOverlay Never true;
    PostEffect "post_effect" Never Never false;
    SimplePerformanceImpactors "simple_performance_impactors" InOverlay InOverlay true;
    SoundMood "sound_mood" Never Never false;
    SystemSpecs "system_specs" InOverlay Never true;
    Tps "tps" InOverlay InOverlay true;
    Crosshair "3d_crosshair" InOverlay Never false;
    ChunkBorders "chunk_borders" Never Never false;
    ChunkSectionOctree "chunk_section_octree" Never Never false;
    ChunkSectionPaths "chunk_section_paths" Never Never false;
    ChunkSectionVisibility "chunk_section_visibility" Never Never false;
    EntityHitboxes "entity_hitboxes" Never Never false;
    BlockLightLevels "visualize_block_light_levels" Never Never false;
    ChunksOnServer "visualize_chunks_on_server" Never Never false;
    CollisionBoxes "visualize_collision_boxes" Never Never false;
    EntitySupportingBlocks "visualize_entity_supporting_blocks" Never Never false;
    VisualizeHeightmap "visualize_heightmap" Never Never false;
    SkyLightLevels "visualize_sky_light_levels" Never Never false;
    SkyLightSections "visualize_sky_light_sections" Never Never false;
    SolidFaces "visualize_solid_faces" Never Never false;
    WaterLevels "visualize_water_levels" Never Never false;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Profile {
    Default,
    Performance,
    Custom,
}

/// What every entry is set to, kept in `debug-profile.json` beside the options.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entries {
    profile: Profile,
    shows: [Show; ENTRIES],
}

impl Default for Entries {
    fn default() -> Self {
        Self::of(Profile::Default)
    }
}

impl Entries {
    fn of(profile: Profile) -> Self {
        Self {
            profile,
            shows: Entry::ALL.map(|entry| match profile {
                Profile::Performance => entry.performance(),
                Profile::Default | Profile::Custom => entry.default(),
            }),
        }
    }

    pub fn path() -> Option<PathBuf> {
        crate::wheel::options_path().map(|options| options.with_file_name("debug-profile.json"))
    }

    pub fn load(path: Option<&Path>) -> Self {
        let read = |path: &Path| match std::fs::read(path) {
            Ok(bytes) => serde_json::from_slice(&bytes)
                .map_err(|error| log::warn!("cannot read {}: {error}", path.display()))
                .ok(),
            Err(_) => None,
        };
        path.and_then(read)
            .map_or_else(Self::default, |saved| Self::parse(&saved))
    }

    fn parse(saved: &Value) -> Self {
        let Some(custom) = saved["custom"].as_object() else {
            return Self::of(match saved["profile"].as_str() {
                Some("performance") => Profile::Performance,
                _ => Profile::Default,
            });
        };
        Self {
            profile: Profile::Custom,
            shows: Entry::ALL.map(|entry| {
                custom
                    .get(entry.id())
                    .and_then(Value::as_str)
                    .and_then(Show::of)
                    .unwrap_or_default()
            }),
        }
    }

    fn to_json(&self) -> Value {
        match self.profile {
            Profile::Default => json!({"profile": "default"}),
            Profile::Performance => json!({"profile": "performance"}),
            Profile::Custom => {
                let shows: Map<String, Value> = Entry::ALL
                    .iter()
                    .map(|entry| (entry.id().into(), self.get(*entry).name().into()))
                    .collect();
                json!({"custom": shows})
            }
        }
    }

    pub fn save(&self, path: Option<&Path>) {
        let Some(path) = path else {
            return;
        };
        if let Err(error) = std::fs::write(path, format!("{:#}\n", self.to_json())) {
            log::warn!("cannot save the debug options: {error}");
        }
    }

    fn get(&self, entry: Entry) -> Show {
        self.shows[entry as usize]
    }

    fn set(&mut self, entry: Entry, show: Show) {
        self.shows[entry as usize] = show;
        self.profile = Profile::Custom;
    }

    /// Whether `entry` is on now: `overlay` while the debug screen is open, `reduced` with Reduced
    /// Debug Info.
    pub fn on(&self, entry: Entry, overlay: bool, reduced: bool) -> bool {
        let on = match self.get(entry) {
            Show::Never => false,
            Show::InOverlay => overlay,
            Show::Always => true,
        };
        on && (!reduced || entry.with_reduced_info())
    }

    /// Whether some line of text or the axes show without the debug screen.
    pub fn any_always(&self) -> bool {
        self.shows[..TEXTS].contains(&Show::Always) || self.get(Entry::Crosshair) == Show::Always
    }
}

const WHITE: u32 = 0xffffff;
const RED: u32 = 0xdf5050;
const GRAY: u32 = 0xa0a0a0;
const SIZE: f32 = 8.0;
const TITLE_Y: f32 = 14.0;
const WARNING_Y: f32 = 36.0;
const LINE: f32 = 9.0;
const LIST_TOP: f32 = 61.0;
const FOOTER: f32 = 33.0;
const ROW: f32 = 20.0;
const LIST_PAD: f32 = 4.0;
const LIST_W: f32 = 350.0;
const CHOICE: (f32, f32) = (60.0, 16.0);
const BUTTONS_W: f32 = 316.0;
const WHEEL: f32 = 10.0;
const SEARCH_MAX: usize = 32;
const THUMB_MIN: f32 = 32.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Row {
    Header(&'static str, &'static str),
    Entry(Entry),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OptionsAction {
    None,
    Done,
}

/// The Debug Options screen.
pub struct DebugOptionsScreen {
    search: Field,
    typing: bool,
    scroll: f32,
    dragging: bool,
    /// How wide the title was drawn; the search box stands beside it.
    title: Cell<f32>,
}

fn text<'a>(lang: &'a Lang, key: &str, english: &'a str) -> &'a str {
    lang.get(key).map_or(english, String::as_str)
}

impl Default for DebugOptionsScreen {
    fn default() -> Self {
        Self::new()
    }
}

impl DebugOptionsScreen {
    pub fn new() -> Self {
        Self {
            search: Field::new(SEARCH_MAX),
            typing: true,
            scroll: 0.0,
            dragging: false,
            title: Cell::new(0.0),
        }
    }

    fn rows(&self) -> Vec<Row> {
        let query = self.search.text().to_lowercase();
        let sections = [
            (
                Row::Header("debug.options.category.text", "Debug Screen Text"),
                &Entry::ALL[..TEXTS],
            ),
            (
                Row::Header("debug.options.category.renderer", "Debug Renderers"),
                &Entry::ALL[TEXTS..],
            ),
        ];
        let mut rows = Vec::with_capacity(ENTRIES + sections.len());
        for (header, entries) in sections {
            let first = rows.len();
            rows.push(header);
            rows.extend(
                entries
                    .iter()
                    .filter(|entry| entry.id().contains(&query))
                    .map(|entry| Row::Entry(*entry)),
            );
            if rows.len() == first + 1 {
                rows.pop();
            }
        }
        rows
    }

    fn bottom(height: f32) -> f32 {
        (height - FOOTER).max(LIST_TOP)
    }

    fn left(width: f32) -> f32 {
        ((width - LIST_W) / 2.0).floor()
    }

    fn max_scroll(rows: usize, height: f32) -> f32 {
        let view = Self::bottom(height) - LIST_TOP;
        (LIST_PAD + rows as f32 * ROW - view).max(0.0)
    }

    fn row_y(&self, row: usize) -> f32 {
        LIST_TOP + LIST_PAD + row as f32 * ROW - self.scroll
    }

    fn choice(&self, width: f32, row: usize, choice: usize) -> Rect {
        let right = Self::left(width) + LIST_W - 2.0;
        let x = right - CHOICE.0 * (Show::ALL.len() - choice) as f32;
        Rect::new(x, self.row_y(row), CHOICE.0, CHOICE.1)
    }

    /// The Default profile, Performance profile and Done buttons.
    fn buttons(size: (f32, f32)) -> [Rect; 3] {
        let left = ((size.0 - BUTTONS_W) / 2.0).floor();
        let y = size.1 - 26.0;
        [
            Rect::new(left, y, 120.0, 20.0),
            Rect::new(left + 128.0, y, 120.0, 20.0),
            Rect::new(left + 256.0, y, 60.0, 20.0),
        ]
    }

    /// The search box beside a title `title` wide.
    fn search_box(width: f32, title: f32) -> Rect {
        let x = ((width - title) / 2.0).floor() + title + 8.0;
        let right = ((width - BUTTONS_W) / 2.0).floor() + BUTTONS_W + 1.0;
        Rect::new(x, 8.0, (right - x).max(0.0), 20.0)
    }

    fn bar(width: f32) -> f32 {
        Self::left(width) + LIST_W + 8.0
    }

    pub fn wheel(&mut self, size: (f32, f32), notches: i32) {
        self.scroll_to(size, self.scroll - notches as f32 * WHEEL);
    }

    fn scroll_to(&mut self, size: (f32, f32), at: f32) {
        self.scroll = at.clamp(0.0, Self::max_scroll(self.rows().len(), size.1));
    }

    fn thumb(&self, height: f32) -> Option<(f32, f32)> {
        let max = Self::max_scroll(self.rows().len(), height);
        if max <= 0.0 {
            return None;
        }
        let view = Self::bottom(height) - LIST_TOP;
        let thumb = (view * view / (view + max))
            .floor()
            .clamp(THUMB_MIN, (view - 8.0).max(THUMB_MIN));
        let top = LIST_TOP + (self.scroll * (view - thumb) / max).floor();
        Some((top, thumb))
    }

    pub fn drag(&mut self, cursor: (f32, f32), size: (f32, f32)) {
        if !self.dragging {
            return;
        }
        if let Some((_, thumb)) = self.thumb(size.1) {
            let view = Self::bottom(size.1) - LIST_TOP;
            let along = (cursor.1 - LIST_TOP - thumb / 2.0) / (view - thumb).max(1.0);
            let max = Self::max_scroll(self.rows().len(), size.1);
            self.scroll_to(size, along * max);
        }
    }

    pub fn release(&mut self) {
        self.dragging = false;
    }

    pub fn press(
        &mut self,
        cursor: (f32, f32),
        size: (f32, f32),
        entries: &mut Entries,
    ) -> OptionsAction {
        self.typing = Self::search_box(size.0, self.title.get()).contains(cursor);
        let [default, performance, done] = Self::buttons(size);
        if done.contains(cursor) {
            return OptionsAction::Done;
        }
        for (rect, profile) in [
            (default, Profile::Default),
            (performance, Profile::Performance),
        ] {
            if rect.contains(cursor) && entries.profile != profile {
                *entries = Entries::of(profile);
            }
        }
        if cursor.1 < LIST_TOP || cursor.1 >= Self::bottom(size.1) {
            return OptionsAction::None;
        }
        let bar = Self::bar(size.0);
        if cursor.0 >= bar && cursor.0 < bar + 6.0 && self.thumb(size.1).is_some() {
            self.dragging = true;
            return OptionsAction::None;
        }
        for (n, row) in self.rows().into_iter().enumerate() {
            let Row::Entry(entry) = row else {
                continue;
            };
            for (which, show) in Show::ALL.into_iter().enumerate() {
                if self.choice(size.0, n, which).contains(cursor) && entries.get(entry) != show {
                    entries.set(entry, show);
                }
            }
        }
        OptionsAction::None
    }

    /// Typing into the search box; the list starts at its top again.
    pub fn key(&mut self, code: winit::keyboard::KeyCode, typed: Option<&str>, mods: Mods) {
        if self.typing && self.search.key(code, typed, mods) {
            self.scroll = 0.0;
        }
    }

    pub fn draw(&self, ui: &mut Ui, cursor: (f32, f32), lang: &Lang, entries: &Entries) {
        let (w, h) = ui.size();
        crate::v774_pause::Pause::draw_shade(ui);
        self.draw_header(ui, w, lang);
        let bottom = Self::bottom(h);
        draw_list_chrome(ui, w, LIST_TOP, bottom);
        ui.set_clip(Some((0.0, LIST_TOP, w, bottom - LIST_TOP)));
        let over = cursor.1 >= LIST_TOP && cursor.1 < bottom;
        for (n, row) in self.rows().into_iter().enumerate() {
            let y = self.row_y(n);
            if y + ROW <= LIST_TOP || y >= bottom {
                continue;
            }
            match row {
                Row::Header(key, english) => {
                    let title = text(lang, key, english);
                    let width = ui.text_width(title, SIZE, Weight::Regular);
                    let x = ((w - width) / 2.0).floor();
                    shadowed(ui, x, y + 5.0, title, WHITE);
                }
                Row::Entry(entry) => {
                    self.draw_entry(ui, (w, n), entry, entries, lang, over.then_some(cursor));
                }
            }
        }
        ui.set_clip(None);
        self.draw_bar(ui, (w, h));
        let labels = [
            ("debug.options.profile.default", "Default profile"),
            ("debug.options.profile.performance", "Performance profile"),
            ("gui.done", "Done"),
        ];
        let open = [
            entries.profile != Profile::Default,
            entries.profile != Profile::Performance,
            true,
        ];
        for ((rect, (key, english)), open) in
            Self::buttons((w, h)).into_iter().zip(labels).zip(open)
        {
            let hover = open && rect.contains(cursor);
            draw_button(ui, rect, text(lang, key, english), open, hover, WHITE);
        }
    }

    fn draw_header(&self, ui: &mut Ui, w: f32, lang: &Lang) {
        let title = text(lang, "debug.options.title", "Debug Options");
        let width = ui.text_width(title, SIZE, Weight::Regular);
        self.title.set(width);
        shadowed(ui, ((w - width) / 2.0).floor(), TITLE_Y, title, WHITE);
        let field = Self::search_box(w, width);
        let border = if self.typing { WHITE } else { GRAY };
        ui.rect(field.x, field.y, field.w, field.h, rgb(border), 0.0);
        ui.rect(
            field.x + 1.0,
            field.y + 1.0,
            field.w - 2.0,
            field.h - 2.0,
            rgb(0),
            0.0,
        );
        let inside = (field.x + 4.0, field.y + 6.0, field.w - 8.0, 11.0);
        if self.search.text().is_empty() && !self.typing {
            let hint = text(lang, "debug.options.search", "Search...");
            for (offset, color) in [(1.0, HINT_SHADOW), (0.0, HINT)] {
                ui.text_slanted(
                    inside.0 + offset,
                    inside.1 + offset,
                    hint,
                    SIZE,
                    Weight::Regular,
                    rgb(color),
                    true,
                );
            }
        } else {
            self.search.draw(ui, inside, 0xe0e0e0, 0, self.typing);
        }
        let warning = text(
            lang,
            "debug.options.warning",
            "These options are for testing purposes only. They may slow down your computer, crash the game, or eat your pet rock.",
        );
        let mut line = String::new();
        let mut y = WARNING_Y;
        let mut words = warning.split(' ').peekable();
        while let Some(word) = words.next() {
            if !line.is_empty() {
                line.push(' ');
            }
            line.push_str(word);
            let full = words.peek().is_none_or(|next| {
                ui.text_width(&line, SIZE, Weight::Regular)
                    + ui.text_width(" ", SIZE, Weight::Regular)
                    + ui.text_width(next, SIZE, Weight::Regular)
                    > LIST_W
            });
            if full {
                let width = ui.text_width(&line, SIZE, Weight::Regular);
                shadowed(ui, ((w - width) / 2.0).floor(), y, &line, RED);
                line.clear();
                y += LINE;
            }
        }
    }

    fn draw_entry(
        &self,
        ui: &mut Ui,
        (w, row): (f32, usize),
        entry: Entry,
        entries: &Entries,
        lang: &Lang,
        cursor: Option<(f32, f32)>,
    ) {
        let first = self.choice(w, row, 0);
        let x = Self::left(w) + 2.0;
        let name = Rect::new(x, first.y, first.x - x, ROW);
        let clip = ui.narrow_clip((name.x, name.y, name.w, name.h));
        shadowed(ui, x, first.y + 5.0, entry.id(), WHITE);
        ui.restore_clip(clip);
        for (which, show) in Show::ALL.into_iter().enumerate() {
            let rect = self.choice(w, row, which);
            let chosen = entries.get(entry) == show;
            let (label, color) = match show {
                Show::Never => (text(lang, "options.off", "OFF"), WHITE),
                Show::InOverlay => (text(lang, "debug.entry.overlay", "In Overlay"), 0xffff55),
                Show::Always => (text(lang, "debug.entry.always", "Always"), 0xdf5050),
            };
            let hover = !chosen && cursor.is_some_and(|cursor| rect.contains(cursor));
            draw_low_frame(ui, rect, hover, !chosen);
            let width = ui.text_width(label, SIZE, Weight::Regular);
            let at = rect.x + (rect.w / 2.0).floor() - (width / 2.0).floor();
            shadowed(
                ui,
                at,
                rect.y + 4.0,
                label,
                if chosen { color } else { 0xbababa },
            );
        }
    }

    fn draw_bar(&self, ui: &mut Ui, (w, h): (f32, f32)) {
        let Some((top, thumb)) = self.thumb(h) else {
            return;
        };
        let x = Self::bar(w);
        let bottom = Self::bottom(h);
        ui.rect(x, LIST_TOP, 6.0, bottom - LIST_TOP, rgb(0), 0.0);
        ui.rect(x, top, 6.0, thumb, rgba(0x808080, 1.0), 0.0);
        ui.rect(x, top, 5.0, thumb - 1.0, rgba(0xc0c0c0, 1.0), 0.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE_427: (f32, f32) = (427.0, 240.0);
    const TITLE: f32 = 70.0;

    /// Oracle run 52172422578, `crosshair_always`: the axes take the crosshair's place without F3.
    #[test]
    fn axes_that_are_always_on_are_drawn_without_the_debug_screen() {
        let mut entries = Entries::default();
        assert!(!entries.any_always());
        entries.set(Entry::Crosshair, Show::Always);
        assert!(entries.on(Entry::Crosshair, false, false));
        assert!(entries.any_always());
    }

    #[test]
    fn the_screen_lies_where_the_real_one_does() {
        let screen = DebugOptionsScreen::new();
        let search = DebugOptionsScreen::search_box(SIZE_427.0, TITLE);
        assert_eq!(
            (search.x, search.y, search.w, search.h),
            (256.0, 8.0, 116.0, 20.0)
        );
        let [default, performance, done] = DebugOptionsScreen::buttons(SIZE_427);
        assert_eq!((default.x, performance.x, done.x), (55.0, 183.0, 311.0));
        assert_eq!(default.y, 214.0);
        let off = screen.choice(SIZE_427.0, 1, 0);
        assert_eq!((off.x, off.y), (206.0, 85.0));
        assert_eq!(DebugOptionsScreen::bar(SIZE_427.0), 396.0);
        assert_eq!(screen.thumb(SIZE_427.1), Some((61.0, 32.0)));
    }

    #[test]
    fn the_list_ends_where_the_real_one_does() {
        let mut screen = DebugOptionsScreen::new();
        screen.wheel(SIZE_427, -500);
        let last = screen.rows().len() - 1;
        assert_eq!(last, 40);
        assert_eq!(screen.row_y(last), 187.0);
        assert_eq!(screen.thumb(SIZE_427.1).map(|thumb| thumb.0), Some(175.0));
    }

    #[test]
    fn choices_and_profiles_are_clicked_and_kept() {
        let mut screen = DebugOptionsScreen::new();
        let mut entries = Entries::default();
        let mut press = |entries: &mut Entries, at| screen.press(at, SIZE_427, entries);
        press(&mut entries, (356.0, 93.0));
        assert_eq!(entries.get(Entry::Biome), Show::Always);
        assert!(entries.any_always() && entries.on(Entry::Biome, false, false));
        assert!(!entries.on(Entry::Biome, false, true));
        press(&mut entries, (296.0, 133.0));
        assert_eq!(entries.get(Entry::ChunkRenderStats), Show::InOverlay);
        assert!(entries.on(Entry::Fps, true, true) && !entries.on(Entry::Fps, false, true));
        assert_eq!(Entries::parse(&entries.to_json()), entries);
        press(&mut entries, (243.0, 223.0));
        assert_eq!(entries, Entries::of(Profile::Performance));
        assert_eq!(Entries::parse(&entries.to_json()), entries);
        press(&mut entries, (113.0, 223.0));
        assert_eq!(entries, Entries::default());
        assert_eq!(press(&mut entries, (341.0, 223.0)), OptionsAction::Done);
    }

    #[test]
    fn a_damaged_file_gives_the_default_profile() {
        for text in ["[]", "{}", r#"{"profile":7}"#, r#"{"custom":3}"#] {
            let saved = serde_json::from_str(text).unwrap();
            assert_eq!(Entries::parse(&saved), Entries::default(), "{text}");
        }
        let odd = json!({"custom": {"biome": "sometimes", "nothing": "alwaysOn"}});
        assert_eq!(Entries::parse(&odd).shows, [Show::Never; ENTRIES]);
    }

    /// `debug_search-chunk` and `debug_search-none`.
    #[test]
    fn the_search_keeps_matching_entries_and_drops_empty_sections() {
        let mut screen = DebugOptionsScreen::new();
        let mut typed = |text: &str| {
            for c in text.chars() {
                let c = c.to_string();
                screen.key(winit::keyboard::KeyCode::KeyA, Some(&c), Mods::default());
            }
            screen
                .rows()
                .into_iter()
                .map(|row| match row {
                    Row::Header(_, title) => title,
                    Row::Entry(entry) => entry.id(),
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(
            typed("chunk")[..6],
            [
                "Debug Screen Text",
                "chunk_generation_stats",
                "chunk_render_stats",
                "chunk_source_stats",
                "Debug Renderers",
                "chunk_borders",
            ]
        );
        assert!(typed("zzz").is_empty());
    }
}
