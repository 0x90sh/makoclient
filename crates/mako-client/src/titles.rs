use mako_protocol::play::server_ui::TitleAction;
use mako_render::Ui;

use crate::chat::{self, Span, Translations};
use crate::font::BitmapFont;
use crate::server_ui::mask_spans;
use crate::text::{draw_spans_scaled, spans_width};
use crate::ui_style::TitleStyle;

const TICKS_PER_SECOND: f32 = 20.0;
const DEFAULT_FADE_IN: i32 = 10;
const DEFAULT_STAY: i32 = 70;
const DEFAULT_FADE_OUT: i32 = 20;
const TITLE_SCALE: f32 = 4.0;
const SUBTITLE_SCALE: f32 = 2.0;
const ACTION_BAR_TICKS: f32 = 60.0;
const ACTION_BAR_LIFT: f32 = 72.0;
const MIN_VISIBLE_ALPHA: i32 = 8;

pub fn title_alpha(timer: f32, fade_in: i32, stay: i32, fade_out: i32) -> i32 {
    let mut alpha = 255;
    if timer > (i64::from(fade_out) + i64::from(stay)) as f32 {
        let elapsed = (i64::from(fade_in) + i64::from(stay) + i64::from(fade_out)) as f32 - timer;
        alpha = (elapsed * 255.0 / fade_in as f32) as i32;
    }
    if timer <= fade_out as f32 {
        alpha = (timer * 255.0 / fade_out as f32) as i32;
    }
    alpha.clamp(0, 255)
}

pub fn action_bar_alpha(timer: f32) -> i32 {
    ((timer * 256.0 / 20.0) as i32).min(255)
}

#[derive(Debug, Clone, PartialEq)]
pub struct TitleState {
    title: Vec<Span>,
    subtitle: Vec<Span>,
    timer: f32,
    fade_in: i32,
    stay: i32,
    fade_out: i32,
}

impl Default for TitleState {
    fn default() -> Self {
        Self {
            title: Vec::new(),
            subtitle: Vec::new(),
            timer: 0.0,
            fade_in: DEFAULT_FADE_IN,
            stay: DEFAULT_STAY,
            fade_out: DEFAULT_FADE_OUT,
        }
    }
}

impl TitleState {
    fn total(&self) -> f32 {
        (self.fade_in as i64 + self.stay as i64 + self.fade_out as i64) as f32
    }

    pub fn mask(&mut self, local: &str, nick: Option<&str>) {
        mask_spans(&mut self.title, local, nick);
        mask_spans(&mut self.subtitle, local, nick);
    }

    pub fn apply(&mut self, action: &TitleAction, lang: &Translations) {
        match action {
            TitleAction::Title(json) => {
                self.title = chat::parse(json, lang);
                self.timer = self.total();
            }
            TitleAction::Subtitle(json) => self.subtitle = chat::parse(json, lang),
            TitleAction::Times {
                fade_in,
                stay,
                fade_out,
            } => {
                if *fade_in >= 0 {
                    self.fade_in = *fade_in;
                }
                if *stay >= 0 {
                    self.stay = *stay;
                }
                if *fade_out >= 0 {
                    self.fade_out = *fade_out;
                }
                if self.timer > 0.0 {
                    self.timer = self.total();
                }
            }
            TitleAction::Clear => self.clear(),
            TitleAction::Reset => {
                self.title.clear();
                self.timer = self.total();
                self.fade_in = DEFAULT_FADE_IN;
                self.stay = DEFAULT_STAY;
                self.fade_out = DEFAULT_FADE_OUT;
            }
        }
    }

    fn clear(&mut self) {
        self.title.clear();
        self.subtitle.clear();
        self.timer = 0.0;
    }

    pub fn advance(&mut self, dt: f32) {
        if self.timer > 0.0 {
            self.timer -= dt * TICKS_PER_SECOND;
            if self.timer <= 0.0 {
                self.clear();
            }
        }
    }

    pub fn draw(&self, ui: &mut Ui, font: &BitmapFont, style: TitleStyle) {
        if self.timer <= 0.0 || !style.titles {
            return;
        }
        let alpha = title_alpha(self.timer, self.fade_in, self.stay, self.fade_out);
        if alpha <= MIN_VISIBLE_ALPHA {
            return;
        }
        let (w, h) = ui.size();
        let (w, h) = (w.ceil(), h.ceil());
        let (cx, cy) = (
            (w / 2.0).floor(),
            (h / 2.0).floor() + (h * style.offset).round(),
        );
        let alpha = alpha as f32 / 255.0 * style.opacity;
        let (title_scale, subtitle_scale) =
            (TITLE_SCALE * style.scale, SUBTITLE_SCALE * style.scale);
        let half = |spans: &[Span]| ((spans_width(font, spans) as i32) / 2) as f32;
        draw_spans_scaled(
            font,
            ui,
            (
                cx - half(&self.title) * title_scale,
                cy - 10.0 * title_scale,
            ),
            &self.title,
            alpha,
            title_scale,
            true,
        );
        draw_spans_scaled(
            font,
            ui,
            (
                cx - half(&self.subtitle) * subtitle_scale,
                cy + 5.0 * subtitle_scale,
            ),
            &self.subtitle,
            alpha,
            subtitle_scale,
            true,
        );
    }

    #[cfg(test)]
    pub fn is_showing(&self) -> bool {
        self.timer > 0.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ActionLine<'a> {
    pub spans: &'a [Span],
    pub alpha: f32,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ActionBar {
    text: Vec<Span>,
    timer: f32,
    rainbow: bool,
}

fn rainbow(hue: f32) -> mako_render::Color {
    let h = (hue - hue.floor()) * 6.0;
    let (s, v) = (0.7f32, 0.6f32);
    let f = h - h.floor();
    let (p, q, t) = (v * (1.0 - s), v * (1.0 - s * f), v * (1.0 - s * (1.0 - f)));
    let (r, g, b) = match h as u32 {
        0 => (v, t, p),
        1 => (q, v, p),
        2 => (p, v, t),
        3 => (p, q, v),
        4 => (t, p, v),
        _ => (v, p, q),
    };
    let byte = |c: f32| (c * 255.0 + 0.5) as u32;
    mako_render::rgb(byte(r) << 16 | byte(g) << 8 | byte(b))
}

impl ActionBar {
    pub fn set(&mut self, json: &str, lang: &Translations) {
        self.text = chat::parse_unstyled(json, lang);
        self.timer = ACTION_BAR_TICKS;
        self.rainbow = false;
    }

    pub fn set_rainbow(&mut self, json: &str, lang: &Translations) {
        self.set(json, lang);
        self.rainbow = true;
        self.tint();
    }

    fn tint(&mut self) {
        if self.rainbow {
            let color = rainbow(self.timer / 50.0);
            for span in &mut self.text {
                span.color = color;
            }
        }
    }

    pub fn mask(&mut self, local: &str, nick: Option<&str>) {
        mask_spans(&mut self.text, local, nick);
    }

    pub fn advance(&mut self, dt: f32) {
        if self.timer > 0.0 {
            self.timer -= dt * TICKS_PER_SECOND;
            self.tint();
        }
    }

    pub fn line(&self) -> Option<ActionLine<'_>> {
        if self.timer <= 0.0 {
            return None;
        }
        let alpha = action_bar_alpha(self.timer);
        (alpha > MIN_VISIBLE_ALPHA).then_some(ActionLine {
            spans: &self.text,
            alpha: alpha as f32 / 255.0,
        })
    }

    pub fn draw(&self, ui: &mut Ui, font: &BitmapFont) {
        if self.timer <= 0.0 {
            return;
        }
        let alpha = action_bar_alpha(self.timer);
        if alpha <= MIN_VISIBLE_ALPHA {
            return;
        }
        let (w, h) = ui.size();
        let (w, h) = (w.ceil(), h.ceil());
        let width = spans_width(font, &self.text);
        let x = (w / 2.0).floor() - ((width as i32) / 2) as f32;
        draw_spans_scaled(
            font,
            ui,
            (x, h - ACTION_BAR_LIFT),
            &self.text,
            alpha as f32 / 255.0,
            1.0,
            false,
        );
    }

    #[cfg(test)]
    pub fn is_showing(&self) -> bool {
        self.timer > 0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lang() -> Translations {
        Translations::default()
    }

    fn title(text: &str) -> TitleAction {
        TitleAction::Title(format!("{{\"text\":\"{text}\"}}"))
    }

    #[test]
    fn alpha_fades_in_holds_and_fades_out_like_vanilla() {
        let (i, s, o) = (10, 70, 20);
        assert_eq!(title_alpha(100.0, i, s, o), 0);
        assert_eq!(title_alpha(95.0, i, s, o), 127);
        assert_eq!(title_alpha(91.0, i, s, o), 229);
        assert_eq!(title_alpha(90.0, i, s, o), 255);
        assert_eq!(title_alpha(60.0, i, s, o), 255);
        assert_eq!(title_alpha(20.0, i, s, o), 255);
        assert_eq!(title_alpha(10.0, i, s, o), 127);
        assert_eq!(title_alpha(0.5, i, s, o), 6);
        assert_eq!(title_alpha(0.0, i, s, o), 0);
    }

    #[test]
    fn zero_length_fades_do_not_break() {
        assert_eq!(title_alpha(70.0, 0, 70, 0), 255);
        assert_eq!(title_alpha(0.0, 0, 70, 0), 0);
        assert_eq!(title_alpha(5.0, 0, 0, 0), 0);
        assert_eq!(title_alpha(1.0, i32::MAX, i32::MAX, i32::MAX), 0);
    }

    #[test]
    fn action_bar_alpha_follows_remaining_time() {
        assert_eq!(action_bar_alpha(60.0), 255);
        assert_eq!(action_bar_alpha(20.0), 255);
        assert_eq!(action_bar_alpha(10.0), 128);
        assert_eq!(action_bar_alpha(0.5), 6);
    }

    #[test]
    fn title_packets_follow_vanilla_state_rules() {
        let mut state = TitleState::default();
        state.apply(&TitleAction::Subtitle("\"sub\"".into()), &lang());
        assert!(!state.is_showing());
        state.apply(&title("Hi"), &lang());
        assert!(state.is_showing());
        assert_eq!(state.timer, 100.0);
        state.apply(
            &TitleAction::Times {
                fade_in: 5,
                stay: -1,
                fade_out: 5,
            },
            &lang(),
        );
        assert_eq!((state.fade_in, state.stay, state.fade_out), (5, 70, 5));
        assert_eq!(state.timer, 80.0);
        state.advance(1.0);
        assert!((state.timer - 60.0).abs() < 1e-3);
        state.apply(&TitleAction::Clear, &lang());
        assert!(!state.is_showing() && state.title.is_empty() && state.subtitle.is_empty());
        assert_eq!(state.fade_in, 5);
        state.apply(&TitleAction::Subtitle("\"sub\"".into()), &lang());
        state.apply(&TitleAction::Reset, &lang());
        assert!(state.title.is_empty() && !state.subtitle.is_empty());
        assert_eq!(state.timer, 80.0);
        assert_eq!(
            (state.fade_in, state.stay, state.fade_out),
            (DEFAULT_FADE_IN, DEFAULT_STAY, DEFAULT_FADE_OUT)
        );
    }

    #[test]
    fn times_do_not_start_a_hidden_title_and_titles_expire() {
        let mut state = TitleState::default();
        state.apply(
            &TitleAction::Times {
                fade_in: 1,
                stay: 1,
                fade_out: 1,
            },
            &lang(),
        );
        assert!(!state.is_showing());
        state.apply(&title("x"), &lang());
        assert_eq!(state.timer, 3.0);
        state.advance(1.0);
        assert!(!state.is_showing() && state.title.is_empty());
    }

    #[test]
    fn extreme_times_stay_finite() {
        let mut state = TitleState::default();
        state.apply(
            &TitleAction::Times {
                fade_in: i32::MAX,
                stay: i32::MAX,
                fade_out: i32::MAX,
            },
            &lang(),
        );
        state.apply(&title("x"), &lang());
        assert!(state.total().is_finite());
        let mut ui = Ui::new();
        ui.begin(800, 600, 2.0);
        state.draw(
            &mut ui,
            &BitmapFont::from_atlas(&[]),
            crate::ui_style::UiStyle::default().titles,
        );
    }

    #[test]
    fn action_bar_expires_after_three_seconds() {
        let mut bar = ActionBar::default();
        bar.set("{\"text\":\"+5\"}", &lang());
        assert!(bar.is_showing());
        bar.advance(2.9);
        assert!(bar.is_showing());
        bar.advance(0.2);
        assert!(!bar.is_showing());
    }

    #[test]
    fn action_bar_drops_component_styles_but_keeps_section_codes() {
        let mut bar = ActionBar::default();
        bar.set(
            "{\"text\":\"Hi \",\"color\":\"red\",\"bold\":true,\"extra\":[{\"text\":\"\u{a7}6there\",\"color\":\"blue\"}]}",
            &lang(),
        );
        let line = bar.line().unwrap();
        assert_eq!(chat::plain(line.spans), "Hi there");
        let white = line.spans[0].color;
        assert!(!line.spans[0].format.bold);
        assert_eq!(line.spans.len(), 2);
        assert_eq!(line.spans[0].color, white);
        assert_ne!(line.spans[1].color, white);
    }

    #[test]
    fn rainbow_overlay_changes_colour_while_it_shows() {
        let mut bar = ActionBar::default();
        bar.set_rainbow("{\"text\":\"Now playing\"}", &lang());
        let first = bar.line().unwrap().spans[0].color;
        bar.advance(0.5);
        assert_ne!(bar.line().unwrap().spans[0].color, first);
        bar.set("{\"text\":\"plain\"}", &lang());
        bar.advance(0.5);
        assert_eq!(
            bar.line().unwrap().spans[0].color,
            chat::parse("\"x\"", &lang())[0].color
        );
    }

    #[test]
    fn action_line_follows_the_vanilla_fade() {
        let mut bar = ActionBar::default();
        assert_eq!(bar.line(), None);
        bar.set("{\"text\":\"+5\"}", &lang());
        let line = bar.line().unwrap();
        assert_eq!(line.alpha, 1.0);
        assert_eq!(chat::plain(line.spans), "+5");
        bar.advance(2.9);
        let fading = bar.line().unwrap();
        assert!(fading.alpha > 0.0 && fading.alpha < 1.0);
        bar.advance(0.1);
        assert_eq!(bar.line(), None);
    }
}
