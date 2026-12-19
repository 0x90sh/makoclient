// Pause menu for the windowed 1.21.11 client: Esc opens it, with Back to Game,
// Options and Save and Quit. Options... opens the vanilla 1.21.11 options
// screens (`v774_options`); the caller applies an option as soon as it
// changes and saves options.txt when a page closes.
//
// Layout follows the vanilla game menu: 200 x 20 buttons in a centred column.

use mako_render::{Ui, Weight, rgb, rgba};
use winit::event::MouseButton;
use winit::keyboard::KeyCode;

use crate::game_options::GameOptions;
use crate::v774_options::{Lang, OptionsScreen, Outcome, Page as OptionsPage, draw_button};
use crate::widgets::Rect;

const TITLE_SIZE: f32 = 8.0;
/// A full row is 204 wide: two 98 wide buttons and an 8 wide gap (measured on the real frame).
const BUTTON_W: f32 = 204.0;
const BUTTON_H: f32 = 20.0;
const HALF_W: f32 = 98.0;
const COLUMN_GAP: f32 = 8.0;
const ROW_STEP: f32 = 24.0;
/// The title's top, measured on the real 1.21.11 Game Menu (oracle `screen_pause`).
const TITLE_Y: f32 = 40.0;
/// Black laid over the blurred world (alpha at the top, middle and bottom row of the window).
const SHADE_TOP: f32 = 0.58;
const SHADE_MIDDLE: f32 = 0.38;
const SHADE_BOTTOM: f32 = 0.62;

const WHITE: u32 = 0xffffff;
const TEXT: u32 = 0xe0e0e0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Page {
    #[default]
    Closed,
    Main,
    Options,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Widget {
    Resume,
    Advancements,
    Statistics,
    Feedback,
    Bugs,
    Options,
    OpenToLan,
    ServerLinks,
    PlayerReporting,
    Quit,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PauseAction {
    None,
    Resume,
    Quit,
    /// The Advancements button.
    Advancements,
    /// The Server Links button (only shown when the server sent links).
    ServerLinks,
    /// An option changed; apply it now. `save` is set when a page closed.
    Options {
        save: bool,
    },
    /// Resource Packs... was pressed in Options.
    Packs,
}

impl From<Outcome> for PauseAction {
    fn from(outcome: Outcome) -> Self {
        match outcome {
            Outcome::None => Self::None,
            Outcome::Changed => Self::Options { save: false },
            Outcome::Saved | Outcome::Exit => Self::Options { save: true },
            Outcome::Packs => Self::Packs,
        }
    }
}

#[derive(Debug, Default)]
pub struct Pause {
    page: Page,
    singleplayer: bool,
    /// The server sent links: the menu shows a Server Links button.
    has_links: bool,
    options: OptionsScreen,
}

impl Pause {
    pub fn new(singleplayer: bool) -> Self {
        Self {
            singleplayer,
            ..Self::default()
        }
    }

    pub fn set_singleplayer(&mut self, singleplayer: bool) {
        self.singleplayer = singleplayer;
    }

    /// The 1.21.11 translations the menus show.
    pub fn set_language(&mut self, lang: Lang) {
        self.options.set_language(lang);
    }

    /// The renderer should blur the world behind this screen (Menu Background Blurriness).
    pub fn wants_blur(&self) -> bool {
        self.is_open()
    }

    pub fn is_open(&self) -> bool {
        self.page != Page::Closed
    }

    pub fn set_links(&mut self, has_links: bool) {
        self.has_links = has_links;
    }

    pub fn open(&mut self) {
        self.page = Page::Main;
        self.options.release();
    }

    /// The screenshot harness: shows an options page (`options`, `chat_options`, `language`,
    /// `controls`, `keybinds`) straight from the pause menu; `pause` stays on the main page.
    #[cfg(feature = "dev")]
    pub fn open_page_for_shot(&mut self, name: &str, options: &GameOptions) {
        let page = match name {
            "options" => OptionsPage::Options,
            "chat_options" => OptionsPage::Chat,
            "language" => OptionsPage::Language,
            "controls" => OptionsPage::Controls,
            "keybinds" => OptionsPage::KeyBinds,
            _ => return,
        };
        self.page = Page::Options;
        self.options.open(page, options);
    }

    pub fn close(&mut self) {
        self.page = Page::Closed;
        self.options.release();
    }

    /// A key press while the menu is open: Esc goes back one page (the main
    /// page resumes); on the Key Binds page a waiting bind takes the key.
    pub fn key(&mut self, code: KeyCode, options: &mut GameOptions) -> PauseAction {
        match self.page {
            Page::Closed => PauseAction::None,
            Page::Main if code == KeyCode::Escape => {
                self.close();
                PauseAction::Resume
            }
            Page::Main => PauseAction::None,
            Page::Options => self.options_outcome(|screen| screen.key(code, options)),
        }
    }

    /// Esc on an open menu.
    pub fn escape(&mut self, options: &mut GameOptions) -> PauseAction {
        self.key(KeyCode::Escape, options)
    }

    fn options_outcome(&mut self, run: impl FnOnce(&mut OptionsScreen) -> Outcome) -> PauseAction {
        let outcome = run(&mut self.options);
        if outcome == Outcome::Exit {
            self.page = Page::Main;
        }
        outcome.into()
    }

    /// The buttons as the real 1.21.11 Game Menu lays them out: a full width Back to Game, then
    /// rows of two 98 wide buttons 8 apart, then a full width Save and Quit.
    fn widgets(&self, (w, h): (f32, f32)) -> Vec<(Widget, Rect)> {
        let centre = (w / 2.0).floor();
        let top = (h / 4.0).floor() + 8.0;
        let full = |row: f32| {
            Rect::new(
                centre - BUTTON_W / 2.0,
                top + row * ROW_STEP,
                BUTTON_W,
                BUTTON_H,
            )
        };
        let half = |row: f32, column: f32| {
            Rect::new(
                centre - BUTTON_W / 2.0 + column * (HALF_W + COLUMN_GAP),
                top + row * ROW_STEP,
                HALF_W,
                BUTTON_H,
            )
        };
        // Rows measured on the real frames (oracle pack server mode, scenarios `links_play` and
        // `links_none`): with server links the second row is Feedback... and Server Links...;
        // a server menu always ends with Options and Player Reporting.
        let mut out = vec![
            (Widget::Resume, full(0.0)),
            (Widget::Advancements, half(1.0, 0.0)),
            (Widget::Statistics, half(1.0, 1.0)),
            (Widget::Feedback, half(2.0, 0.0)),
            (
                if self.has_links {
                    Widget::ServerLinks
                } else {
                    Widget::Bugs
                },
                half(2.0, 1.0),
            ),
            (Widget::Options, half(3.0, 0.0)),
        ];
        if self.singleplayer {
            out.push((Widget::OpenToLan, half(3.0, 1.0)));
        } else {
            out.push((Widget::PlayerReporting, half(3.0, 1.0)));
        }
        out.push((Widget::Quit, full(4.0)));
        out
    }

    /// Mouse button press at `cursor` (GUI units) on a window of `size` (GUI units).
    pub fn press(
        &mut self,
        button: MouseButton,
        cursor: (f32, f32),
        size: (f32, f32),
        options: &mut GameOptions,
    ) -> PauseAction {
        match self.page {
            Page::Closed => PauseAction::None,
            Page::Options => {
                self.options_outcome(|screen| screen.press(button, cursor, size, options))
            }
            Page::Main => {
                if button != MouseButton::Left {
                    return PauseAction::None;
                }
                let Some((widget, _)) = self
                    .widgets(size)
                    .into_iter()
                    .find(|(_, rect)| rect.contains(cursor))
                else {
                    return PauseAction::None;
                };
                match widget {
                    Widget::Resume => {
                        self.close();
                        PauseAction::Resume
                    }
                    Widget::Options => {
                        self.page = Page::Options;
                        self.options.open(OptionsPage::Options, options);
                        PauseAction::None
                    }
                    Widget::Advancements => {
                        self.close();
                        PauseAction::Advancements
                    }
                    Widget::ServerLinks => {
                        self.close();
                        PauseAction::ServerLinks
                    }
                    Widget::Quit => PauseAction::Quit,
                    // Not built yet: the buttons are drawn like the real menu, pressing does nothing.
                    Widget::Statistics
                    | Widget::Feedback
                    | Widget::Bugs
                    | Widget::OpenToLan
                    | Widget::PlayerReporting => PauseAction::None,
                }
            }
        }
    }

    pub fn drag(
        &mut self,
        cursor: (f32, f32),
        size: (f32, f32),
        options: &mut GameOptions,
    ) -> PauseAction {
        if self.page != Page::Options {
            return PauseAction::None;
        }
        self.options.drag(cursor, size, options).into()
    }

    pub fn release(&mut self) {
        self.options.release();
    }

    pub fn scroll(&mut self, notches: i32, size: (f32, f32)) {
        if self.page == Page::Options {
            self.options.scroll(notches, size);
        }
    }

    /// The darkening laid over the blurred world, shared with the other menu screens.
    pub fn draw_shade(ui: &mut Ui) {
        let (w, h) = ui.size();
        let middle = (h / 2.0).floor();
        ui.gradient_rect(
            (0.0, 0.0, w, middle),
            (rgba(0, SHADE_TOP), rgba(0, SHADE_MIDDLE)),
            0.0,
        );
        ui.gradient_rect(
            (0.0, middle, w, h - middle),
            (rgba(0, SHADE_MIDDLE), rgba(0, SHADE_BOTTOM)),
            0.0,
        );
    }

    pub fn draw(&mut self, ui: &mut Ui, cursor: (f32, f32), options: &GameOptions) {
        if !self.is_open() {
            return;
        }
        let (w, h) = ui.size();
        // The world behind is blurred by the renderer (`wants_blur`). What the real menu leaves of
        // it, measured by row on the real Game Menu frame: black at 58 % at the top, 38 % in the
        // middle, 62 % at the bottom edge.
        let middle = (h / 2.0).floor();
        ui.gradient_rect(
            (0.0, 0.0, w, middle),
            (rgba(0, SHADE_TOP), rgba(0, SHADE_MIDDLE)),
            0.0,
        );
        ui.gradient_rect(
            (0.0, middle, w, h - middle),
            (rgba(0, SHADE_MIDDLE), rgba(0, SHADE_BOTTOM)),
            0.0,
        );
        if self.page == Page::Options {
            self.options.draw(ui, cursor, options);
            return;
        }
        let title = self.options.tr("menu.game", "Game Menu");
        let title_w = ui.text_width(title, TITLE_SIZE, Weight::Regular);
        ui.text(
            (w / 2.0 - title_w / 2.0).floor(),
            TITLE_Y,
            title,
            TITLE_SIZE,
            Weight::Regular,
            rgb(WHITE),
        );
        for (widget, rect) in self.widgets((w, h)) {
            let hover = rect.contains(cursor);
            let label = match widget {
                Widget::Resume => self.options.tr("menu.returnToGame", "Back to Game"),
                Widget::Advancements => self.options.tr("gui.advancements", "Advancements"),
                Widget::Statistics => self.options.tr("gui.stats", "Statistics"),
                Widget::Feedback if self.has_links => {
                    self.options.tr("menu.feedback", "Feedback...")
                }
                Widget::Feedback => self.options.tr("menu.sendFeedback", "Give Feedback"),
                Widget::Bugs => self.options.tr("menu.reportBugs", "Report Bugs"),
                Widget::OpenToLan => self.options.tr("menu.shareToLan", "Open to LAN"),
                Widget::Options => self.options.tr("menu.options", "Options..."),
                Widget::ServerLinks => self.options.tr("menu.server_links", "Server Links..."),
                Widget::PlayerReporting => {
                    self.options.tr("menu.playerReporting", "Player Reporting")
                }
                Widget::Quit if self.singleplayer => self
                    .options
                    .tr("menu.returnToMenu", "Save and Quit to Title"),
                Widget::Quit => self.options.tr("menu.disconnect", "Disconnect"),
            };
            draw_button(ui, rect, label, true, hover, TEXT);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: (f32, f32) = (427.0, 240.0);

    fn centre(pause: &Pause, widget: Widget) -> (f32, f32) {
        let (_, rect) = pause
            .widgets(SIZE)
            .into_iter()
            .find(|(w, _)| *w == widget)
            .unwrap();
        (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0)
    }

    /// (widget, x, y, w) of the real 1.21.11 Game Menu on a server, 427 x 240 GUI (oracle pack
    /// server mode: `links_none` has no server links, `links_play` has some).
    #[test]
    fn server_menu_rows_are_the_real_ones() {
        let mut pause = Pause::new(false);
        let rows = |pause: &Pause| -> Vec<(Widget, f32, f32, f32)> {
            pause
                .widgets(SIZE)
                .into_iter()
                .map(|(widget, r)| (widget, r.x, r.y, r.w))
                .collect()
        };
        assert_eq!(
            rows(&pause),
            [
                (Widget::Resume, 111.0, 68.0, 204.0),
                (Widget::Advancements, 111.0, 92.0, 98.0),
                (Widget::Statistics, 217.0, 92.0, 98.0),
                (Widget::Feedback, 111.0, 116.0, 98.0),
                (Widget::Bugs, 217.0, 116.0, 98.0),
                (Widget::Options, 111.0, 140.0, 98.0),
                (Widget::PlayerReporting, 217.0, 140.0, 98.0),
                (Widget::Quit, 111.0, 164.0, 204.0),
            ]
        );
        pause.set_links(true);
        let linked = rows(&pause);
        assert_eq!(linked[4], (Widget::ServerLinks, 217.0, 116.0, 98.0));
        assert_eq!(linked.len(), 8);
    }

    #[test]
    fn escape_opens_nothing_when_closed_and_resumes_from_the_main_page() {
        let mut options = GameOptions::default();
        let mut pause = Pause::default();
        assert_eq!(pause.escape(&mut options), PauseAction::None);
        pause.open();
        assert!(pause.is_open());
        assert_eq!(pause.escape(&mut options), PauseAction::Resume);
        assert!(!pause.is_open());
    }

    #[test]
    fn buttons_resume_open_options_and_quit() {
        let mut options = GameOptions::default();
        let mut pause = Pause::default();
        pause.open();
        let left = MouseButton::Left;
        let at = centre(&pause, Widget::Options);
        assert_eq!(pause.press(left, at, SIZE, &mut options), PauseAction::None);
        assert_eq!(pause.page, Page::Options);
        assert_eq!(
            pause.escape(&mut options),
            PauseAction::Options { save: true }
        );
        assert_eq!(pause.page, Page::Main);
        let at = centre(&pause, Widget::Quit);
        assert_eq!(pause.press(left, at, SIZE, &mut options), PauseAction::Quit);
        let at = centre(&pause, Widget::Resume);
        assert_eq!(
            pause.press(left, at, SIZE, &mut options),
            PauseAction::Resume
        );
        assert!(!pause.is_open());
    }

    #[test]
    fn drawing_the_menu_and_the_options_page_works() {
        let options = GameOptions::default();
        let mut pause = Pause::new(true);
        pause.open();
        let mut ui = Ui::new();
        ui.begin(1280, 720, 3.0);
        pause.draw(&mut ui, (0.0, 0.0), &options);
        pause.page = Page::Options;
        pause.draw(&mut ui, (0.0, 0.0), &options);
    }
}
