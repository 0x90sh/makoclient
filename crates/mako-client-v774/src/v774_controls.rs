// Keyboard and mouse state for the windowed 1.21.11 client.
//
// The binds, mouse sensitivity, mouse inversion and field of view come from the
// same options.txt the 1.8.9 client writes, so a player's controls carry over
// between versions. Movement keys are held state; everything else is reported
// back to the game loop as the actions a press or release triggered.

use mako_physics_v774::Input;
use mako_render::MoveInput;
use winit::keyboard::KeyCode;

use crate::game_options::GameOptions;
use crate::keybinds::{Action, Bind, KeyBinds};
use crate::v774_settings::{ModernBind, Setting};

// Vanilla look scale: (sensitivity * 0.6 + 0.2)^3 * 8, times 0.15 degrees per pixel. The real client
// widens these two from single precision and works in double precision up to the last step
// (`1.21.11-mouse-look`: any other mix misses the last bits of the look in some frames).
const SENSITIVITY_FACTOR: f64 = 0.6f32 as f64;
const SENSITIVITY_BASE: f64 = 0.2f32 as f64;
const DEGREES_PER_UNIT: f32 = 0.15;

#[derive(Debug, Clone)]
pub struct Controls {
    binds: KeyBinds,
    sensitivity: f64,
    invert: bool,
    invert_x: bool,
    toggle_sneak: bool,
    toggle_sprint: bool,
    forward: bool,
    back: bool,
    left: bool,
    right: bool,
    jump: bool,
    sneak: bool,
    sprint_key: bool,
    toolbar_binds: [Bind; 2],
    toolbar_held: [bool; 2],
    /// Sneak and sprint were switched on when a screen took the keys: they come back with them.
    sneak_waits: bool,
    sprint_waits: bool,
}

/// What a hotbar key does to the saved hotbars while one of their keys is held.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Toolbar {
    Load,
    Save,
}

impl Controls {
    pub fn new(options: &GameOptions) -> Self {
        let mut controls = Self {
            binds: KeyBinds::default(),
            sensitivity: 0.5,
            invert: false,
            invert_x: false,
            toggle_sneak: false,
            toggle_sprint: false,
            forward: false,
            back: false,
            left: false,
            right: false,
            jump: false,
            sneak: false,
            sprint_key: false,
            toolbar_binds: [Bind::None; 2],
            toolbar_held: [false; 2],
            sneak_waits: false,
            sprint_waits: false,
        };
        controls.apply_options(options);
        controls
    }

    pub fn apply_options(&mut self, options: &GameOptions) {
        self.binds = options.keys.clone();
        self.sensitivity = as_written(options.sensitivity);
        self.invert = options.invert_mouse;
        self.invert_x = options.modern.on(Setting::InvertMouseX);
        self.toggle_sneak = options.modern.on(Setting::ToggleCrouch);
        self.toggle_sprint = options.modern.on(Setting::ToggleSprint);
        self.toolbar_binds = [ModernBind::LoadToolbar, ModernBind::SaveToolbar]
            .map(|bind| options.modern.bind(bind));
    }

    /// Releases every held key, for example when a screen takes the input.
    pub fn clear(&mut self) {
        self.sneak_waits |= self.sneak_toggled();
        self.sprint_waits |= self.sprint_toggled();
        self.forward = false;
        self.back = false;
        self.left = false;
        self.right = false;
        self.jump = false;
        self.sneak = false;
        self.sprint_key = false;
        self.toolbar_held = [false; 2];
    }

    /// A death without its screen lets go of sneak and sprint, and only a key that is still down
    /// brings them back (`102_`, `103_` and `108_` in `1.21.11-held-keys`).
    pub fn die(&mut self) {
        self.sneak = false;
        self.sprint_key = false;
        self.sneak_waits = false;
        self.sprint_waits = false;
    }

    /// Loading wins when both keys are held (`1.21.11-creative-hotbars`).
    pub fn toolbar(&self) -> Option<Toolbar> {
        match self.toolbar_held {
            [true, _] => Some(Toolbar::Load),
            [_, true] => Some(Toolbar::Save),
            _ => None,
        }
    }

    /// Applies the keys still physically held when the game takes the input back, whatever they are
    /// bound to; `held` has no mouse button, those have to be pressed again. Toggled sneak and
    /// sprint come back as they were, held or not (`1.21.11-held-keys`). Returns what else the keys
    /// are bound to, for the caller to hold again.
    pub fn resume(&mut self, held: &[Bind]) -> Vec<Action> {
        if std::mem::take(&mut self.sneak_waits) && self.toggle_sneak {
            self.sneak = true;
        }
        if std::mem::take(&mut self.sprint_waits) && self.toggle_sprint {
            self.sprint_key = true;
        }
        let mut others = Vec::new();
        for bind in held {
            if *bind == Bind::None {
                continue;
            }
            for (toolbar, down) in self.toolbar_binds.iter().zip(&mut self.toolbar_held) {
                *down |= toolbar == bind;
            }
            let actions: Vec<Action> = Action::ALL
                .into_iter()
                .filter(|action| self.binds.get(*action) == *bind)
                .collect();
            for action in actions {
                match action {
                    Action::Forward => self.forward = true,
                    Action::Back => self.back = true,
                    Action::Left => self.left = true,
                    Action::Right => self.right = true,
                    Action::Jump => self.jump = true,
                    Action::Sneak if !self.toggle_sneak => self.sneak = true,
                    Action::Sprint if !self.toggle_sprint => self.sprint_key = true,
                    _ => others.push(action),
                }
            }
        }
        others
    }

    /// The action of a bind that works whatever screen is open: screenshot and fullscreen.
    pub fn works_everywhere(&self, bind: Bind) -> Option<Action> {
        [Action::Screenshot, Action::Fullscreen]
            .into_iter()
            .find(|&action| bind != Bind::None && self.binds.get(action) == bind)
    }

    /// Records a key or mouse button change and returns the actions bound to it.
    /// Held movement keys update the state here; the caller handles the rest.
    pub fn bind_changed(&mut self, bind: Bind, pressed: bool, repeat: bool) -> Vec<Action> {
        if bind == Bind::None {
            return Vec::new();
        }
        for (at, toolbar) in self.toolbar_binds.into_iter().enumerate() {
            if toolbar == bind {
                self.toolbar_held[at] = pressed;
            }
        }
        let actions: Vec<Action> = Action::ALL
            .into_iter()
            .filter(|action| self.binds.get(*action) == bind)
            .collect();
        for action in &actions {
            match action {
                Action::Forward => self.forward = pressed,
                Action::Back => self.back = pressed,
                Action::Left => self.left = pressed,
                Action::Right => self.right = pressed,
                Action::Jump => self.jump = pressed,
                Action::Sneak => {
                    Self::hold_or_toggle(&mut self.sneak, self.toggle_sneak, pressed, repeat)
                }
                Action::Sprint => {
                    Self::hold_or_toggle(&mut self.sprint_key, self.toggle_sprint, pressed, repeat)
                }
                _ => {}
            }
        }
        actions
    }

    /// Hold mode follows the key; Toggle mode flips on each press.
    fn hold_or_toggle(state: &mut bool, toggle: bool, pressed: bool, repeat: bool) {
        if !toggle {
            *state = pressed;
        } else if pressed && !repeat {
            *state = !*state;
        }
    }

    pub fn input(&self) -> Input {
        Input {
            forward: self.forward,
            backward: self.back,
            left: self.left,
            right: self.right,
            jump: self.jump,
            shift: self.sneak,
            sprint: self.sprint_key,
            using_item: false,
        }
    }

    pub fn movement(&self) -> MoveInput {
        let axis = |positive: bool, negative: bool| f32::from(positive) - f32::from(negative);
        MoveInput {
            forward: axis(self.forward, self.back),
            right: axis(self.right, self.left),
            up: axis(self.jump, self.sneak),
        }
    }

    /// The keystrokes widget's keys; attack and use come from the caller.
    pub fn hud_keys(&self, attack: bool, use_item: bool) -> crate::hud_mods::Keys {
        crate::hud_mods::Keys {
            forward: self.forward,
            back: self.back,
            left: self.left,
            right: self.right,
            jump: self.jump,
            attack,
            use_item,
        }
    }

    /// Sprint is latched by the Toggle Sprint option.
    pub fn sprint_toggled(&self) -> bool {
        self.toggle_sprint && self.sprint_key
    }

    /// Sneak is latched by the Toggle Sneak option.
    pub fn sneak_toggled(&self) -> bool {
        self.toggle_sneak && self.sneak
    }

    pub fn fast(&self) -> bool {
        self.sprint_key
    }

    /// Yaw and pitch change in degrees for a raw mouse movement in pixels.
    pub fn look(&self, dx: f64, dy: f64) -> (f32, f32) {
        let f = self.sensitivity * SENSITIVITY_FACTOR + SENSITIVITY_BASE;
        let units = f * f * f * 8.0;
        let dy = if self.invert { -dy } else { dy };
        let dx = if self.invert_x { -dx } else { dx };
        (
            (dx * units) as f32 * DEGREES_PER_UNIT,
            (dy * units) as f32 * DEGREES_PER_UNIT,
        )
    }
}

/// Whether the repeats of a held key count as presses, as they do in the real client: they drop, use,
/// attack, open and close windows and switch a toggled key again (`1.21.11-held-keys`, `drop_held` and
/// the scenes after it). The keys that never repeated on the display it was recorded with don't.
pub fn repeats(key: KeyCode) -> bool {
    !matches!(
        key,
        KeyCode::ShiftLeft
            | KeyCode::ShiftRight
            | KeyCode::ControlLeft
            | KeyCode::ControlRight
            | KeyCode::AltLeft
            | KeyCode::AltRight
            | KeyCode::SuperLeft
            | KeyCode::SuperRight
            | KeyCode::CapsLock
    )
}

/// The number the options file has for this value: 0.73, not the 0.7300000190734863 the single
/// precision holds.
fn as_written(value: f32) -> f64 {
    value.to_string().parse().unwrap_or(f64::from(value))
}

/// How far one wheel event of `lines` turns a list or a page. Discrete Scrolling counts any
/// event as one step; Scroll Sensitivity multiplies it (`1.21.11-screens-wheel`).
pub fn scroll_amount(lines: f32, sensitivity: f32, discrete: bool) -> f32 {
    let lines = if discrete && lines != 0.0 {
        lines.signum()
    } else {
        lines
    };
    lines * sensitivity
}

/// The wheel over the hotbar, as the real client's held-slot packets show it
/// (`1.21.11-wheel`): the turns add up, a turn the other way drops what was left, and one
/// event moves one slot at most.
#[derive(Debug, Default)]
pub struct HotbarWheel {
    rest: f32,
}

impl HotbarWheel {
    /// The notches this event moves the hotbar by: -1, 0 or 1, positive for wheel up.
    pub fn turn(&mut self, lines: f32, sensitivity: f32, discrete: bool) -> i32 {
        let amount = scroll_amount(lines, sensitivity, discrete);
        if !amount.is_finite() || amount == 0.0 {
            return 0;
        }
        if self.rest * amount < 0.0 {
            self.rest = 0.0;
        }
        self.rest += amount;
        let whole = self.rest.trunc();
        self.rest -= whole;
        match whole {
            w if w > 0.0 => 1,
            w if w < 0.0 => -1,
            _ => 0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn controls() -> Controls {
        Controls::new(&GameOptions::default())
    }

    #[test]
    fn scrolling_follows_the_sensitivity_and_discrete_options() {
        assert_eq!(scroll_amount(2.0, 1.0, false), 2.0);
        assert_eq!(scroll_amount(-0.3, 1.0, true), -1.0);
        assert_eq!(scroll_amount(0.0, 1.0, true), 0.0);
        assert_eq!(scroll_amount(1.0, 3.0, false), 3.0);
    }

    /// The same wheel turns as the real client got, and the slot each tick told the server.
    /// The sensitivities are the values its option kept for 1, 0.5, 0.3, 3 and 10.
    #[test]
    #[allow(clippy::excessive_precision)]
    fn the_hotbar_wheel_moves_like_the_real_client() {
        let cases = [
            (
                include_str!("../../mako-difftest/scenarios/1.21.11-wheel/01_s100.json"),
                include_str!("../../mako-difftest/traces/1.21.11-wheel/s100.json"),
                1.0,
                false,
            ),
            (
                include_str!("../../mako-difftest/scenarios/1.21.11-wheel/02_s050.json"),
                include_str!("../../mako-difftest/traces/1.21.11-wheel/s050.json"),
                0.48977882,
                false,
            ),
            (
                include_str!("../../mako-difftest/scenarios/1.21.11-wheel/03_s030.json"),
                include_str!("../../mako-difftest/traces/1.21.11-wheel/s030.json"),
                0.29512092,
                false,
            ),
            (
                include_str!("../../mako-difftest/scenarios/1.21.11-wheel/04_s300.json"),
                include_str!("../../mako-difftest/traces/1.21.11-wheel/s300.json"),
                2.95120923,
                false,
            ),
            (
                include_str!("../../mako-difftest/scenarios/1.21.11-wheel/05_s100_discrete.json"),
                include_str!("../../mako-difftest/traces/1.21.11-wheel/s100_discrete.json"),
                1.0,
                true,
            ),
            (
                include_str!("../../mako-difftest/scenarios/1.21.11-wheel/06_s050_discrete.json"),
                include_str!("../../mako-difftest/traces/1.21.11-wheel/s050_discrete.json"),
                0.48977882,
                true,
            ),
            (
                include_str!("../../mako-difftest/scenarios/1.21.11-wheel/07_s300_discrete.json"),
                include_str!("../../mako-difftest/traces/1.21.11-wheel/s300_discrete.json"),
                2.95120923,
                true,
            ),
            (
                include_str!("../../mako-difftest/scenarios/1.21.11-wheel/08_s1000.json"),
                include_str!("../../mako-difftest/traces/1.21.11-wheel/s1000.json"),
                10.0,
                false,
            ),
            // Three seconds between two turns: what was left is still there.
            (
                include_str!("../../mako-difftest/scenarios/1.21.11-wheel/09_idle.json"),
                include_str!("../../mako-difftest/traces/1.21.11-wheel/idle.json"),
                1.0,
                false,
            ),
        ];
        for (scenario, trace, sensitivity, discrete) in cases {
            let scenario: serde_json::Value = serde_json::from_str(scenario).unwrap();
            let trace: serde_json::Value = serde_json::from_str(trace).unwrap();
            let real: Vec<(u64, i64)> = trace["held"]
                .as_array()
                .unwrap()
                .iter()
                .map(|held| {
                    (
                        held["tick"].as_u64().unwrap(),
                        held["slot"].as_i64().unwrap(),
                    )
                })
                .collect();
            let mut wheel = HotbarWheel::default();
            let (mut tick, mut slot, mut ours) = (0, 0_i64, Vec::new());
            for step in scenario["steps"].as_array().unwrap() {
                let before = slot;
                for lines in step["scroll"].as_array().into_iter().flatten() {
                    let lines = lines.as_f64().unwrap() as f32;
                    let notches = wheel.turn(lines, sensitivity, discrete);
                    slot = (slot - i64::from(notches)).rem_euclid(9);
                }
                if slot != before {
                    ours.push((tick, slot));
                }
                tick += step["ticks"].as_u64().unwrap();
            }
            assert_eq!(ours, real, "{}", trace["scenario"]);
        }
    }

    #[test]
    fn only_screenshot_and_fullscreen_work_under_a_screen() {
        let c = controls();
        let under = |code| c.works_everywhere(Bind::Key(code));
        assert_eq!(under(KeyCode::F2), Some(Action::Screenshot));
        assert_eq!(under(KeyCode::F11), Some(Action::Fullscreen));
        assert_eq!(under(KeyCode::F5), None);
        assert_eq!(c.works_everywhere(Bind::None), None);
    }

    #[test]
    fn default_binds_drive_movement() {
        let mut c = controls();
        let actions = c.bind_changed(Bind::Key(KeyCode::KeyW), true, false);
        assert_eq!(actions, vec![Action::Forward]);
        c.bind_changed(Bind::Key(KeyCode::Space), true, false);
        c.bind_changed(Bind::Key(KeyCode::ShiftLeft), true, false);
        let input = c.input();
        assert!(input.forward && input.jump && input.shift && !input.sprint);
    }

    #[test]
    fn resume_reapplies_held_movement_keys_only() {
        let mut c = controls();
        let held = [Bind::Key(winit::keyboard::KeyCode::KeyW), Bind::Mouse(0)];
        c.resume(&held);
        assert_eq!(c.movement().forward, 1.0);
        assert!(!c.input().shift);
    }

    #[test]
    fn resume_leaves_toggled_sneak_alone() {
        let mut c = controls();
        c.toggle_sneak = true;
        c.resume(&[Bind::Key(winit::keyboard::KeyCode::ShiftLeft)]);
        assert!(!c.sneak_toggled());
        assert!(!c.input().shift);
    }

    /// `01_list_through_chest`, `60_dig_on_a_key_through_chest`, `61_eat_on_a_key_through_chest`.
    #[test]
    fn resume_names_the_other_keys_that_are_still_down() {
        let mut options = GameOptions::default();
        options.apply_lines("key_key.attack:key.keyboard.g");
        let mut c = Controls::new(&options);
        let held = [KeyCode::Tab, KeyCode::KeyG, KeyCode::KeyW, KeyCode::KeyC].map(Bind::Key);
        assert_eq!(c.resume(&held), [Action::PlayerList, Action::Attack]);
        assert_eq!(c.toolbar(), Some(Toolbar::Save));
        assert!(c.resume(&[Bind::None]).is_empty());
    }

    /// `55_toggled_sneak_through_chest` to `59`, `75` to `80`.
    #[test]
    fn a_toggled_key_comes_back_with_the_keys_of_the_game() {
        let mut c = controls();
        (c.toggle_sneak, c.toggle_sprint) = (true, true);
        for code in [KeyCode::ShiftLeft, KeyCode::ControlLeft] {
            c.bind_changed(Bind::Key(code), true, false);
            c.bind_changed(Bind::Key(code), false, false);
        }
        assert!(c.sneak_toggled() && c.sprint_toggled());
        // A second screen opens before the game had the keys back.
        c.clear();
        c.clear();
        assert_eq!(c.input(), Input::default());
        c.resume(&[]);
        assert!(c.sneak_toggled() && c.sprint_toggled());
        // Switched off, it stays off, also with its key down.
        c.bind_changed(Bind::Key(KeyCode::ShiftLeft), true, false);
        c.clear();
        c.resume(&[Bind::Key(KeyCode::ShiftLeft)]);
        assert!(!c.sneak_toggled() && c.sprint_toggled());
    }

    /// `102_toggled_sneak_immediate_respawn`, `108_keys_held_through_immediate_respawn`.
    #[test]
    fn a_death_without_its_screen_forgets_the_toggled_keys() {
        let mut c = controls();
        c.toggle_sprint = true;
        for code in [KeyCode::KeyA, KeyCode::ShiftLeft, KeyCode::ControlLeft] {
            c.bind_changed(Bind::Key(code), true, false);
        }
        c.die();
        assert_eq!(
            c.input(),
            Input {
                left: true,
                ..Input::default()
            }
        );
        c.clear();
        c.resume(&[Bind::Key(KeyCode::ShiftLeft)]);
        assert!(c.input().shift && !c.input().sprint);
    }

    #[test]
    fn keys_repeat_but_shift_and_control_do_not() {
        assert!(repeats(KeyCode::KeyQ) && repeats(KeyCode::Tab) && repeats(KeyCode::F5));
        assert!(!repeats(KeyCode::ShiftLeft) && !repeats(KeyCode::ControlRight));
    }

    #[test]
    fn clear_releases_everything() {
        let mut c = controls();
        c.bind_changed(Bind::Key(KeyCode::KeyW), true, false);
        c.bind_changed(Bind::Key(KeyCode::ControlLeft), true, false);
        c.clear();
        assert_eq!(c.input(), Input::default());
    }

    #[test]
    fn default_sensitivity_matches_vanilla() {
        let c = controls();
        // The widened 0.6 and 0.2 make it a little more than 0.15 degrees a pixel.
        assert_eq!(c.look(10.0, 4.0), (1.500_000_2, 0.600_000_1));
    }

    #[test]
    fn inverted_mouse_flips_pitch_only() {
        let mut options = GameOptions::default();
        options.invert_mouse = true;
        let c = Controls::new(&options);
        let (yaw, pitch) = c.look(10.0, 4.0);
        assert!((yaw - 1.5).abs() < 1e-6 && (pitch + 0.6).abs() < 1e-6);
    }

    #[test]
    fn invert_x_flips_yaw_only() {
        let mut options = GameOptions::default();
        options.modern.toggle(Setting::InvertMouseX);
        let c = Controls::new(&options);
        let (yaw, pitch) = c.look(10.0, 4.0);
        assert!((yaw + 1.5).abs() < 1e-6 && (pitch - 0.6).abs() < 1e-6);
    }

    #[test]
    fn toggle_sprint_latches_until_the_next_press() {
        let r = Bind::Key(KeyCode::ControlLeft);
        let mut options = GameOptions::default();
        options.modern.toggle(Setting::ToggleSprint);
        let mut c = Controls::new(&options);
        c.bind_changed(Bind::Key(KeyCode::KeyW), true, false);
        c.bind_changed(r, true, false);
        c.bind_changed(r, false, false);
        assert!(c.input().sprint, "released but still on");
        c.bind_changed(r, true, true);
        assert!(c.input().sprint, "key repeat does not flip");
        c.bind_changed(r, true, false);
        assert!(!c.input().sprint);
        // Hold mode follows the key.
        let mut c = Controls::new(&GameOptions::default());
        c.bind_changed(Bind::Key(KeyCode::KeyW), true, false);
        c.bind_changed(r, true, false);
        assert!(c.input().sprint);
        c.bind_changed(r, false, false);
        assert!(!c.input().sprint);
    }

    #[test]
    fn toggle_sneak_flips_on_each_press() {
        let shift = Bind::Key(KeyCode::ShiftLeft);
        let mut options = GameOptions::default();
        options.modern.toggle(Setting::ToggleCrouch);
        let mut c = Controls::new(&options);
        c.bind_changed(shift, true, false);
        c.bind_changed(shift, false, false);
        assert!(c.input().shift);
        c.bind_changed(shift, true, true);
        assert!(c.input().shift, "key repeat does not flip");
        c.bind_changed(shift, true, false);
        assert!(!c.input().shift);
    }

    #[test]
    fn rebinding_moves_the_action() {
        let mut options = GameOptions::default();
        options
            .keys
            .set(Action::Jump, Bind::Key(KeyCode::KeyJ))
            .unwrap();
        let mut c = Controls::new(&options);
        assert!(
            c.bind_changed(Bind::Key(KeyCode::Space), true, false)
                .is_empty()
        );
        assert_eq!(
            c.bind_changed(Bind::Key(KeyCode::KeyJ), true, false),
            vec![Action::Jump]
        );
        assert!(c.input().jump);
    }

    #[test]
    fn mouse_binds_report_attack_and_use() {
        let mut c = controls();
        assert_eq!(
            c.bind_changed(Bind::Mouse(0), true, false),
            vec![Action::Attack]
        );
        assert_eq!(
            c.bind_changed(Bind::Mouse(1), true, false),
            vec![Action::Use]
        );
        assert_eq!(
            c.bind_changed(Bind::Mouse(2), true, false),
            vec![Action::PickBlock]
        );
    }
}
