pub(crate) const MOUSE_BASE: i32 = -100;
const MAX_MOUSE_BUTTONS: i32 = 16;
pub(crate) const RESERVED_CODE: i32 = 54;

const LETTERS: [i32; 26] = [
    30, 48, 46, 32, 18, 33, 34, 35, 23, 36, 37, 38, 50, 49, 24, 25, 16, 19, 31, 20, 22, 47, 17, 45,
    21, 44,
];
const KEYPAD_DIGITS: [i32; 10] = [82, 79, 80, 81, 75, 76, 77, 71, 72, 73];

const NAMED: &[(&str, i32)] = &[
    ("unknown", 0),
    ("escape", 1),
    ("minus", 12),
    ("equal", 13),
    ("backspace", 14),
    ("tab", 15),
    ("left.bracket", 26),
    ("right.bracket", 27),
    ("enter", 28),
    ("left.control", 29),
    ("semicolon", 39),
    ("apostrophe", 40),
    ("grave.accent", 41),
    ("left.shift", 42),
    ("backslash", 43),
    ("comma", 51),
    ("period", 52),
    ("slash", 53),
    ("right.shift", RESERVED_CODE),
    ("left.alt", 56),
    ("space", 57),
    ("caps.lock", 58),
    ("num.lock", 69),
    ("scroll.lock", 70),
    ("right.control", 157),
    ("print.screen", 183),
    ("right.alt", 184),
    ("pause", 197),
    ("home", 199),
    ("up", 200),
    ("page.up", 201),
    ("left", 203),
    ("right", 205),
    ("end", 207),
    ("down", 208),
    ("page.down", 209),
    ("insert", 210),
    ("delete", 211),
    ("left.win", 219),
    ("right.win", 220),
];

const KEYPAD_NAMED: &[(&str, i32)] = &[
    ("multiply", 55),
    ("subtract", 74),
    ("add", 78),
    ("decimal", 83),
    ("equal", 141),
    ("enter", 156),
    ("divide", 181),
];

pub(crate) fn from_name(name: &str) -> Option<i32> {
    let name = name.trim();
    if let Some(key) = name.strip_prefix("key.keyboard.") {
        return keyboard(key);
    }
    name.strip_prefix("key.mouse.").and_then(mouse)
}

const LWJGL_NAMED: &[(&str, i32)] = &[
    ("NONE", 0),
    ("ESCAPE", 1),
    ("MINUS", 12),
    ("EQUALS", 13),
    ("BACK", 14),
    ("TAB", 15),
    ("LBRACKET", 26),
    ("RBRACKET", 27),
    ("RETURN", 28),
    ("LCONTROL", 29),
    ("SEMICOLON", 39),
    ("APOSTROPHE", 40),
    ("GRAVE", 41),
    ("LSHIFT", 42),
    ("BACKSLASH", 43),
    ("COMMA", 51),
    ("PERIOD", 52),
    ("SLASH", 53),
    ("RSHIFT", RESERVED_CODE),
    ("MULTIPLY", 55),
    ("LMENU", 56),
    ("SPACE", 57),
    ("CAPITAL", 58),
    ("NUMLOCK", 69),
    ("SCROLL", 70),
    ("SUBTRACT", 74),
    ("ADD", 78),
    ("DECIMAL", 83),
    ("NUMPADEQUALS", 141),
    ("NUMPADENTER", 156),
    ("RCONTROL", 157),
    ("DIVIDE", 181),
    ("SYSRQ", 183),
    ("RMENU", 184),
    ("PAUSE", 197),
    ("HOME", 199),
    ("UP", 200),
    ("PRIOR", 201),
    ("LEFT", 203),
    ("RIGHT", 205),
    ("END", 207),
    ("DOWN", 208),
    ("NEXT", 209),
    ("INSERT", 210),
    ("DELETE", 211),
    ("LMETA", 219),
    ("RMETA", 220),
];

pub(crate) fn from_lwjgl_name(name: &str) -> Option<i32> {
    let key = name.trim().strip_prefix("KEY_")?;
    if let Some(pad) = key.strip_prefix("NUMPAD")
        && let &[c] = pad.as_bytes()
        && c.is_ascii_digit()
    {
        return Some(KEYPAD_DIGITS[usize::from(c - b'0')]);
    }
    match key.as_bytes() {
        [c] if c.is_ascii_uppercase() || c.is_ascii_digit() => {
            return keyboard(&key.to_ascii_lowercase());
        }
        [b'F', rest @ ..] if !rest.is_empty() && rest.iter().all(u8::is_ascii_digit) => {
            return keyboard(&key.to_ascii_lowercase());
        }
        _ => {}
    }
    lookup(LWJGL_NAMED, key)
}

pub(crate) fn is_code(code: i32) -> bool {
    code == 0
        || (1..=255).contains(&code)
        || (MOUSE_BASE..MOUSE_BASE + MAX_MOUSE_BUTTONS).contains(&code)
}

fn mouse(button: &str) -> Option<i32> {
    let index = match button {
        "left" => 0,
        "right" => 1,
        "middle" => 2,
        number => number.parse::<i32>().ok().filter(|n| *n >= 1)? - 1,
    };
    (index < MAX_MOUSE_BUTTONS).then_some(MOUSE_BASE + index)
}

fn keyboard(key: &str) -> Option<i32> {
    match key.as_bytes() {
        [c] if c.is_ascii_lowercase() => return Some(LETTERS[usize::from(c - b'a')]),
        [b'0'] => return Some(11),
        [c] if c.is_ascii_digit() => return Some(i32::from(c - b'0') + 1),
        _ => {}
    }
    if let Some(pad) = key.strip_prefix("keypad.") {
        if let &[c] = pad.as_bytes()
            && c.is_ascii_digit()
        {
            return Some(KEYPAD_DIGITS[usize::from(c - b'0')]);
        }
        return lookup(KEYPAD_NAMED, pad);
    }
    if let Some(number) = key.strip_prefix('f').and_then(|n| n.parse::<i32>().ok()) {
        return match number {
            1..=10 => Some(58 + number),
            11 | 12 => Some(76 + number),
            13..=18 => Some(87 + number),
            19 => Some(113),
            _ => None,
        };
    }
    lookup(NAMED, key)
}

fn lookup(table: &[(&str, i32)], name: &str) -> Option<i32> {
    table
        .iter()
        .find(|(known, _)| *known == name)
        .map(|(_, code)| *code)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn code(name: &str) -> Option<i32> {
        from_name(name)
    }

    #[test]
    fn letters_digits_and_function_keys_use_lwjgl2_codes() {
        assert_eq!(code("key.keyboard.w"), Some(17));
        assert_eq!(code("key.keyboard.a"), Some(30));
        assert_eq!(code("key.keyboard.z"), Some(44));
        assert_eq!(code("key.keyboard.q"), Some(16));
        assert_eq!(code("key.keyboard.1"), Some(2));
        assert_eq!(code("key.keyboard.9"), Some(10));
        assert_eq!(code("key.keyboard.0"), Some(11));
        assert_eq!(code("key.keyboard.f1"), Some(59));
        assert_eq!(code("key.keyboard.f10"), Some(68));
        assert_eq!(code("key.keyboard.f11"), Some(87));
        assert_eq!(code("key.keyboard.f12"), Some(88));
        assert_eq!(code("key.keyboard.f13"), Some(100));
        assert_eq!(code("key.keyboard.f15"), Some(102));
        assert_eq!(code("key.keyboard.f16"), Some(103));
        assert_eq!(code("key.keyboard.f17"), Some(104));
        assert_eq!(code("key.keyboard.f18"), Some(105));
        assert_eq!(code("key.keyboard.f19"), Some(113));
        assert_eq!(code("key.keyboard.f20"), None);
    }

    #[test]
    fn letters_follow_the_keyboard_rows() {
        let rows = [("qwertyuiop", 16), ("asdfghjkl", 30), ("zxcvbnm", 44)];
        for (letters, first) in rows {
            for (offset, letter) in letters.chars().enumerate() {
                assert_eq!(
                    code(&format!("key.keyboard.{letter}")),
                    Some(first + offset as i32),
                    "{letter}"
                );
            }
        }
    }

    #[test]
    fn named_keys_and_the_keypad_convert() {
        assert_eq!(code("key.keyboard.space"), Some(57));
        assert_eq!(code("key.keyboard.left.shift"), Some(42));
        assert_eq!(code("key.keyboard.left.control"), Some(29));
        assert_eq!(code("key.keyboard.left.alt"), Some(56));
        assert_eq!(code("key.keyboard.right.alt"), Some(184));
        assert_eq!(code("key.keyboard.right.control"), Some(157));
        assert_eq!(code("key.keyboard.right.shift"), Some(54));
        assert_eq!(code("key.keyboard.tab"), Some(15));
        assert_eq!(code("key.keyboard.enter"), Some(28));
        assert_eq!(code("key.keyboard.grave.accent"), Some(41));
        assert_eq!(code("key.keyboard.up"), Some(200));
        assert_eq!(code("key.keyboard.page.down"), Some(209));
        assert_eq!(code("key.keyboard.keypad.0"), Some(82));
        assert_eq!(code("key.keyboard.keypad.7"), Some(71));
        assert_eq!(code("key.keyboard.keypad.add"), Some(78));
        assert_eq!(code("key.keyboard.keypad.enter"), Some(156));
        assert_eq!(code("key.keyboard.unknown"), Some(0));
        assert_eq!(code("key.keyboard.nope"), None);
        assert_eq!(code("w"), None);
    }

    #[test]
    fn mouse_buttons_use_negative_codes() {
        assert_eq!(code("key.mouse.left"), Some(-100));
        assert_eq!(code("key.mouse.right"), Some(-99));
        assert_eq!(code("key.mouse.middle"), Some(-98));
        assert_eq!(code("key.mouse.4"), Some(-97));
        assert_eq!(code("key.mouse.5"), Some(-96));
        assert_eq!(code("key.mouse.99"), None);
        assert_eq!(code("key.mouse.0"), None);
        assert_eq!(code("key.mouse.x"), None);
    }

    #[test]
    fn lwjgl_constant_names_convert_to_codes() {
        let lwjgl = from_lwjgl_name;
        assert_eq!(lwjgl("KEY_R"), Some(19));
        assert_eq!(lwjgl("KEY_Z"), Some(44));
        assert_eq!(lwjgl("KEY_1"), Some(2));
        assert_eq!(lwjgl("KEY_0"), Some(11));
        assert_eq!(lwjgl("KEY_F4"), Some(62));
        assert_eq!(lwjgl("KEY_F12"), Some(88));
        assert_eq!(lwjgl("KEY_F19"), Some(113));
        assert_eq!(lwjgl("KEY_NUMPAD0"), Some(82));
        assert_eq!(lwjgl("KEY_NUMPAD9"), Some(73));
        assert_eq!(lwjgl("KEY_LSHIFT"), Some(42));
        assert_eq!(lwjgl("KEY_RSHIFT"), Some(54));
        assert_eq!(lwjgl("KEY_LCONTROL"), Some(29));
        assert_eq!(lwjgl("KEY_LMENU"), Some(56));
        assert_eq!(lwjgl("KEY_SPACE"), Some(57));
        assert_eq!(lwjgl("KEY_GRAVE"), Some(41));
        assert_eq!(lwjgl("KEY_UP"), Some(200));
        assert_eq!(lwjgl("KEY_NONE"), Some(0));
        assert_eq!(lwjgl("KEY_NOPE"), None);
        assert_eq!(lwjgl("KEY_F99X"), None);
        assert_eq!(lwjgl("R"), None);
        assert_eq!(lwjgl("key.keyboard.r"), None);
    }

    #[test]
    fn plain_numbers_are_checked_against_the_lwjgl2_range() {
        assert!(is_code(57) && is_code(0) && is_code(-100) && is_code(-85));
        assert!(!is_code(-101) && !is_code(256) && !is_code(-84));
    }
}
