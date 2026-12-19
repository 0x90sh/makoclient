//! The loading screen the 1.21.11 client shows after Join Game and Respawn, until the chunks around
//! the player have arrived (the vanilla "Loading terrain..." screen, `multiplayer.downloadingTerrain`).
//!
//! The screen is only a cover: the client keeps ticking underneath, as the grim routes need, because
//! a vanilla server expects Client Tick End and movement packets from the moment it places the
//! player.

use std::time::{Duration, Instant};

use mako_render::{Ui, Weight, rgb};

use crate::v774_options::Lang;

/// The longest the screen stays when the terrain never comes (a server that sends no chunks).
const TIMEOUT: Duration = Duration::from_secs(30);

const TITLE_SIZE: f32 = 8.0;
const WHITE: u32 = 0xffffff;

#[derive(Debug, Default)]
pub struct LoadingScreen {
    since: Option<Instant>,
}

impl LoadingScreen {
    /// A Join Game or a Respawn: the screen opens.
    pub fn begin(&mut self, now: Instant) {
        self.since = Some(now);
    }

    pub fn is_open(&self) -> bool {
        self.since.is_some()
    }

    /// Closes the screen when the terrain around the player is in, or after the timeout. Returns
    /// how long it was open when it closes this call.
    pub fn update(&mut self, now: Instant, terrain_ready: bool) -> Option<Duration> {
        let since = self.since?;
        let open = now.saturating_duration_since(since);
        if terrain_ready || open >= TIMEOUT {
            self.since = None;
            return Some(open);
        }
        None
    }

    pub fn draw(&self, ui: &mut Ui, lang: &Lang) {
        if !self.is_open() {
            return;
        }
        let (w, h) = ui.size();
        let text = lang
            .get("multiplayer.downloadingTerrain")
            .map_or("Loading terrain...", String::as_str);
        let width = ui.text_width(text, TITLE_SIZE, Weight::Regular);
        ui.text(
            (w / 2.0 - width / 2.0).floor(),
            (h / 2.0 - 50.0).floor(),
            text,
            TITLE_SIZE,
            Weight::Regular,
            rgb(WHITE),
        );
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
        screen.begin(start);
        assert!(screen.is_open());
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
        screen.begin(start);
        assert_eq!(
            screen.update(start + TIMEOUT - Duration::from_millis(1), false),
            None
        );
        assert_eq!(screen.update(start + TIMEOUT, false), Some(TIMEOUT));
    }

    #[test]
    fn a_second_respawn_restarts_the_clock() {
        let start = Instant::now();
        let mut screen = LoadingScreen::default();
        screen.begin(start);
        screen.begin(start + Duration::from_secs(20));
        assert_eq!(screen.update(start + Duration::from_secs(40), false), None);
    }

    #[test]
    fn drawing_open_and_closed_works() {
        let mut screen = LoadingScreen::default();
        let mut ui = Ui::new();
        ui.begin(854, 480, 2.0);
        screen.draw(&mut ui, &Lang::new());
        screen.begin(Instant::now());
        screen.draw(&mut ui, &Lang::new());
    }
}
