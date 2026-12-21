//! The loading screen the 1.21.11 client shows after Join Game and Respawn, until the chunks around
//! the player have arrived (the vanilla "Loading terrain..." screen, `multiplayer.downloadingTerrain`).
//!
//! The screen is only a cover: the player keeps simulating underneath, but sends only Client Tick End
//! each tick until the screen closes, and Player Loaded when it does (`LocalPlayer::begin_loading`),
//! as the real client does in the `1.21.11-dimension` traces.

use std::time::{Duration, Instant};

use mako_render::{Ui, Weight, rgb};

use crate::v774_options::Lang;

/// The longest the screen waits for the terrain after the server said it is on its way (game event
/// 13). Without that event the real client stays on the screen (recorded: `never` and
/// `no_wait_event` in `traces/1.21.11-server-play/loading.json`).
const TIMEOUT: Duration = Duration::from_secs(30);

const TITLE_SIZE: f32 = 8.0;
const WHITE: u32 = 0xffffff;
const SHADOW: u32 = 0x3f3f3f;

/// What the screen is drawn over. The real client picks it from the dimension the player comes
/// from or goes to: the Nether shows the portal texture, the End shows the end portal's starfield,
/// every other change shows the plain menu background.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LoadingBackdrop {
    #[default]
    Plain,
    Nether,
    End,
}

impl LoadingBackdrop {
    /// The backdrop for a change into `dimension` (a name such as `minecraft:the_end`) from
    /// `from`. Either side being the Nether or the End picks that backdrop; the End wins when both.
    pub fn for_change(from: Option<&str>, dimension: &str) -> Self {
        let involves = |name: &str| from == Some(name) || dimension == name;
        if involves("minecraft:the_end") {
            Self::End
        } else if involves("minecraft:the_nether") {
            Self::Nether
        } else {
            Self::Plain
        }
    }

    /// The mean colour of the real client's frame (854x480, measured outside the text): the
    /// portal textures move, so the flat colour stands in for them.
    fn colour(self) -> u32 {
        match self {
            Self::End => 0x060f18,
            Self::Nether => 0x590cc0,
            Self::Plain => 0x201814,
        }
    }
}

#[derive(Debug, Default)]
pub struct LoadingScreen {
    since: Option<Instant>,
    waiting_since: Option<Instant>,
    backdrop: LoadingBackdrop,
}

impl LoadingScreen {
    /// A Join Game or a Respawn: the screen opens.
    pub fn begin(&mut self, now: Instant, backdrop: LoadingBackdrop) {
        self.since = Some(now);
        self.waiting_since = None;
        self.backdrop = backdrop;
    }

    /// Game event 13, "start waiting for level chunks".
    pub fn chunks_coming(&mut self, now: Instant) {
        if self.is_open() {
            self.waiting_since.get_or_insert(now);
        }
    }

    pub fn backdrop(&self) -> LoadingBackdrop {
        self.backdrop
    }

    pub fn is_open(&self) -> bool {
        self.since.is_some()
    }

    /// Once the server has said the chunks are coming, closes the screen when `ready` (the terrain
    /// around the player is in, the player is dead or outside the world) or after the timeout.
    /// Returns how long it was open when it closes this call.
    pub fn update(&mut self, now: Instant, ready: bool) -> Option<Duration> {
        let since = self.since?;
        let waiting = now.saturating_duration_since(self.waiting_since?);
        if ready || waiting >= TIMEOUT {
            self.since = None;
            return Some(now.saturating_duration_since(since));
        }
        None
    }

    pub fn draw(&self, ui: &mut Ui, lang: &Lang) {
        if !self.is_open() {
            return;
        }
        let (w, h) = ui.size();
        ui.rect(0.0, 0.0, w, h, rgb(self.backdrop.colour()), 0.0);
        let text = lang
            .get("multiplayer.downloadingTerrain")
            .map_or("Loading terrain...", String::as_str);
        let width = ui.text_width(text, TITLE_SIZE, Weight::Regular);
        let x = (w / 2.0 - width / 2.0).floor();
        let y = (h / 2.0 - 50.0).floor();
        // The real screen's line has the usual one pixel drop shadow.
        for (dx, colour) in [(1.0, SHADOW), (0.0, WHITE)] {
            ui.text(
                x + dx,
                y + dx,
                text,
                TITLE_SIZE,
                Weight::Regular,
                rgb(colour),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_screen_stays_until_the_terrain_is_in() {
        let start = Instant::now();
        let mut screen = LoadingScreen::default();
        assert!(!screen.is_open());
        assert_eq!(screen.update(start, true), None);
        screen.begin(start, LoadingBackdrop::Plain);
        assert!(screen.is_open());
        assert_eq!(screen.update(start, true), None);
        screen.chunks_coming(start);
        assert_eq!(
            screen.update(start + Duration::from_millis(100), false),
            None
        );
        assert!(screen.is_open());
        let closed = screen.update(start + Duration::from_millis(250), true);
        assert_eq!(closed, Some(Duration::from_millis(250)));
        assert!(!screen.is_open());
    }

    #[test]
    fn the_screen_gives_up_after_the_timeout() {
        let start = Instant::now();
        let mut screen = LoadingScreen::default();
        screen.begin(start, LoadingBackdrop::Plain);
        assert_eq!(screen.update(start + TIMEOUT * 2, false), None);
        screen.chunks_coming(start + TIMEOUT * 2);
        assert_eq!(
            screen.update(start + TIMEOUT * 3 - Duration::from_millis(1), false),
            None
        );
        assert_eq!(screen.update(start + TIMEOUT * 3, false), Some(TIMEOUT * 3));
    }

    #[test]
    fn a_second_respawn_restarts_the_clock() {
        let start = Instant::now();
        let mut screen = LoadingScreen::default();
        screen.begin(start, LoadingBackdrop::Plain);
        screen.chunks_coming(start);
        screen.begin(start + Duration::from_secs(20), LoadingBackdrop::End);
        screen.chunks_coming(start + Duration::from_secs(20));
        assert_eq!(screen.update(start + Duration::from_secs(40), false), None);
    }

    #[test]
    fn the_backdrop_follows_the_dimensions_of_the_change() {
        let change = LoadingBackdrop::for_change;
        assert_eq!(change(None, "minecraft:overworld"), LoadingBackdrop::Plain);
        assert_eq!(
            change(Some("minecraft:overworld"), "minecraft:the_end"),
            LoadingBackdrop::End
        );
        assert_eq!(
            change(Some("minecraft:the_end"), "minecraft:overworld"),
            LoadingBackdrop::End
        );
        assert_eq!(
            change(Some("minecraft:overworld"), "minecraft:the_nether"),
            LoadingBackdrop::Nether
        );
        assert_eq!(
            change(Some("minecraft:the_nether"), "minecraft:the_end"),
            LoadingBackdrop::End
        );
        assert_eq!(change(Some("custom:a"), "custom:b"), LoadingBackdrop::Plain);
    }

    #[test]
    fn drawing_open_and_closed_works() {
        let mut screen = LoadingScreen::default();
        let mut ui = Ui::new();
        ui.begin(854, 480, 2.0);
        screen.draw(&mut ui, &Lang::new());
        screen.begin(Instant::now(), LoadingBackdrop::Nether);
        screen.draw(&mut ui, &Lang::new());
    }
}
