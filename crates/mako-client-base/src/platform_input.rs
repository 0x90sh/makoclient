//! What macOS does differently with the keyboard, the mouse and the window, in one place for both game versions.
//! On the other systems every call here passes its input through or makes the plain winit call.

use winit::event::{
    DeviceId, ElementState, Ime, KeyEvent, Modifiers, MouseButton, MouseScrollDelta, WindowEvent,
};
use winit::keyboard::{Key, KeyCode, ModifiersState, PhysicalKey};
use winit::window::Window;

const MAC: bool = cfg!(target_os = "macos");

#[derive(Debug, Default)]
pub struct PlatformInput {
    /// The modifiers as held on the keyboard, before Command counts as Control.
    keys: ModifiersState,
    right_click: bool,
    typing: bool,
    last_key: Option<(DeviceId, KeyEvent)>,
}

impl PlatformInput {
    /// Turns an event into what the game expects from the other systems. Call it first in `window_event`;
    /// `grabbed` is true while the game holds the cursor.
    pub fn event(&mut self, event: WindowEvent, grabbed: bool) -> WindowEvent {
        if MAC {
            self.translate(event, grabbed)
        } else {
            event
        }
    }

    fn translate(&mut self, event: WindowEvent, grabbed: bool) -> WindowEvent {
        match event {
            WindowEvent::ModifiersChanged(modifiers) => {
                self.keys = modifiers.state();
                WindowEvent::ModifiersChanged(Modifiers::from(command_as_control(self.keys)))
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
            WindowEvent::KeyboardInput {
                device_id,
                event,
                is_synthetic,
            } => {
                if event.state.is_pressed() {
                    self.last_key = Some((device_id, event.clone()));
                }
                WindowEvent::KeyboardInput {
                    device_id,
                    event,
                    is_synthetic,
                }
            }
            WindowEvent::Ime(Ime::Commit(text)) => self.typed(text),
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
    fn typed(&self, text: String) -> WindowEvent {
        let Some((device_id, mut event)) = self.last_key.clone() else {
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

    /// Lets dead keys (´ then e) and input methods compose text while a text field has the keyboard. winit does
    /// that by itself on the other systems. Keep it off elsewhere: an input method swallows bound keys.
    pub fn typing(&mut self, window: &Window, typing: bool) {
        if MAC && self.typing != typing {
            self.typing = typing;
            window.set_ime_allowed(typing);
        }
    }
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
        let touchpad = MouseScrollDelta::PixelDelta(winit::dpi::PhysicalPosition::new(0.0, 3.0));
        assert_eq!(wheel(touchpad, true, true), touchpad);
    }
}
