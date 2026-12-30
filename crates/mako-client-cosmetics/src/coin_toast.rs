//! The notice under the account chip. For earned coins: two gold ingots, how many and what for.

use std::time::Duration;

use mako_render::{Ui, Weight, rgb, rgba};

use crate::brand;
use crate::coins::{Earned, label};
use crate::profile_chip::{self, MARGIN};
use crate::widgets::Rect;

pub const SHOWN_FOR: Duration = Duration::from_secs(5);
const FADE_IN: f32 = 0.22;
const FADE_OUT: f32 = 0.45;
/// How far the notice slides down while it fades in.
const SLIDE: f32 = 3.0;
const HEIGHT: f32 = 25.0;
const PAD_LEFT: f32 = 7.0;
const PAD_RIGHT: f32 = 9.0;
const GAP: f32 = 7.0;
const TITLE: f32 = 6.2;
const DETAIL: f32 = 5.0;
const WHITE: u32 = 0xffffff;

/// Our own drawing of an ingot, seen from above and a little from the left. Points are shares of the height of the
/// whole picture.
const TOP: [(f32, f32); 4] = [(0.13, 0.18), (0.57, 0.29), (0.88, 0.13), (0.46, 0.03)];
const TOP_INNER: [(f32, f32); 4] = [(0.21, 0.18), (0.55, 0.26), (0.76, 0.15), (0.46, 0.08)];
const FRONT: [(f32, f32); 4] = [(0.13, 0.18), (0.57, 0.29), (0.55, 0.63), (0.02, 0.48)];
const END: [(f32, f32); 4] = [(0.57, 0.29), (0.88, 0.13), (0.99, 0.39), (0.55, 0.63)];
const FACES: [(&[(f32, f32); 4], u32); 4] = [
    (&FRONT, 0xe2a83a),
    (&END, 0xa8701e),
    (&TOP, 0xffe18f),
    (&TOP_INNER, 0xf7cd66),
];
/// Where the ingots lie, the one behind first, and how bright they are.
const INGOTS: [((f32, f32), f32); 2] = [((0.34, 0.0), 0.82), ((0.0, 0.33), 1.0)];
const INGOTS_H: f32 = 12.5;
const INGOTS_W: f32 = INGOTS_H * 1.33;

fn ingots(ui: &mut Ui, (x, y): (f32, f32)) {
    let step = 1.0 / ui.scale().max(1.0);
    for ((dx, dy), light) in INGOTS {
        for (face, color) in FACES {
            let shape = face.map(|(px, py)| (px + dx, py + dy));
            let color = rgb(color);
            let color = [color[0] * light, color[1] * light, color[2] * light, 1.0];
            brand::fill(ui, &shape, (x, y), INGOTS_H, step, color);
            // The rows of a fill end at whole pixels. A thin line on every edge smooths them.
            let point = |i: usize| {
                let (px, py) = shape[i % shape.len()];
                (x + px * INGOTS_H, y + py * INGOTS_H)
            };
            for i in 0..shape.len() {
                ui.line(point(i), point(i + 1), step, color);
            }
        }
    }
}

fn title(earned: &Earned) -> String {
    let unit = if earned.coins == 1 { "coin" } else { "coins" };
    format!("+{} {unit}", label(earned.coins))
}

/// How much of the notice shows after `age`: it comes quickly, stays and fades out.
fn presence(age: Duration) -> f32 {
    let left = SHOWN_FOR.saturating_sub(age).as_secs_f32();
    let share = (age.as_secs_f32() / FADE_IN)
        .min(left / FADE_OUT)
        .clamp(0.0, 1.0);
    share * share * (3.0 - 2.0 * share)
}

fn rect(right: f32, y: f32, text_w: f32, picture_w: f32) -> Rect {
    let w = PAD_LEFT + picture_w + GAP + text_w + PAD_RIGHT;
    profile_chip::ending_at(right - MARGIN, y, w, HEIGHT)
}

pub fn draw(ui: &mut Ui, top: f32, earned: &Earned, age: Duration) {
    let texts = (&*title(earned), &*earned.why);
    draw_notice(ui, top, texts, (INGOTS_W, INGOTS_H), age, ingots);
}

/// Draws a notice below `top`, in line with the right edge of the account chip. `picture` gets its top left corner.
pub fn draw_notice(
    ui: &mut Ui,
    top: f32,
    (title, why): (&str, &str),
    (picture_w, picture_h): (f32, f32),
    age: Duration,
    picture: impl FnOnce(&mut Ui, (f32, f32)),
) {
    let shown = presence(age);
    if shown <= 0.0 {
        return;
    }
    let text_w = ui
        .text_width(title, TITLE, Weight::SemiBold)
        .max(ui.text_width(why, DETAIL, Weight::Regular));
    let coming = age < SHOWN_FOR / 2;
    let slide = if coming { (1.0 - shown) * -SLIDE } else { 0.0 };
    let rect = rect(ui.size().0, top + slide, text_w, picture_w);
    let start = ui.vertex_count();
    profile_chip::panel(ui, rect, false);
    let picture_y = rect.y + (rect.h - picture_h) / 2.0;
    picture(ui, (rect.x + PAD_LEFT, picture_y));
    let x = rect.x + PAD_LEFT + picture_w + GAP;
    let lines = ui.line_height(TITLE) + ui.line_height(DETAIL);
    let y = rect.y + (rect.h - lines) / 2.0;
    ui.text(x, y, title, TITLE, Weight::SemiBold, rgba(WHITE, 0.95));
    let y = y + ui.line_height(TITLE);
    ui.text(x, y, why, DETAIL, Weight::Regular, rgba(WHITE, 0.62));
    ui.fade_since(start, shown);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn earned(coins: u64) -> Earned {
        Earned {
            coins,
            why: "Daily reward, day 3".into(),
        }
    }

    #[test]
    fn the_notice_ends_in_line_with_the_account_chip_and_stays_on_a_narrow_screen() {
        let notice = rect(400.0, 40.0, 60.4, INGOTS_W);
        let chip = profile_chip::rect(400.0, 6.0, 60.0);
        assert_eq!(notice.x + notice.w, chip.x + chip.w);
        assert_eq!(notice.x.fract(), 0.0);
        assert_eq!(rect(10.0, 4.0, 200.0, INGOTS_W).x, 0.0);
    }

    #[test]
    fn one_coin_is_not_coins() {
        assert_eq!(title(&earned(1)), "+1 coin");
        assert_eq!(title(&earned(25)), "+25 coins");
        assert_eq!(title(&earned(1500)), "+1,500 coins");
    }

    #[test]
    fn it_fades_in_stays_and_is_gone_at_the_end() {
        assert_eq!(presence(Duration::ZERO), 0.0);
        assert_eq!(presence(Duration::from_secs(1)), 1.0);
        assert_eq!(presence(Duration::from_secs(4)), 1.0);
        assert_eq!(presence(SHOWN_FOR), 0.0);
        assert_eq!(presence(SHOWN_FOR * 2), 0.0);
        let mut ui = Ui::new();
        ui.begin(1280, 720, 3.0);
        draw(&mut ui, 30.0, &earned(25), SHOWN_FOR);
        assert_eq!(ui.quad_count(), 0);
    }

    #[test]
    fn the_ingots_stay_inside_their_picture() {
        for ((dx, dy), _) in INGOTS {
            for (face, _) in FACES {
                assert!(face.iter().all(|&(x, y)| {
                    (0.0..=INGOTS_W / INGOTS_H + 1e-4).contains(&(x + dx))
                        && (0.0..=1.0).contains(&(y + dy))
                }));
            }
        }
    }
}
