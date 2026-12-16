pub const SHOW_TICKS: f32 = 40.0;
const FADE_TICKS: f32 = 10.0;
const TICKS_PER_SECOND: f32 = 20.0;
const NAME_LIFT: f32 = 59.0;
const NO_BARS_DROP: f32 = 14.0;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct HeldName {
    key: Option<(u16, String)>,
    remaining: f32,
}

impl HeldName {
    pub fn change(&mut self, held: Option<(u16, String)>) {
        match held {
            None => {
                self.key = None;
                self.remaining = 0.0;
            }
            Some(key) => {
                if self.key.as_ref() != Some(&key) {
                    self.remaining = SHOW_TICKS;
                    self.key = Some(key);
                }
            }
        }
    }

    pub fn advance(&mut self, dt: f32) {
        if self.remaining > 0.0 {
            self.remaining = (self.remaining - dt * TICKS_PER_SECOND).max(0.0);
        }
    }

    pub fn alpha(&self) -> Option<f32> {
        let alpha = ((self.remaining * 256.0 / FADE_TICKS) as i32).min(255);
        (alpha > 0).then_some(alpha as f32 / 255.0)
    }
}

pub fn name_top(height: f32, bars_drawn: bool) -> f32 {
    let drop = if bars_drawn { 0.0 } else { NO_BARS_DROP };
    height - NAME_LIFT + drop
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sword() -> Option<(u16, String)> {
        Some((276, "Iron Sword".to_string()))
    }

    #[test]
    fn nothing_shows_before_an_item_is_held() {
        let name = HeldName::default();
        assert_eq!(name.alpha(), None);
    }

    #[test]
    fn a_new_item_shows_for_forty_ticks_and_fades_over_the_last_ten() {
        let mut name = HeldName::default();
        name.change(sword());
        assert_eq!(name.alpha(), Some(1.0));
        name.advance(1.5);
        assert_eq!(name.alpha(), Some(1.0));
        name.advance(0.25);
        let fading = name.alpha().unwrap();
        assert!(fading > 0.0 && fading < 1.0);
        name.advance(0.3);
        assert_eq!(name.alpha(), None);
    }

    #[test]
    fn the_same_item_twice_does_not_restart_the_timer() {
        let mut name = HeldName::default();
        name.change(sword());
        name.advance(1.9);
        assert!(name.alpha().is_some());
        name.change(sword());
        name.advance(0.2);
        assert_eq!(name.alpha(), None);
    }

    #[test]
    fn a_different_item_or_name_restarts_the_timer() {
        let mut name = HeldName::default();
        name.change(sword());
        name.advance(2.5);
        assert_eq!(name.alpha(), None);
        name.change(Some((276, "Renamed".to_string())));
        assert_eq!(name.alpha(), Some(1.0));
        name.advance(2.5);
        name.change(Some((277, "Renamed".to_string())));
        assert_eq!(name.alpha(), Some(1.0));
    }

    #[test]
    fn an_empty_slot_clears_the_name() {
        let mut name = HeldName::default();
        name.change(sword());
        name.change(None);
        assert_eq!(name.alpha(), None);
        name.change(sword());
        assert_eq!(name.alpha(), Some(1.0));
    }

    #[test]
    fn the_name_sits_lower_when_the_survival_bars_are_not_drawn() {
        assert_eq!(name_top(240.0, true), 181.0);
        assert_eq!(name_top(240.0, false), 195.0);
    }
}
