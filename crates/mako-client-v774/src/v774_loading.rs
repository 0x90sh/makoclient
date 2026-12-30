//! The loading screen the 1.21.11 client shows after Join Game and Respawn, until the chunks around
//! the player have arrived (the vanilla "Loading terrain..." screen, `multiplayer.downloadingTerrain`).
//!
//! The screen is only a cover: the player keeps simulating underneath, but sends only Client Tick End
//! each tick until the screen closes, and Player Loaded when it does (`LocalPlayer::begin_loading`),
//! as the real client does in the `1.21.11-dimension` traces.

use std::time::{Duration, Instant};

use mako_assets::Image;
use mako_render::{Ui, Weight, rgb, rgba};
use mako_world_v774::World;

use crate::v774_containers::{Background, ContainerTextures};
use crate::v774_frames::{self, Behind};
use crate::v774_options::Lang;
use crate::v774_player::LocalPlayer;

/// The longest the screen waits for the terrain after the server said it is on its way (game event
/// 13). Without that event the real client stays on the screen (recorded: `never` and
/// `no_wait_event` in `traces/1.21.11-server-play/loading.json`).
const TIMEOUT: Duration = Duration::from_secs(30);

/// How long the screen is up before the log says what is missing.
const OVERDUE: Duration = Duration::from_secs(10);

/// The game event "start waiting for level chunks".
pub const GAME_EVENT_WAIT_FOR_CHUNKS: u8 = 13;

const TITLE_SIZE: f32 = 8.0;
const WHITE: u32 = 0xffffff;
const SHADOW: u32 = 0x3f3f3f;

/// What the screen is drawn over. The real client picks it from the dimension the player comes
/// from or goes to: the Nether shows the portal texture, the End shows the end portal's starfield,
/// every other change shows the title panorama, blurred and darkened.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LoadingBackdrop {
    #[default]
    Plain,
    Nether,
    End,
}

impl LoadingBackdrop {
    /// The backdrop for a change into `dimension` (a name such as `minecraft:the_end`) from
    /// `from`. Either side being the Nether or the End picks that backdrop; the Nether wins when both
    /// (run 52109114121, `end_to_nether` and `nether_to_end`).
    pub fn for_change(from: Option<&str>, dimension: &str) -> Self {
        let involves = |name: &str| from == Some(name) || dimension == name;
        if involves("minecraft:the_nether") {
            Self::Nether
        } else if involves("minecraft:the_end") {
            Self::End
        } else {
            Self::Plain
        }
    }

    /// The mean colour of the real client's frame (854x480, measured outside the text), for a
    /// picture the game files lack.
    fn colour(self) -> u32 {
        match self {
            Self::End => 0x060f18,
            Self::Nether => 0x590cc0,
            Self::Plain => 0x201814,
        }
    }
}

/// The widest panorama face kept: the screen blurs it, so the full size is never seen.
const PANORAMA_SIZE: u32 = 256;

/// The panorama's faces at a size worth keeping in memory, or none for the placeholders the
/// client jar holds.
pub fn shrink_panorama(faces: [Image; 6]) -> Option<[Image; 6]> {
    if faces
        .iter()
        .any(|face| face.width < 16 || face.height != face.width)
    {
        return None;
    }
    Some(faces.map(|face| {
        let step = face.width / PANORAMA_SIZE;
        if step < 2 {
            return face;
        }
        let size = face.width / step;
        let mut rgba = Vec::with_capacity((size * size * 4) as usize);
        for y in 0..size {
            for x in 0..size {
                let mut sum = [0u32; 4];
                for row in y * step..(y + 1) * step {
                    let start = ((row * face.width + x * step) * 4) as usize;
                    for pixel in face.rgba[start..start + (step * 4) as usize]
                        .as_chunks::<4>()
                        .0
                    {
                        for (total, &value) in sum.iter_mut().zip(pixel) {
                            *total += u32::from(value);
                        }
                    }
                }
                rgba.extend(sum.map(|total| (total / (step * step)) as u8));
            }
        }
        Image {
            width: size,
            height: size,
            rgba,
        }
    }))
}

/// The line the screen shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Label {
    #[default]
    Terrain,
    /// Before the first Join Game, while the server configures the client.
    Joining,
    /// The same, for a player the server takes out of a world.
    Reconfiguring,
    /// The server sent the player to another one.
    Transferring,
}

impl Label {
    fn text(self) -> (&'static str, &'static str) {
        match self {
            Self::Terrain => ("multiplayer.downloadingTerrain", "Loading terrain..."),
            Self::Joining => ("connect.joining", "Joining world..."),
            Self::Reconfiguring => ("connect.reconfiguring", "Reconfiguring..."),
            Self::Transferring => ("connect.transferring", "Transferring to new server..."),
        }
    }
}

#[derive(Debug, Default)]
pub struct LoadingScreen {
    label: Label,
    since: Option<Instant>,
    waiting_since: Option<Instant>,
    /// Where the player is and whether nothing had to be built for that place when he came there.
    placed: Option<([f64; 3], bool)>,
    backdrop: LoadingBackdrop,
    /// The first time the screen opened; the panorama turns from there.
    turning_since: Option<Instant>,
    /// The log says once per screen what it waits for.
    told: bool,
}

impl LoadingScreen {
    /// A Join Game or a Respawn: the screen opens.
    pub fn begin(&mut self, now: Instant, backdrop: LoadingBackdrop) {
        self.since = Some(now);
        self.turning_since.get_or_insert(now);
        self.waiting_since = None;
        self.placed = None;
        self.told = false;
        self.backdrop = backdrop;
        self.label = Label::Terrain;
    }

    /// No world until the next Join Game: the screen stays open for the configuration.
    pub fn wait_for_server(&mut self, now: Instant, label: Label) {
        self.begin(now, LoadingBackdrop::Plain);
        self.label = label;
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

    /// Seconds the panorama has turned, while the screen is up over it.
    pub fn panorama_seconds(&self, now: Instant) -> Option<f64> {
        if !self.is_open() || self.backdrop != LoadingBackdrop::Plain {
            return None;
        }
        let since = self.turning_since?;
        Some(now.saturating_duration_since(since).as_secs_f64())
    }

    /// Whether the End's moving starfield lies behind the screen.
    pub fn shows_starfield(&self) -> bool {
        self.is_open() && self.backdrop == LoadingBackdrop::End
    }

    /// The frame of the portal texture to show while the screen is up over it, out of `frames`:
    /// the next one each tick (run 51052406522, `portal`: 50 frames in a row each equal one
    /// frame of the texture, stretched over the screen).
    pub fn portal_frame(&self, now: Instant, frames: usize) -> Option<usize> {
        if self.backdrop != LoadingBackdrop::Nether || frames == 0 {
            return None;
        }
        let shown = now.saturating_duration_since(self.since?);
        Some((shown.as_millis() / 50) as usize % frames)
    }

    pub fn is_open(&self) -> bool {
        self.since.is_some()
    }

    /// The server has put the player at `at`. Where the chunk is already in and its 16 block
    /// section has no blocks, nothing has to be built for it. Every new place is asked anew, but a
    /// chunk that comes under a player who stays where he is changes nothing (`placing.json` in
    /// `traces/1.21.11-network`).
    pub fn place(&mut self, world: &World, at: [f64; 3]) {
        if self.is_open() && self.placed.is_none_or(|(before, _)| before != at) {
            self.placed = Some((at, in_loaded_air(world, at)));
        }
    }

    /// A vehicle moves its rider behind the screen too, also in `boarding.json`.
    pub fn follow(&mut self, world: &World, at: [f64; 3]) {
        if self.placed.is_some() {
            self.place(world, at);
        }
    }

    /// Whether nothing around the player is missing any more. `built` says the column's meshes are
    /// ready; without a window there are none to wait for.
    pub fn terrain_in(
        &self,
        world: &World,
        local: &LocalPlayer,
        built: impl FnOnce(i32, i32) -> bool,
    ) -> bool {
        if !local.in_world() {
            return false;
        }
        let at = local.position();
        let (cx, cz) = ((at[0].floor() as i32) >> 4, (at[2].floor() as i32) >> 4);
        let bottom = f64::from(world.dimension.min_y);
        let outside = at[1] < bottom || at[1] >= bottom + f64::from(world.dimension.height);
        terrain_ready(local.is_dead(), outside, self.placed_in_air(), || {
            neighbours_loaded(cx, cz, |x, z| world.column(x, z).is_some()) && built(cx, cz)
        })
    }

    pub fn placed_in_air(&self) -> bool {
        self.placed.is_some_and(|(_, in_air)| in_air)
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

    /// What a server still owes a player who has stood before the screen for a while.
    pub fn overdue(&mut self, now: Instant) -> Option<&'static str> {
        let open = now.saturating_duration_since(self.since?);
        if self.told || self.label != Label::Terrain || open < OVERDUE {
            return None;
        }
        self.told = true;
        Some(match (self.placed, self.waiting_since) {
            (None, _) => "no position",
            (_, None) => "no word that chunks are coming (game event 13)",
            _ => "not all chunks around the player",
        })
    }

    /// `behind` says the renderer draws the panorama or the starfield under the interface,
    /// `labelled` that the line is not covered by another screen.
    pub fn draw(
        &self,
        ui: &mut Ui,
        lang: &Lang,
        art: &ContainerTextures,
        behind: bool,
        labelled: bool,
    ) {
        if !self.is_open() {
            return;
        }
        let (w, h) = ui.size();
        // The real screen shows no HUD and nothing else that was open.
        ui.discard();
        let texture = match self.backdrop {
            LoadingBackdrop::Nether => art.sheet(Background::NetherPortal),
            _ => None,
        };
        // Nothing opaque may lie over the panorama and the starfield.
        if !behind {
            ui.rect(0.0, 0.0, w, h, rgb(self.backdrop.colour()), 0.0);
        }
        if let Some(src) = texture {
            ui.sprite(0.0, 0.0, w, h, src, rgba(0xffffff, 1.0));
        } else if behind && self.backdrop == LoadingBackdrop::Plain {
            v774_frames::menu(ui, Behind::Title);
        }
        if !labelled {
            return;
        }
        let (key, english) = self.label.text();
        let text = lang.get(key).map_or(english, String::as_str);
        let width = ui.text_width(text, TITLE_SIZE, Weight::Regular);
        let x = (w / 2.0 - width / 2.0).floor();
        let y = match self.label {
            Label::Reconfiguring => (h / 2.0).floor() - 25.0,
            _ => (h / 2.0 - 50.0).floor(),
        };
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

/// The chunk at `at` is in and the 16 block section around it has no blocks.
fn in_loaded_air(world: &World, at: [f64; 3]) -> bool {
    let [x, y, z] = at.map(|v| v.floor() as i32);
    let (x0, y0, z0) = (x & !15, y & !15, z & !15);
    world.column(x >> 4, z >> 4).is_some()
        && (0..4096).all(|i| {
            let block = world.block(x0 + (i & 15), y0 + (i >> 8), z0 + ((i >> 4) & 15));
            block.is_none_or(|state| state == mako_world_v774::AIR)
        })
}

/// The eight chunk columns around `(cx, cz)` are in, which the real client needs to build the
/// player's section. The player's own column is not one of them (recorded: `square_join`,
/// `cross_join`, `square_late`, `centre_late` in `traces/1.21.11-server-play/loading_chunks.json`).
pub fn neighbours_loaded(cx: i32, cz: i32, loaded: impl Fn(i32, i32) -> bool) -> bool {
    (-1..=1)
        .flat_map(|dx| (-1..=1).map(move |dz| (dx, dz)))
        .filter(|&offset| offset != (0, 0))
        .all(|(dx, dz)| loaded(cx.saturating_add(dx), cz.saturating_add(dz)))
}

/// Whether the screen has nothing left to wait for. A dead player waits for no chunk (the real
/// client shows the death screen at once, also with none sent: `dead_join`, `dead_no_chunk`,
/// `dead_late_health` in `scenarios/1.21.11-server-play/loading_dead.json`), nor does one above or
/// below the world or placed in air. A spectator inside blocks waits like anyone
/// (`spectator_blocks`, `spectator_blocks_alone`).
pub fn terrain_ready(
    dead: bool,
    outside_world: bool,
    placed_in_air: bool,
    built_around: impl FnOnce() -> bool,
) -> bool {
    dead || outside_world || placed_in_air || built_around()
}

#[cfg(test)]
mod tests {
    use mako_world_v774::{Column, Dimension};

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
    fn the_portal_shows_one_frame_a_tick_and_wraps() {
        let start = Instant::now();
        let mut screen = LoadingScreen::default();
        screen.begin(start, LoadingBackdrop::Nether);
        assert_eq!(screen.portal_frame(start, 32), Some(0));
        assert_eq!(
            screen.portal_frame(start + Duration::from_millis(99), 32),
            Some(1)
        );
        assert_eq!(
            screen.portal_frame(start + Duration::from_millis(1600), 32),
            Some(0)
        );
        screen.begin(start, LoadingBackdrop::Plain);
        assert_eq!(screen.portal_frame(start, 32), None);
    }

    #[test]
    fn a_dead_player_waits_for_no_chunk() {
        assert!(terrain_ready(true, false, false, || false));
        assert!(terrain_ready(false, true, false, || false));
        assert!(terrain_ready(false, false, true, || false));
        assert!(!terrain_ready(false, false, false, || false));
        assert!(terrain_ready(false, false, false, || true));
    }

    #[test]
    fn the_screen_needs_the_eight_columns_around_the_player() {
        let square = |x: i32, z: i32| x.abs() <= 1 && z.abs() <= 1;
        assert!(neighbours_loaded(0, 0, square));
        assert!(neighbours_loaded(0, 0, |x, z| square(x, z) && (x, z) != (0, 0)));
        assert!(!neighbours_loaded(0, 0, |x, z| square(x, z) && x.abs() + z.abs() <= 1));
        assert!(!neighbours_loaded(1, 0, square));
    }

    #[test]
    fn a_place_counts_as_air_by_what_is_loaded_when_the_player_comes_there() {
        let nothing = World::new(Dimension::OVERWORLD);
        let mut air = World::new(Dimension::OVERWORLD);
        let column = Column {
            sections: Vec::new(),
            biomes: Vec::new(),
            sky_light: Vec::new(),
            block_light: Vec::new(),
            block_entities: Default::default(),
        };
        air.insert_column(-1, 0, column);
        let at = [-0.5, 70.0, 0.5];
        let mut screen = LoadingScreen::default();
        screen.place(&air, at);
        assert!(!screen.placed_in_air());
        screen.begin(Instant::now(), LoadingBackdrop::Plain);
        screen.follow(&air, at);
        assert!(!screen.placed_in_air());
        screen.place(&nothing, at);
        screen.place(&air, at);
        screen.follow(&air, at);
        assert!(!screen.placed_in_air());
        screen.follow(&air, [-0.5, 69.96, 0.5]);
        assert!(screen.placed_in_air());
        screen.begin(Instant::now(), LoadingBackdrop::Plain);
        screen.place(&air, at);
        assert!(screen.placed_in_air());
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
            LoadingBackdrop::Nether
        );
        assert_eq!(
            change(Some("minecraft:the_end"), "minecraft:the_nether"),
            LoadingBackdrop::Nether
        );
        assert_eq!(change(Some("custom:a"), "custom:b"), LoadingBackdrop::Plain);
    }

    #[test]
    fn a_screen_that_stays_says_once_what_is_missing() {
        let start = Instant::now();
        let late = start + OVERDUE;
        let mut screen = LoadingScreen::default();
        assert_eq!(screen.overdue(late), None);
        screen.begin(start, LoadingBackdrop::Plain);
        assert_eq!(screen.overdue(start), None);
        assert_eq!(screen.overdue(late), Some("no position"));
        assert_eq!(screen.overdue(late), None);
        screen.begin(start, LoadingBackdrop::Plain);
        screen.placed = Some(([0.5; 3], false));
        let missing = screen.overdue(late).unwrap();
        assert!(missing.contains("game event 13"));
        screen.begin(start, LoadingBackdrop::Plain);
        screen.placed = Some(([0.5; 3], false));
        screen.chunks_coming(start);
        assert!(screen.overdue(late).unwrap().contains("not all chunks"));
        screen.wait_for_server(start, Label::Joining);
        assert_eq!(screen.overdue(late), None);
    }

    #[test]
    fn drawing_open_and_closed_works() {
        let mut screen = LoadingScreen::default();
        let mut ui = Ui::new();
        ui.begin(854, 480, 2.0);
        screen.draw(
            &mut ui,
            &Lang::new(),
            &ContainerTextures::empty(),
            false,
            true,
        );
        screen.begin(Instant::now(), LoadingBackdrop::Nether);
        screen.draw(
            &mut ui,
            &Lang::new(),
            &ContainerTextures::empty(),
            false,
            true,
        );
    }
}
