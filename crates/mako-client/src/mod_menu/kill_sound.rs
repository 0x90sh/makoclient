use std::time::{Duration, Instant};

use mako_mods::{KILL_SOUND_NAMES, KILL_SOUNDS, OWN_KILL_SOUND};
use mako_render::{Ui, Weight, rgb};

use super::{DANGER, Hit, ModMenu, Rect, TEXT, centered_text, fit, mod_icon, wrap};
use crate::mods::Mods;

const RESCAN: Duration = Duration::from_secs(1);
const SMALL: f32 = 5.2;
const BUTTON_W: f32 = 70.0;
const BUTTON_H: f32 = 18.0;
const OWN_HINT: &str = "Put a .wav or .ogg file in the folder, up to 10 seconds and 4 MB.";
const NO_FILE: &str = "No sound file yet. Until there is one, the orb sound plays.";
const PACK_HINT: &str = "A resource pack that changes this sound changes it here too.";

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum KillSoundHit {
    Play,
    Folder,
    Next,
}

#[derive(Default)]
pub(super) struct KillSoundPanel {
    files: Vec<String>,
    scanned: Option<Instant>,
    pub(super) notice: Option<String>,
}

impl KillSoundPanel {
    pub(super) fn reset(&mut self) {
        self.scanned = None;
        self.notice = None;
    }
}

fn own_chosen(mods: &Mods) -> bool {
    mods.config.choice(KILL_SOUNDS, "sound") == OWN_KILL_SOUND
}

impl ModMenu {
    fn scan_kill_sounds(&mut self, mods: &Mods) {
        let fresh = self
            .kill_sound
            .scanned
            .is_some_and(|at| at.elapsed() < RESCAN);
        if !fresh {
            self.kill_sound.scanned = Some(Instant::now());
            self.kill_sound.files = mods.kill_sound_files();
        }
    }

    fn picked_kill_sound(&self, mods: &Mods) -> Option<usize> {
        let files = &self.kill_sound.files;
        let picked = mods.config.kill_sound_file();
        files
            .iter()
            .position(|name| Some(name.as_str()) == picked)
            .or((!files.is_empty()).then_some(0))
    }

    pub(super) fn draw_kill_sound(&mut self, ui: &mut Ui, well: Rect, mods: &Mods) {
        let own = own_chosen(mods);
        if own {
            self.scan_kill_sounds(mods);
        }
        let width = well.w - 16.0;
        let x = well.x + 8.0;
        let mut y = well.y + 16.0;
        if well.h > 130.0 {
            let center = (well.x + well.w / 2.0, y + 14.0);
            mod_icon(ui, KILL_SOUNDS, center, 12.0, self.palette.muted);
            y += 34.0;
        }
        let name = if own {
            self.picked_kill_sound(mods)
                .and_then(|at| self.kill_sound.files.get(at))
                .map_or("Your own file", String::as_str)
        } else {
            KILL_SOUND_NAMES
                .get(mods.config.choice(KILL_SOUNDS, "sound"))
                .copied()
                .unwrap_or_default()
        };
        let name = fit(ui, name, 6.4, Weight::SemiBold, width);
        let line = Rect::new(x, y, width, ui.line_height(6.4));
        centered_text(ui, line, &name, 6.4, Weight::SemiBold, rgb(TEXT));
        y += line.h + 4.0;
        let play = Rect::new(well.x + (well.w - BUTTON_W) / 2.0, y, BUTTON_W, BUTTON_H);
        self.button(ui, play, Hit::KillSound(KillSoundHit::Play), "Play", true);
        y += BUTTON_H + 4.0;
        if own {
            let more = self.kill_sound.files.len() > 1;
            let count = if more { 2.0 } else { 1.0 };
            let each = ((width - 4.0 * (count - 1.0)) / count).min(BUTTON_W);
            let mut left = well.x + (well.w - each * count - 4.0 * (count - 1.0)) / 2.0;
            let buttons = [
                (KillSoundHit::Folder, "Open folder"),
                (KillSoundHit::Next, "Next file"),
            ];
            for &(hit, label) in buttons.iter().take(1 + usize::from(more)) {
                let at = Rect::new(left, y, each, BUTTON_H);
                self.button(ui, at, Hit::KillSound(hit), label, false);
                left += each + 4.0;
            }
            y += BUTTON_H + 4.0;
        }
        let (text, color) = match &self.kill_sound.notice {
            Some(notice) => (notice.as_str(), rgb(DANGER)),
            None if !own => (PACK_HINT, self.palette.muted),
            None if self.kill_sound.files.is_empty() => (NO_FILE, self.palette.muted),
            None => (OWN_HINT, self.palette.muted),
        };
        let mut lines = wrap(ui, text, SMALL, width);
        if own && self.kill_sound.files.is_empty() {
            lines.extend(wrap(ui, OWN_HINT, SMALL, width));
        }
        for text in lines {
            let line = Rect::new(x, y, width, ui.line_height(SMALL));
            centered_text(ui, line, &text, SMALL, Weight::Regular, color);
            y += line.h;
        }
    }

    /// Returns whether the chosen kill sound should play now.
    pub(super) fn kill_sound_action(&mut self, hit: KillSoundHit, mods: &mut Mods) -> bool {
        self.kill_sound.reset();
        match hit {
            KillSoundHit::Play => {
                if !own_chosen(mods) {
                    return true;
                }
                let Some(file) = mods.own_kill_sound() else {
                    self.kill_sound.notice = Some("Put a sound file in the folder first.".into());
                    return false;
                };
                match mako_audio::load_user_sound(&file) {
                    Ok(_) => return true,
                    Err(error) => {
                        self.kill_sound.notice = Some(format!("Cannot play it: {error}."));
                    }
                }
            }
            KillSoundHit::Folder => {
                let opened = mods.kill_sound_dir().map(|dir| {
                    std::fs::create_dir_all(&dir)?;
                    crate::packs::open_folder(&dir)
                });
                self.kill_sound.notice = match opened {
                    Some(Ok(())) => None,
                    Some(Err(error)) => Some(format!("Cannot open the folder: {error}")),
                    None => Some("There is no folder for your files.".into()),
                };
            }
            KillSoundHit::Next => {
                self.scan_kill_sounds(mods);
                if let Some(at) = self.picked_kill_sound(mods) {
                    let next = (at + 1) % self.kill_sound.files.len();
                    let name = self.kill_sound.files.get(next).map(String::as_str);
                    mods.config.set_kill_sound_file(name);
                    mods.save();
                }
            }
        }
        false
    }
}
