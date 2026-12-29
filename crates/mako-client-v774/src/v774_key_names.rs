//! The names of keys and mouse buttons as 1.21.11 shows them in the controls list, in the chat, on
//! signs and in "Press Left Shift to Dismount": a key that types a character shows that character in
//! capitals, every other one the text of the player's language.

use std::fmt::Write as _;

use mako_client_base::keybinds::{Bind, write_key_label};
use winit::keyboard::KeyCode;

use crate::v774_options::{Lang, compose};

/// The keys that type nothing: their entry in the language file behind `key.keyboard.` and the
/// English text.
const NAMED: &[(KeyCode, &str, &str)] = &[
    (KeyCode::Space, "space", "Space"),
    (KeyCode::Tab, "tab", "Tab"),
    (KeyCode::Enter, "enter", "Enter"),
    (KeyCode::Backspace, "backspace", "Backspace"),
    (KeyCode::Escape, "escape", "Escape"),
    (KeyCode::Insert, "insert", "Insert"),
    (KeyCode::Delete, "delete", "Delete"),
    (KeyCode::Home, "home", "Home"),
    (KeyCode::End, "end", "End"),
    (KeyCode::PageUp, "page.up", "Page Up"),
    (KeyCode::PageDown, "page.down", "Page Down"),
    (KeyCode::ArrowUp, "up", "Up Arrow"),
    (KeyCode::ArrowDown, "down", "Down Arrow"),
    (KeyCode::ArrowLeft, "left", "Left Arrow"),
    (KeyCode::ArrowRight, "right", "Right Arrow"),
    (KeyCode::CapsLock, "caps.lock", "Caps Lock"),
    (KeyCode::ScrollLock, "scroll.lock", "Scroll Lock"),
    (KeyCode::NumLock, "num.lock", "Num Lock"),
    (KeyCode::PrintScreen, "print.screen", "Print Screen"),
    (KeyCode::Pause, "pause", "Pause"),
    (KeyCode::ContextMenu, "menu", "Menu"),
    (KeyCode::ShiftLeft, "left.shift", "Left Shift"),
    (KeyCode::ShiftRight, "right.shift", "Right Shift"),
    (KeyCode::ControlLeft, "left.control", "Left Control"),
    (KeyCode::ControlRight, "right.control", "Right Control"),
    (KeyCode::AltLeft, "left.alt", "Left Alt"),
    (KeyCode::AltRight, "right.alt", "Right Alt"),
    (KeyCode::SuperLeft, "left.win", "Left Win"),
    (KeyCode::SuperRight, "right.win", "Right Win"),
    (KeyCode::NumpadEnter, "keypad.enter", "Keypad Enter"),
    (KeyCode::F1, "f1", "F1"),
    (KeyCode::F2, "f2", "F2"),
    (KeyCode::F3, "f3", "F3"),
    (KeyCode::F4, "f4", "F4"),
    (KeyCode::F5, "f5", "F5"),
    (KeyCode::F6, "f6", "F6"),
    (KeyCode::F7, "f7", "F7"),
    (KeyCode::F8, "f8", "F8"),
    (KeyCode::F9, "f9", "F9"),
    (KeyCode::F10, "f10", "F10"),
    (KeyCode::F11, "f11", "F11"),
    (KeyCode::F12, "f12", "F12"),
    (KeyCode::F13, "f13", "F13"),
    (KeyCode::F14, "f14", "F14"),
    (KeyCode::F15, "f15", "F15"),
    (KeyCode::F16, "f16", "F16"),
    (KeyCode::F17, "f17", "F17"),
    (KeyCode::F18, "f18", "F18"),
    (KeyCode::F19, "f19", "F19"),
    (KeyCode::F20, "f20", "F20"),
    (KeyCode::F21, "f21", "F21"),
    (KeyCode::F22, "f22", "F22"),
    (KeyCode::F23, "f23", "F23"),
    (KeyCode::F24, "f24", "F24"),
    (KeyCode::F25, "f25", "F25"),
];

/// The keys that type a character, with the one of an American keyboard.
const TYPED: &[(KeyCode, char)] = &[
    (KeyCode::KeyA, 'A'),
    (KeyCode::KeyB, 'B'),
    (KeyCode::KeyC, 'C'),
    (KeyCode::KeyD, 'D'),
    (KeyCode::KeyE, 'E'),
    (KeyCode::KeyF, 'F'),
    (KeyCode::KeyG, 'G'),
    (KeyCode::KeyH, 'H'),
    (KeyCode::KeyI, 'I'),
    (KeyCode::KeyJ, 'J'),
    (KeyCode::KeyK, 'K'),
    (KeyCode::KeyL, 'L'),
    (KeyCode::KeyM, 'M'),
    (KeyCode::KeyN, 'N'),
    (KeyCode::KeyO, 'O'),
    (KeyCode::KeyP, 'P'),
    (KeyCode::KeyQ, 'Q'),
    (KeyCode::KeyR, 'R'),
    (KeyCode::KeyS, 'S'),
    (KeyCode::KeyT, 'T'),
    (KeyCode::KeyU, 'U'),
    (KeyCode::KeyV, 'V'),
    (KeyCode::KeyW, 'W'),
    (KeyCode::KeyX, 'X'),
    (KeyCode::KeyY, 'Y'),
    (KeyCode::KeyZ, 'Z'),
    (KeyCode::Digit0, '0'),
    (KeyCode::Digit1, '1'),
    (KeyCode::Digit2, '2'),
    (KeyCode::Digit3, '3'),
    (KeyCode::Digit4, '4'),
    (KeyCode::Digit5, '5'),
    (KeyCode::Digit6, '6'),
    (KeyCode::Digit7, '7'),
    (KeyCode::Digit8, '8'),
    (KeyCode::Digit9, '9'),
    (KeyCode::Backquote, '`'),
    (KeyCode::Minus, '-'),
    (KeyCode::Equal, '='),
    (KeyCode::BracketLeft, '['),
    (KeyCode::BracketRight, ']'),
    (KeyCode::Backslash, '\\'),
    (KeyCode::Semicolon, ';'),
    (KeyCode::Quote, '\''),
    (KeyCode::Comma, ','),
    (KeyCode::Period, '.'),
    (KeyCode::Slash, '/'),
    (KeyCode::IntlBackslash, '<'),
    (KeyCode::Numpad0, '0'),
    (KeyCode::Numpad1, '1'),
    (KeyCode::Numpad2, '2'),
    (KeyCode::Numpad3, '3'),
    (KeyCode::Numpad4, '4'),
    (KeyCode::Numpad5, '5'),
    (KeyCode::Numpad6, '6'),
    (KeyCode::Numpad7, '7'),
    (KeyCode::Numpad8, '8'),
    (KeyCode::Numpad9, '9'),
    (KeyCode::NumpadAdd, '+'),
    (KeyCode::NumpadSubtract, '-'),
    (KeyCode::NumpadMultiply, '*'),
    (KeyCode::NumpadDivide, '/'),
    (KeyCode::NumpadDecimal, '.'),
    (KeyCode::NumpadEqual, '='),
];

/// The keys of the number block, which no layout moves.
fn on_the_number_block(code: KeyCode) -> bool {
    matches!(
        code,
        KeyCode::Numpad0
            | KeyCode::Numpad1
            | KeyCode::Numpad2
            | KeyCode::Numpad3
            | KeyCode::Numpad4
            | KeyCode::Numpad5
            | KeyCode::Numpad6
            | KeyCode::Numpad7
            | KeyCode::Numpad8
            | KeyCode::Numpad9
            | KeyCode::NumpadAdd
            | KeyCode::NumpadSubtract
            | KeyCode::NumpadMultiply
            | KeyCode::NumpadDivide
            | KeyCode::NumpadDecimal
            | KeyCode::NumpadEqual
    )
}

/// What `code` types in the layout of the player's keyboard, where the system tells.
fn typed(code: KeyCode) -> Option<char> {
    use winit::platform::scancode::PhysicalKeyExtScancode;
    // Tests read the same on every keyboard.
    if cfg!(test) || on_the_number_block(code) {
        return None;
    }
    let scancode = winit::keyboard::PhysicalKey::Code(code).to_scancode()?;
    mako_sysmem::keyboard::typed_char(scancode).filter(|c| !c.is_whitespace() && !c.is_control())
}

/// The name of a bound key in the player's language, as the controls list shows it.
pub fn bind_name(bind: Bind, lang: &Lang) -> String {
    let mut name = String::new();
    write_bind(bind, lang, &mut name, &mut String::new());
    name
}

/// [`bind_name`] into `out`; `number` is room for the number of a mouse button.
pub fn write_bind(bind: Bind, lang: &Lang, out: &mut String, number: &mut String) {
    write_bind_typed(bind, lang, out, number, typed);
}

fn write_bind_typed(
    bind: Bind,
    lang: &Lang,
    out: &mut String,
    number: &mut String,
    typed: impl Fn(KeyCode) -> Option<char>,
) {
    let text = |key: &str| lang.get(key).map(String::as_str);
    match bind {
        Bind::None => out.push_str(text("key.keyboard.unknown").unwrap_or("Not Bound")),
        Bind::Mouse(0) => out.push_str(text("key.mouse.left").unwrap_or("Left Button")),
        Bind::Mouse(1) => out.push_str(text("key.mouse.right").unwrap_or("Right Button")),
        Bind::Mouse(2) => out.push_str(text("key.mouse.middle").unwrap_or("Middle Button")),
        Bind::Mouse(index) => {
            number.clear();
            let _ = write!(number, "{}", u32::from(index) + 1);
            compose(out, text("key.mouse").unwrap_or("Button %1$s"), &[number]);
        }
        Bind::Key(code) => {
            if let Some(&(_, us)) = TYPED.iter().find(|(key, _)| *key == code) {
                out.extend(typed(code).unwrap_or(us).to_uppercase());
            } else if let Some(&(_, key, english)) = NAMED.iter().find(|(key, ..)| *key == code) {
                number.clear();
                let _ = write!(number, "key.keyboard.{key}");
                out.push_str(text(number).unwrap_or(english));
            } else {
                write_key_label(out, code);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn german() -> Lang {
        [
            ("key.keyboard.space", "Leertaste"),
            ("key.keyboard.left.shift", "Umschalt links"),
            ("key.keyboard.keypad.0", "Num 0"),
            ("key.keyboard.keypad.enter", "Num Enter"),
            ("key.keyboard.semicolon", ";"),
            ("key.mouse", "Maustaste %1$s"),
            ("key.mouse.left", "Linksklick"),
        ]
        .map(|(key, text)| (key.to_string(), text.to_string()))
        .into()
    }

    /// Oracle run 52208173049.
    #[test]
    fn a_key_that_types_nothing_has_the_name_of_the_language() {
        let name = |code| bind_name(Bind::Key(code), &german());
        assert_eq!(name(KeyCode::Space), "Leertaste");
        assert_eq!(name(KeyCode::ShiftLeft), "Umschalt links");
        assert_eq!(name(KeyCode::NumpadEnter), "Num Enter");
        assert_eq!(name(KeyCode::Numpad0), "0", "not Num 0");
        assert_eq!(
            name(KeyCode::PageUp),
            "Page Up",
            "English when the language lacks it"
        );
        assert_eq!(bind_name(Bind::Mouse(0), &german()), "Linksklick");
        assert_eq!(bind_name(Bind::Mouse(3), &german()), "Maustaste 4");
        assert_eq!(bind_name(Bind::None, &german()), "Not Bound");
    }

    #[test]
    fn a_key_that_types_a_character_shows_what_the_layout_has_there() {
        let layout = |code| match code {
            KeyCode::KeyZ => Some('y'),
            KeyCode::Semicolon => Some('\u{f6}'),
            _ => None,
        };
        let name = |code| {
            let mut out = String::new();
            let mut number = String::new();
            write_bind_typed(Bind::Key(code), &german(), &mut out, &mut number, layout);
            out
        };
        assert_eq!(name(KeyCode::KeyZ), "Y");
        assert_eq!(name(KeyCode::Semicolon), "\u{d6}");
        assert_eq!(
            name(KeyCode::KeyA),
            "A",
            "the American one when the system does not say"
        );
        assert_eq!(name(KeyCode::Space), "Leertaste");
    }

    /// What a key types in a layout and the name the real client showed for it, with a German
    /// (oracle run 52302697450) and a French keyboard (52302717391).
    #[test]
    fn the_names_with_a_german_and_a_french_keyboard_are_the_recorded_ones() {
        use KeyCode as K;
        let german_keys = [
            (K::KeyY, 'z', "Z"),
            (K::KeyZ, 'y', "Y"),
            (K::Backquote, '^', "^"),
            (K::Minus, '\u{df}', "SS"),
            (K::Equal, '\u{b4}', "\u{b4}"),
            (K::BracketLeft, '\u{fc}', "\u{dc}"),
            (K::BracketRight, '+', "+"),
            (K::Backslash, '#', "#"),
            (K::Semicolon, '\u{f6}', "\u{d6}"),
            (K::Quote, '\u{e4}', "\u{c4}"),
            (K::Slash, '-', "-"),
            (K::IntlBackslash, '<', "<"),
        ];
        let french_keys = [
            (K::KeyA, 'q', "Q"),
            (K::KeyQ, 'a', "A"),
            (K::KeyW, 'z', "Z"),
            (K::KeyZ, 'w', "W"),
            (K::KeyM, ',', ","),
            (K::Backquote, '\u{b2}', "\u{b2}"),
            (K::Minus, ')', ")"),
            (K::Equal, '=', "="),
            (K::BracketLeft, '^', "^"),
            (K::BracketRight, '$', "$"),
            (K::Backslash, '*', "*"),
            (K::Semicolon, 'm', "M"),
            (K::Quote, '\u{f9}', "\u{d9}"),
            (K::Comma, ';', ";"),
            (K::Period, ':', ":"),
            (K::Slash, '!', "!"),
            (K::IntlBackslash, '<', "<"),
            (K::Digit0, '\u{e0}', "\u{c0}"),
            (K::Digit1, '&', "&"),
            (K::Digit2, '\u{e9}', "\u{c9}"),
            (K::Digit3, '"', "\""),
            (K::Digit4, '\'', "'"),
            (K::Digit5, '(', "("),
            (K::Digit6, '-', "-"),
            (K::Digit7, '\u{e8}', "\u{c8}"),
            (K::Digit8, '_', "_"),
            (K::Digit9, '\u{e7}', "\u{c7}"),
        ];
        for (code, typed, recorded) in german_keys.into_iter().chain(french_keys) {
            let (mut out, mut number) = (String::new(), String::new());
            let layout = |_| Some(typed);
            write_bind_typed(Bind::Key(code), &german(), &mut out, &mut number, layout);
            assert_eq!(out, recorded, "{code:?}");
        }
        // Both have a comma there, and the real client shows a point.
        assert!(on_the_number_block(K::NumpadDecimal));
        assert_eq!(bind_name(Bind::Key(K::NumpadDecimal), &german()), ".");
    }

    #[test]
    fn every_key_that_can_be_bound_has_one_name() {
        for (at, (code, ..)) in NAMED.iter().enumerate() {
            assert!(
                NAMED[..at].iter().all(|(other, ..)| other != code),
                "{code:?}"
            );
            assert!(TYPED.iter().all(|(other, _)| other != code), "{code:?}");
        }
    }
}
