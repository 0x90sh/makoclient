//! What macOS does differently with the keyboard, the mouse and the window, in one place for both game versions.
//! On the other systems every call here passes its input through or makes the plain winit call. Input methods
//! work the same everywhere.

use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};

use winit::dpi::{LogicalSize, PhysicalPosition, PhysicalSize, Size};
use winit::error::ExternalError;
use winit::event::{
    DeviceId, ElementState, Ime, KeyEvent, Modifiers, MouseButton, MouseScrollDelta, WindowEvent,
};
use winit::keyboard::{Key, KeyCode, ModifiersState, NamedKey, PhysicalKey};
use winit::window::{CursorGrabMode, Fullscreen, Window, WindowAttributes};

#[cfg(not(windows))]
mod other;
#[cfg(not(windows))]
pub use other::GameLoop;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::GameLoop;

#[cfg(target_os = "macos")]
mod mac;
#[cfg(not(target_os = "macos"))]
mod mac {
    pub fn start() {}

    pub fn mouse_counts() -> Option<(f64, f64)> {
        None
    }
}

const MAC: bool = cfg!(target_os = "macos");
const WINDOW_SIZE: (u32, u32) = (1280, 720);

/// The last key event of any window. Only winit can make one, so text that belongs to no key borrows it. The title
/// screen and the game it starts share it, because an input method keeps most keys for itself.
static LAST_KEY: Mutex<Option<(DeviceId, KeyEvent)>> = Mutex::new(None);

/// Whether changing the video mode of the monitor is offered. On macOS a borderless window already goes straight
/// to the display, the listed modes leave out the Retina ones, and winit aborts when the system refuses one.
pub const EXCLUSIVE_FULLSCREEN: bool = !MAC;

/// The game window. `pixels` asks for an exact size, as benchmarks need; without it the window is as large to
/// the eye on a Retina display as on any other.
pub fn window_attributes(title: impl Into<String>, pixels: Option<(u32, u32)>) -> WindowAttributes {
    mac::start();
    Window::default_attributes()
        .with_title(title)
        .with_window_icon(crate::window_icon::mako_icon())
        .with_inner_size(window_size(pixels, MAC))
}

fn window_size(pixels: Option<(u32, u32)>, points: bool) -> Size {
    let (width, height) = pixels.unwrap_or(WINDOW_SIZE);
    if pixels.is_none() && points {
        LogicalSize::new(width, height).into()
    } else {
        PhysicalSize::new(width, height).into()
    }
}

#[derive(Debug, Default)]
pub struct PlatformInput {
    /// The modifiers as held on the keyboard, before Command counts as Control.
    keys: ModifiersState,
    right_click: bool,
    /// The text field the window was last told of. `None` until it was told something.
    typing: Option<Option<[f32; 4]>>,
    raw: bool,
    skip_motion: bool,
    /// The mouse event being handled already turned the view.
    moved: bool,
    counts: (f64, f64),
    fullscreen: Option<bool>,
    /// Text that came before the first key event.
    waiting: String,
}

impl PlatformInput {
    /// Turns an event into what the game expects from the other systems. Call it first in `window_event`;
    /// `grabbed` is true while the game holds the cursor.
    pub fn event(&mut self, event: WindowEvent, grabbed: bool) -> WindowEvent {
        let event = self.compose(event);
        if MAC {
            self.translate(event, grabbed)
        } else {
            event
        }
    }

    fn compose(&mut self, event: WindowEvent) -> WindowEvent {
        match event {
            WindowEvent::Ime(Ime::Commit(text)) => self.typed(text),
            WindowEvent::KeyboardInput {
                device_id,
                event,
                is_synthetic,
            } => {
                *last_key() = Some((device_id, event.clone()));
                let waiting = std::mem::take(&mut self.waiting);
                if event.state.is_pressed() {
                    if taken(&event.logical_key) {
                        return WindowEvent::Ime(Ime::Preedit(String::new(), None));
                    }
                } else if !waiting.is_empty() {
                    // The release of the key that finished the word. The game never saw its press.
                    return self.typed(waiting);
                }
                WindowEvent::KeyboardInput {
                    device_id,
                    event,
                    is_synthetic,
                }
            }
            other => other,
        }
    }

    fn translate(&mut self, event: WindowEvent, grabbed: bool) -> WindowEvent {
        match event {
            WindowEvent::ModifiersChanged(modifiers) => {
                self.keys = modifiers.state();
                WindowEvent::ModifiersChanged(Modifiers::from(command_as_control(self.keys)))
            }
            WindowEvent::CursorMoved { .. } => {
                if grabbed {
                    self.cursor_moved(mac::mouse_counts);
                }
                event
            }
            WindowEvent::MouseWheel {
                device_id,
                delta,
                phase,
            } => WindowEvent::MouseWheel {
                device_id,
                delta: wheel(delta, self.keys.shift_key(), grabbed),
                phase,
            },
            WindowEvent::MouseInput {
                device_id,
                state,
                button: MouseButton::Left,
            } => WindowEvent::MouseInput {
                device_id,
                state,
                button: self.left_button(state, grabbed),
            },
            other => other,
        }
    }

    /// Control + click is the second button of a Mac, but only on screens: in the game Control is Sprint and
    /// the click is an attack.
    fn left_button(&mut self, state: ElementState, grabbed: bool) -> MouseButton {
        let right = match state {
            ElementState::Pressed => {
                self.right_click = !grabbed && self.keys.control_key();
                self.right_click
            }
            ElementState::Released => std::mem::take(&mut self.right_click),
        };
        if right {
            MouseButton::Right
        } else {
            MouseButton::Left
        }
    }

    /// Text from a dead key or an input method belongs to no key. It comes as a press of a key that nothing can
    /// be bound to, so every text field takes it like any other typed text.
    fn typed(&mut self, text: String) -> WindowEvent {
        let Some((device_id, mut event)) = last_key().clone() else {
            self.waiting.push_str(&text);
            return WindowEvent::Ime(Ime::Commit(text));
        };
        event.physical_key = PhysicalKey::Code(KeyCode::Convert);
        event.logical_key = Key::Character(text.as_str().into());
        event.text = Some(text.as_str().into());
        event.state = ElementState::Pressed;
        event.repeat = false;
        WindowEvent::KeyboardInput {
            device_id,
            event,
            is_synthetic: false,
        }
    }

    /// Holds the cursor; the caller hides it. `raw` asks for mouse counts without the acceleration of the system,
    /// which is what winit reports everywhere but on macOS.
    pub fn grab(&mut self, window: &Window, raw: bool) -> Result<(), ExternalError> {
        if MAC {
            // A locked cursor stays where it is. Outside the window the next click would go to another app.
            let size = window.inner_size();
            let middle = PhysicalPosition::new(size.width / 2, size.height / 2);
            if let Err(error) = window.set_cursor_position(middle) {
                log::debug!("cannot move the cursor to the centre: {error}");
            }
            self.start_look(raw && raw_mouse_allowed());
        }
        window
            .set_cursor_grab(CursorGrabMode::Locked)
            .or_else(|_| window.set_cursor_grab(CursorGrabMode::Confined))
    }

    fn start_look(&mut self, raw: bool) {
        self.raw = raw;
        self.skip_motion = true;
        self.moved = false;
        self.counts = (0.0, 0.0);
    }

    /// The movement to turn the view by for a `DeviceEvent::MouseMotion`.
    pub fn motion(&mut self, delta: (f64, f64)) -> Option<(f64, f64)> {
        if MAC {
            self.accept(delta, mac::mouse_counts)
        } else {
            Some(delta)
        }
    }

    fn accept(
        &mut self,
        delta: (f64, f64),
        counts: impl FnOnce() -> Option<(f64, f64)>,
    ) -> Option<(f64, f64)> {
        self.moved = true;
        // The first movement after the cursor went to the middle still contains that jump.
        if std::mem::take(&mut self.skip_motion) {
            return None;
        }
        // Remote desktops and other software mice have no counts of their own.
        Some(if self.raw {
            counts().unwrap_or(delta)
        } else {
            delta
        })
    }

    /// macOS scales a slow movement down to nothing, and winit then sends no `MouseMotion` for it. The cursor
    /// event of the same movement still comes, so its counts are taken there.
    fn cursor_moved(&mut self, counts: impl FnOnce() -> Option<(f64, f64)>) {
        if std::mem::take(&mut self.moved) || !self.raw || self.skip_motion {
            return;
        }
        if let Some((x, y)) = counts() {
            self.counts.0 += x;
            self.counts.1 += y;
        }
    }

    /// Movement that came without a `MouseMotion`. Ask after every `event` while the cursor is grabbed.
    pub fn slow_motion(&mut self) -> Option<(f64, f64)> {
        let counts = std::mem::take(&mut self.counts);
        (counts != (0.0, 0.0)).then_some(counts)
    }

    /// Lets input methods and dead keys (´ then e) compose text while the text field at `field` has the keyboard,
    /// and keeps the list of words an input method shows off it. `None` turns them off: an input method swallows
    /// bound keys.
    pub fn typing(&mut self, window: &Window, field: Option<[f32; 4]>) {
        let before = self.typing.replace(field);
        if before == Some(field) {
            return;
        }
        if before.map(|field| field.is_some()) != Some(field.is_some()) {
            self.waiting.clear();
            window.set_ime_allowed(field.is_some());
        }
        if let Some([x, y, width, height]) = field {
            window.set_ime_cursor_area(
                PhysicalPosition::new(x, y),
                PhysicalSize::new(width, height),
            );
        }
    }

    /// Another `PlatformInput` had the window, so what this one told it no longer holds.
    pub fn window_is_back(&mut self) {
        self.typing = None;
        self.waiting.clear();
    }
}

fn last_key() -> MutexGuard<'static, Option<(DeviceId, KeyEvent)>> {
    LAST_KEY.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Windows still reports the keys an input method takes for itself, as `Process`: Enter picks a word there and
/// must not send the message.
fn taken(key: &Key) -> bool {
    *key == Key::Named(NamedKey::Process)
}

impl PlatformInput {
    /// Control + Command + F, the fullscreen shortcut of macOS. The system keeps F11 for Show Desktop.
    pub fn fullscreen_key(&self, event: &WindowEvent) -> bool {
        MAC && self
            .keys
            .contains(ModifiersState::CONTROL | ModifiersState::SUPER)
            && matches!(event, WindowEvent::KeyboardInput { event, .. }
                if event.state.is_pressed()
                    && !event.repeat
                    && event.physical_key == PhysicalKey::Code(KeyCode::KeyF))
    }

    /// The new state when the window went fullscreen or came back since the last call. On macOS the green window
    /// button does that without the game, whose Fullscreen option then has to follow.
    pub fn fullscreen_change(&mut self, window: &Window) -> Option<bool> {
        if MAC {
            self.changed_to(window.fullscreen().as_ref())
        } else {
            None
        }
    }

    fn changed_to(&mut self, fullscreen: Option<&Fullscreen>) -> Option<bool> {
        let now = fullscreen.is_some();
        self.fullscreen
            .replace(now)
            .is_some_and(|before| before != now)
            .then_some(now)
    }
}

/// `MAKO_RAW_MOUSE=0` keeps the acceleration of macOS, for comparing the two.
fn raw_mouse_allowed() -> bool {
    static ALLOWED: OnceLock<bool> = OnceLock::new();
    *ALLOWED.get_or_init(|| std::env::var_os("MAKO_RAW_MOUSE").is_none_or(|value| value != "0"))
}

/// Command takes the place of Control in Mac shortcuts, as in the vanilla client. Control keeps working.
fn command_as_control(mut keys: ModifiersState) -> ModifiersState {
    if keys.super_key() {
        keys.insert(ModifiersState::CONTROL);
    }
    keys
}

/// macOS reports a slow click of a mouse wheel as a tenth of a line and a fast one as many lines, and turns the
/// wheel sideways while Shift is held. A click is at least one line here, and exactly one step in the hotbar.
fn wheel(delta: MouseScrollDelta, shift: bool, grabbed: bool) -> MouseScrollDelta {
    let MouseScrollDelta::LineDelta(x, y) = delta else {
        return delta;
    };
    let (x, y) = if shift && y == 0.0 { (0.0, x) } else { (x, y) };
    let most = if grabbed { 1.0 } else { f32::MAX };
    let whole = |lines: f32| {
        if lines == 0.0 {
            0.0
        } else {
            lines.signum() * lines.abs().round().clamp(1.0, most)
        }
    };
    MouseScrollDelta::LineDelta(whole(x), whole(y))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn click(input: &mut PlatformInput, state: ElementState, grabbed: bool) -> MouseButton {
        let event = WindowEvent::MouseInput {
            device_id: DeviceId::dummy(),
            state,
            button: MouseButton::Left,
        };
        match input.translate(event, grabbed) {
            WindowEvent::MouseInput { button, .. } => button,
            other => panic!("unexpected event {other:?}"),
        }
    }

    fn hold(input: &mut PlatformInput, keys: ModifiersState) -> ModifiersState {
        match input.translate(WindowEvent::ModifiersChanged(keys.into()), false) {
            WindowEvent::ModifiersChanged(modifiers) => modifiers.state(),
            other => panic!("unexpected event {other:?}"),
        }
    }

    #[test]
    fn command_counts_as_control_and_control_still_works() {
        let mut input = PlatformInput::default();
        assert!(hold(&mut input, ModifiersState::SUPER).control_key());
        assert!(hold(&mut input, ModifiersState::CONTROL).control_key());
        assert!(!hold(&mut input, ModifiersState::SHIFT).control_key());
        assert!(!hold(&mut input, ModifiersState::empty()).control_key());
    }

    #[test]
    fn only_the_keys_an_input_method_takes_are_left_out() {
        assert!(taken(&Key::Named(NamedKey::Process)));
        assert!(!taken(&Key::Named(NamedKey::Enter)));
        assert!(!taken(&Key::Character("n".into())));
    }

    /// Only winit can make a key event, so what a key does with the text is not covered here.
    #[test]
    fn text_before_the_first_key_waits_for_one_while_the_window_stays() {
        let mut input = PlatformInput::default();
        for text in ["你", "好"] {
            input.event(WindowEvent::Ime(Ime::Commit(text.to_owned())), false);
        }
        assert_eq!(input.waiting, "你好");
        input.window_is_back();
        assert_eq!(input.waiting, "");
    }

    #[test]
    fn control_click_is_a_right_click_only_on_screens() {
        use ElementState::{Pressed, Released};
        let mut input = PlatformInput::default();
        hold(&mut input, ModifiersState::CONTROL);
        assert_eq!(click(&mut input, Pressed, false), MouseButton::Right);
        hold(&mut input, ModifiersState::empty());
        assert_eq!(click(&mut input, Released, false), MouseButton::Right);
        assert_eq!(click(&mut input, Pressed, false), MouseButton::Left);
        assert_eq!(click(&mut input, Released, false), MouseButton::Left);
        hold(&mut input, ModifiersState::CONTROL);
        assert_eq!(click(&mut input, Pressed, true), MouseButton::Left);
        assert_eq!(click(&mut input, Released, true), MouseButton::Left);
        hold(&mut input, ModifiersState::SUPER);
        assert_eq!(click(&mut input, Pressed, false), MouseButton::Left);
    }

    #[test]
    fn the_view_turns_by_mouse_counts_when_there_are_any() {
        let mut input = PlatformInput::default();
        input.start_look(true);
        assert_eq!(input.accept((640.0, 360.0), || Some((1.0, 0.0))), None);
        assert_eq!(
            input.accept((9.0, 4.0), || Some((3.0, 2.0))),
            Some((3.0, 2.0))
        );
        assert_eq!(input.accept((9.0, 4.0), || None), Some((9.0, 4.0)));
        input.start_look(false);
        input.accept((640.0, 360.0), || None);
        assert_eq!(
            input.accept((9.0, 4.0), || Some((3.0, 2.0))),
            Some((9.0, 4.0))
        );
    }

    #[test]
    fn a_movement_counts_once_and_slow_ones_are_not_lost() {
        let mut input = PlatformInput::default();
        input.start_look(true);
        input.accept((640.0, 360.0), || None);
        input.cursor_moved(|| Some((1.0, 0.0)));
        assert_eq!(input.slow_motion(), None);
        input.cursor_moved(|| Some((1.0, 0.0)));
        input.cursor_moved(|| Some((1.0, -1.0)));
        assert_eq!(input.slow_motion(), Some((2.0, -1.0)));
        assert_eq!(input.slow_motion(), None);
        input.start_look(false);
        input.accept((640.0, 360.0), || None);
        input.cursor_moved(|| None);
        input.cursor_moved(|| Some((1.0, 0.0)));
        assert_eq!(input.slow_motion(), None);
    }

    #[test]
    fn only_a_change_of_the_window_is_reported() {
        let mut input = PlatformInput::default();
        let full = Fullscreen::Borderless(None);
        assert_eq!(input.changed_to(None), None);
        assert_eq!(input.changed_to(None), None);
        assert_eq!(input.changed_to(Some(&full)), Some(true));
        assert_eq!(input.changed_to(Some(&full)), None);
        assert_eq!(input.changed_to(None), Some(false));
    }

    #[test]
    fn only_an_exact_size_is_in_pixels_on_a_retina_display() {
        let pixels = Size::from(PhysicalSize::new(1280u32, 720u32));
        assert_eq!(window_size(None, false), pixels);
        assert_eq!(window_size(Some((1280, 720)), true), pixels);
        let points = Size::from(LogicalSize::new(1280u32, 720u32));
        assert_eq!(window_size(None, true), points);
    }

    #[test]
    fn every_wheel_click_counts_and_shift_does_not_turn_it() {
        use MouseScrollDelta::LineDelta;
        assert_eq!(wheel(LineDelta(0.0, 0.1), false, true), LineDelta(0.0, 1.0));
        assert_eq!(
            wheel(LineDelta(0.0, -7.3), false, true),
            LineDelta(0.0, -1.0)
        );
        assert_eq!(
            wheel(LineDelta(0.0, -7.3), false, false),
            LineDelta(0.0, -7.0)
        );
        assert_eq!(
            wheel(LineDelta(-0.1, 0.0), true, true),
            LineDelta(0.0, -1.0)
        );
        assert_eq!(wheel(LineDelta(1.0, 0.0), false, true), LineDelta(1.0, 0.0));
        let touchpad = MouseScrollDelta::PixelDelta(PhysicalPosition::new(0.0, 3.0));
        assert_eq!(wheel(touchpad, true, true), touchpad);
    }
}
