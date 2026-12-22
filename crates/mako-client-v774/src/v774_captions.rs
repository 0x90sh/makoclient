//! Show Subtitles: the words of the sounds heard, at the bottom right. Sizes, fade and arrows
//! were measured on the real 1.21.11 client (`mako-difftest/scenarios/1.21.11-shots-subtitles*`).

use std::collections::HashMap;
use std::time::{Duration, Instant};

use glam::{DVec3, Vec3};
use mako_render::Ui;
use mako_render::{TextStyle, rgba};

use crate::v774_chat::TEXT_SIZE;
use crate::v774_sounds::Heard;

/// How long a line stays at a Notification Time of 1.
const LIFE: Duration = Duration::from_secs(3);
/// The grey of a new line and how much of it is lost by the end of its life.
const NEW_GREY: f32 = 255.0;
const FADE: f32 = 180.0;
/// How far above the bottom of the screen the lowest line's middle is, and between lines.
const BOTTOM: f32 = 35.0;
const PITCH: f32 = 10.0;
/// The opacity of the box behind a line.
const BOX_ALPHA: f32 = 0.8;
/// A sound within this cosine of straight ahead has no arrow.
const AHEAD: f32 = 0.5;
const ON_THE_MIDDLE: f32 = 1e-3;

#[derive(Debug)]
struct Spot {
    at: DVec3,
    born: Instant,
}

#[derive(Debug)]
struct Line {
    key: String,
    spots: Vec<Spot>,
}

/// Which arrow a sound gets, seen from `eye` looking along `forward`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Arrow {
    Left,
    Right,
}

fn arrow(eye: DVec3, forward: Vec3, at: DVec3) -> Option<Arrow> {
    let towards = (at - eye).as_vec3().normalize_or_zero();
    if towards == Vec3::ZERO || forward.dot(towards) > AHEAD {
        return None;
    }
    let side = forward.cross(Vec3::Y).normalize_or_zero().dot(towards);
    // Straight behind or overhead there is no side to point to.
    if side.abs() < ON_THE_MIDDLE {
        return None;
    }
    Some(if side < 0.0 {
        Arrow::Left
    } else {
        Arrow::Right
    })
}

/// The lines on screen, in the order they first appeared.
#[derive(Debug, Default)]
pub struct Captions {
    lines: Vec<Line>,
}

impl Captions {
    pub fn clear(&mut self) {
        self.lines.clear();
    }

    /// Adds the sounds heard and drops what is older than `time` (the Notification Time
    /// option) allows.
    pub fn update(&mut self, heard: Vec<Heard>, now: Instant, time: f32) {
        for sound in heard {
            let spot = Spot {
                at: DVec3::from_array(sound.at),
                born: now,
            };
            match self.lines.iter_mut().find(|line| line.key == sound.key) {
                Some(line) => {
                    line.spots.retain(|old| old.at != spot.at);
                    line.spots.push(spot);
                }
                None => self.lines.push(Line {
                    key: sound.key,
                    spots: vec![spot],
                }),
            }
        }
        let life = LIFE.mul_f32(time.clamp(0.5, 10.0));
        self.lines.retain_mut(|line| {
            line.spots
                .retain(|spot| now.saturating_duration_since(spot.born) <= life);
            !line.spots.is_empty()
        });
    }

    pub fn draw(
        &self,
        ui: &mut Ui,
        language: &HashMap<String, String>,
        (eye, forward): (DVec3, Vec3),
        now: Instant,
        time: f32,
    ) {
        let life = LIFE.mul_f32(time.clamp(0.5, 10.0)).as_secs_f32();
        let style = TextStyle {
            shadow: true,
            ..TextStyle::default()
        };
        // Each line with the place it points to: the nearest its sound still comes from.
        let shown: Vec<(&str, &Spot)> = self
            .lines
            .iter()
            .filter_map(|line| {
                let spot = line.spots.iter().min_by(|a, b| {
                    a.at.distance_squared(eye)
                        .total_cmp(&b.at.distance_squared(eye))
                })?;
                let words = language.get(&line.key).map_or(line.key.as_str(), |w| w);
                Some((words, spot))
            })
            .collect();
        if shown.is_empty() {
            return;
        }
        let width = |ui: &mut Ui, text: &str| ui.mc_text_width(text, TEXT_SIZE, style);
        let longest = shown
            .iter()
            .map(|(words, _)| width(ui, words))
            .fold(0.0, f32::max);
        let around: f32 = ["<", " ", ">", " "]
            .iter()
            .map(|mark| width(ui, mark))
            .sum();
        let half = ((longest + around) / 2.0).floor();
        let (screen_w, screen_h) = ui.size();
        let centre = screen_w - half - 2.0;
        for (row, (words, spot)) in shown.iter().enumerate() {
            let middle = screen_h - BOTTOM - row as f32 * PITCH;
            ui.rect(
                centre - half - 1.0,
                middle - 5.0,
                half * 2.0 + 2.0,
                PITCH,
                rgba(0x000000, BOX_ALPHA),
                0.0,
            );
            let age = now.saturating_duration_since(spot.born).as_secs_f32();
            let grey = (NEW_GREY - FADE * (age / life).clamp(0.0, 1.0)).floor() as u32;
            let color = rgba(grey * 0x0001_0101, 1.0);
            let top = middle - 4.0;
            let text = width(ui, words);
            ui.mc_text(
                centre - (text / 2.0).floor(),
                top,
                words,
                TEXT_SIZE,
                color,
                style,
            );
            match arrow(eye, forward, spot.at) {
                Some(Arrow::Left) => {
                    ui.mc_text(centre - half, top, "<", TEXT_SIZE, color, style);
                }
                Some(Arrow::Right) => {
                    let mark = width(ui, ">");
                    ui.mc_text(centre + half - mark, top, ">", TEXT_SIZE, color, style);
                }
                None => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn heard(key: &str, x: f64, z: f64) -> Heard {
        Heard {
            key: key.to_string(),
            at: [x, 0.0, z],
        }
    }

    #[test]
    fn arrows_point_to_what_is_not_ahead() {
        let ahead = Vec3::Z;
        let from = |x: f64, z: f64| arrow(DVec3::ZERO, ahead, DVec3::new(x, 0.0, z));
        assert_eq!(from(0.0, 5.0), None);
        // Looking along +z, +x is on the left.
        assert_eq!(from(5.0, 0.0), Some(Arrow::Left));
        assert_eq!(from(-5.0, 0.0), Some(Arrow::Right));
        assert_eq!(from(0.0, -5.0), None);
        assert_eq!(from(1.0, -5.0), Some(Arrow::Left));
        assert_eq!(from(2.0, 5.0), None);
    }

    #[test]
    fn a_line_keeps_its_place_and_runs_out() {
        let start = Instant::now();
        let mut captions = Captions::default();
        captions.update(vec![heard("a", 1.0, 1.0), heard("b", 1.0, 1.0)], start, 1.0);
        let later = start + Duration::from_secs(2);
        captions.update(vec![heard("a", 1.0, 1.0)], later, 1.0);
        let keys: Vec<&str> = captions.lines.iter().map(|l| l.key.as_str()).collect();
        assert_eq!(keys, ["a", "b"]);
        assert_eq!(captions.lines[0].spots.len(), 1);
        captions.update(Vec::new(), start + Duration::from_secs(4), 1.0);
        assert_eq!(captions.lines.len(), 1);
        captions.update(Vec::new(), start + Duration::from_secs(9), 1.0);
        assert!(captions.lines.is_empty());
    }
}
