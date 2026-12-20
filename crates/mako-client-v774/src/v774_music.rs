//! Background music of the 1.21.11 game: which track the place asks for, the
//! timers between tracks, the fade of the music volume and the toast that
//! names the track.

use mako_audio::{Frequency, Track, TrackMusic};
use mako_particles::Rng;
use mako_render::{Ui, Weight, rgb, rgba};
use std::collections::HashMap;
use std::time::{Duration, Instant};

use crate::v774_sounds::Sounds;

const TICK_SECONDS: f32 = 0.05;
const MAX_TICKS_PER_FRAME: u32 = 5;
const TOAST_SECONDS: u64 = 5;
const TOAST_HEIGHT: f32 = 30.0;
const TOAST_PAD: f32 = 30.0;
const TOAST_TAIL: f32 = 7.0;
const TOAST_TEXT_SIZE: f32 = 8.0;
const TOAST_MODE_PAUSE: i32 = 1;
const TOAST_MODE_ALWAYS: i32 = 2;
const WATER_BIOMES: [&str; 12] = [
    "ocean",
    "deep_ocean",
    "cold_ocean",
    "deep_cold_ocean",
    "lukewarm_ocean",
    "deep_lukewarm_ocean",
    "warm_ocean",
    "river",
    "frozen_river",
    "beach",
    "stony_shore",
    "snowy_beach",
];
pub const BOSS_MUSIC_FLAG: u8 = 0x02;

/// What the game knows when it picks a track.
#[derive(Debug, Clone, Copy, Default)]
pub struct Situation<'a> {
    pub in_world: bool,
    /// The level is the End dimension (the End biomes elsewhere play the usual music).
    pub in_end: bool,
    pub creative: bool,
    pub eyes_in_water: bool,
    pub boss_music: bool,
    pub biome: Option<&'a str>,
}

/// The track and the music volume the place asks for, `None` for silence.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Wanted {
    pub track: Track,
    pub gain: f32,
}

fn biome_track(name: &str) -> Option<&'static str> {
    Some(match name {
        "forest" | "birch_forest" | "old_growth_birch_forest" | "dark_forest" => {
            "music.overworld.forest"
        }
        "flower_forest" => "music.overworld.flower_forest",
        "old_growth_pine_taiga" | "old_growth_spruce_taiga" => "music.overworld.old_growth_taiga",
        "swamp" | "mangrove_swamp" => "music.overworld.swamp",
        "jungle" => "music.overworld.jungle",
        "sparse_jungle" => "music.overworld.sparse_jungle",
        "bamboo_jungle" => "music.overworld.bamboo_jungle",
        "desert" => "music.overworld.desert",
        "badlands" | "eroded_badlands" | "wooded_badlands" => "music.overworld.badlands",
        "meadow" => "music.overworld.meadow",
        "cherry_grove" => "music.overworld.cherry_grove",
        "grove" => "music.overworld.grove",
        "snowy_slopes" => "music.overworld.snowy_slopes",
        "frozen_peaks" => "music.overworld.frozen_peaks",
        "jagged_peaks" => "music.overworld.jagged_peaks",
        "stony_peaks" => "music.overworld.stony_peaks",
        "lush_caves" => "music.overworld.lush_caves",
        "dripstone_caves" => "music.overworld.dripstone_caves",
        "deep_dark" => "music.overworld.deep_dark",
        "nether_wastes" => "music.nether.nether_wastes",
        "crimson_forest" => "music.nether.crimson_forest",
        "warped_forest" => "music.nether.warped_forest",
        "soul_sand_valley" => "music.nether.soul_sand_valley",
        "basalt_deltas" => "music.nether.basalt_deltas",
        _ => return None,
    })
}

fn short(biome: &str) -> &str {
    biome.strip_prefix("minecraft:").unwrap_or(biome)
}

/// The track for a situation, first match wins.
pub fn choose(situation: &Situation<'_>) -> Option<Wanted> {
    let full = |track| Some(Wanted { track, gain: 1.0 });
    if !situation.in_world {
        return full(Track::MENU);
    }
    let biome = situation.biome.map(short).unwrap_or_default();
    if situation.in_end && situation.boss_music {
        return full(Track::DRAGON);
    }
    if situation.in_end {
        return full(Track::END);
    }
    if biome == "pale_garden" {
        return None;
    }
    if let Some(event) = biome_track(biome) {
        return full(Track::biome(event));
    }
    if situation.eyes_in_water && WATER_BIOMES.contains(&biome) {
        return full(Track::UNDERWATER);
    }
    if situation.creative {
        return full(Track::CREATIVE);
    }
    full(Track::GAME)
}

/// The music volume of the biome: the pale garden is silent.
pub fn target_gain(situation: &Situation<'_>) -> f32 {
    if situation.in_world && situation.biome.map(short) == Some("pale_garden") {
        0.0
    } else {
        1.0
    }
}

struct Toast {
    text: String,
    until: Instant,
}

pub struct Music {
    manager: TrackMusic,
    rng: Rng,
    clock: f32,
    toast: Option<Toast>,
    pending_toast: bool,
    slider_was_zero: bool,
}

impl Music {
    pub fn new(seed: u64) -> Self {
        Self {
            manager: TrackMusic::new(),
            rng: Rng::new(seed),
            clock: 0.0,
            toast: None,
            pending_toast: false,
            slider_was_zero: false,
        }
    }

    /// The world was left or joined: the track ends and a full wait starts.
    pub fn world_changed(&mut self, sounds: &Sounds) {
        self.manager.stopped_outside();
        sounds.stop_track();
        self.toast = None;
        self.pending_toast = false;
    }

    /// A respawn into another dimension.
    pub fn dimension_changed(&mut self, sounds: &Sounds) {
        if self.manager.dimension_changed().stop {
            sounds.stop_track();
            self.toast = None;
        }
    }

    /// Runs the ticks `dt` seconds make. `frequency` is the saved option
    /// value, `slider` the music volume.
    pub fn advance(
        &mut self,
        dt: f32,
        situation: &Situation<'_>,
        frequency: i32,
        slider: f32,
        lang: &HashMap<String, String>,
        sounds: &Sounds,
    ) {
        self.clock += dt;
        let mut ticks = 0;
        while self.clock >= TICK_SECONDS {
            self.clock -= TICK_SECONDS;
            ticks = (ticks + 1).min(MAX_TICKS_PER_FRAME);
        }
        let wanted = choose(situation);
        let gain = target_gain(situation);
        let rng = &mut self.rng;
        let mut roll = |min: i32, max: i32| {
            if max <= min {
                min
            } else {
                min + rng.below((max - min + 1) as u32) as i32
            }
        };
        let track = wanted.as_ref().map(|w| &w.track);
        self.manager
            .set_frequency(Frequency::from_index(frequency), track, &mut roll);
        for _ in 0..ticks {
            let outcome = self
                .manager
                .tick(track, gain, sounds.track_playing(), &mut roll);
            if outcome.stop {
                sounds.stop_track();
                self.toast = None;
            }
            if let Some(event) = outcome.start {
                sounds.play_track(event);
                self.pending_toast = slider > 0.0;
            }
            sounds.set_music_gain(self.manager.gain());
        }
        let slider_zero = slider <= 0.0;
        if self.slider_was_zero && !slider_zero && self.manager.playing().is_some() {
            self.pending_toast = true;
        }
        self.slider_was_zero = slider_zero;
        if self.pending_toast
            && let Some(file) = sounds.track_file()
        {
            self.pending_toast = false;
            self.toast = Some(Toast {
                text: title(&file, lang),
                until: Instant::now() + Duration::from_secs(TOAST_SECONDS),
            });
        }
        if self.manager.playing().is_none() {
            self.toast = None;
        }
    }

    /// Draws the toast at the top left when the option lets it show.
    pub fn draw(&mut self, ui: &mut Ui, toast_mode: i32, paused: bool) {
        let Some(toast) = &self.toast else {
            return;
        };
        if Instant::now() >= toast.until {
            self.toast = None;
            return;
        }
        let shows = toast_mode == TOAST_MODE_ALWAYS || (toast_mode == TOAST_MODE_PAUSE && paused);
        if !shows {
            return;
        }
        let width =
            TOAST_PAD + ui.text_width(&toast.text, TOAST_TEXT_SIZE, Weight::Regular) + TOAST_TAIL;
        ui.rect(0.0, 0.0, width, TOAST_HEIGHT, rgba(0x000000, 0.8), 0.0);
        ui.text(
            TOAST_PAD,
            (TOAST_HEIGHT - TOAST_TEXT_SIZE) / 2.0,
            &toast.text,
            TOAST_TEXT_SIZE,
            Weight::Regular,
            rgb(0xFFFFFF),
        );
    }
}

/// The title of a track: the translation named by its sound file, with the
/// slashes of the path as dots; the last path part when there is none.
fn title(file: &str, lang: &HashMap<String, String>) -> String {
    let key = file.replace('/', ".");
    match lang.get(&key) {
        Some(text) => text.clone(),
        None => file.rsplit('/').next().unwrap_or(file).to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(biome: &'static str) -> Situation<'static> {
        Situation {
            in_world: true,
            biome: Some(biome),
            ..Situation::default()
        }
    }

    fn event(situation: &Situation<'_>) -> Option<&'static str> {
        choose(situation).map(|wanted| wanted.track.event)
    }

    #[test]
    fn outside_a_world_the_menu_track_plays() {
        assert_eq!(event(&Situation::default()), Some("music.menu"));
        assert_eq!(choose(&Situation::default()).unwrap().track.min_delay, 20);
    }

    #[test]
    fn the_overworld_plays_game_or_creative_music() {
        assert_eq!(event(&at("minecraft:plains")), Some("music.game"));
        let creative = Situation {
            creative: true,
            ..at("minecraft:plains")
        };
        assert_eq!(event(&creative), Some("music.creative"));
    }

    #[test]
    fn biomes_with_their_own_track_beat_creative() {
        assert_eq!(
            event(&at("minecraft:jungle")),
            Some("music.overworld.jungle")
        );
        let creative = Situation {
            creative: true,
            ..at("minecraft:nether_wastes")
        };
        assert_eq!(event(&creative), Some("music.nether.nether_wastes"));
        assert_eq!(event(&at("minecraft:taiga")), Some("music.game"));
        assert_eq!(
            event(&at("minecraft:old_growth_pine_taiga")),
            Some("music.overworld.old_growth_taiga")
        );
    }

    #[test]
    fn eyes_in_water_in_an_ocean_play_the_underwater_track() {
        let diving = Situation {
            eyes_in_water: true,
            ..at("minecraft:deep_ocean")
        };
        assert_eq!(event(&diving), Some("music.under_water"));
        let frozen = Situation {
            eyes_in_water: true,
            ..at("minecraft:frozen_ocean")
        };
        assert_eq!(event(&frozen), Some("music.game"));
        let dry = at("minecraft:ocean");
        assert_eq!(event(&dry), Some("music.game"));
    }

    #[test]
    fn the_end_plays_end_music_and_the_dragon_fight_its_own() {
        let end = Situation {
            in_end: true,
            ..at("minecraft:the_end")
        };
        assert_eq!(event(&end), Some("music.end"));
        let fight = Situation {
            boss_music: true,
            ..end
        };
        assert_eq!(event(&fight), Some("music.dragon"));
        // The End biomes in another dimension are plain places.
        assert_eq!(event(&at("minecraft:the_end")), Some("music.game"));
        let elsewhere = Situation {
            boss_music: true,
            ..at("minecraft:plains")
        };
        assert_eq!(event(&elsewhere), Some("music.game"));
    }

    #[test]
    fn the_pale_garden_is_silent_with_the_music_volume_down() {
        let garden = at("minecraft:pale_garden");
        assert!(choose(&garden).is_none());
        assert_eq!(target_gain(&garden), 0.0);
        assert_eq!(target_gain(&at("minecraft:plains")), 1.0);
        assert_eq!(target_gain(&Situation::default()), 1.0);
    }

    #[test]
    fn a_track_title_comes_from_its_file_key() {
        let mut lang = HashMap::new();
        lang.insert("music.game.calm1".to_string(), "C418 - Calm".to_string());
        assert_eq!(title("music/game/calm1", &lang), "C418 - Calm");
        assert_eq!(title("music/game/other", &lang), "other");
    }
}
