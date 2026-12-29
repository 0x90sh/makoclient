//! What the keys of the player's keyboard type.

/// The character the key with the hardware `scancode` types without a modifier in the layout the
/// player uses, the accent for a key that waits for a letter. `None` when the system does not say.
#[cfg(windows)]
#[allow(unsafe_code)]
pub fn typed_char(scancode: u32) -> Option<char> {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        MAPVK_VK_TO_CHAR, MAPVK_VSC_TO_VK_EX, MapVirtualKeyW,
    };
    /// Set for a key that waits for a letter, like the circumflex.
    const WAITS: u32 = 1 << 31;
    // SAFETY: both calls take and return numbers only.
    let typed = unsafe {
        let key = MapVirtualKeyW(scancode, MAPVK_VSC_TO_VK_EX);
        MapVirtualKeyW(key, MAPVK_VK_TO_CHAR)
    };
    char::from_u32(typed & !WAITS).filter(|c| *c != '\0')
}

#[cfg(target_os = "linux")]
pub fn typed_char(scancode: u32) -> Option<char> {
    linux::typed_char(scancode)
}

#[cfg(not(any(windows, target_os = "linux")))]
pub fn typed_char(_scancode: u32) -> Option<char> {
    None
}

/// The X server knows the layout, under Wayland the one that comes with it for X programs.
#[cfg(target_os = "linux")]
mod linux {
    use std::sync::Mutex;
    use std::time::{Duration, Instant};

    use x11_dl::xlib::{XkbStateRec, Xlib};
    use xkeysym::{Keysym, key};

    /// X counts the keys of the kernel from 8 on.
    const FIRST_KEY: u32 = 8;
    const KEYS: usize = 256;
    /// A menu asks for every name in each frame, and the layout may change while it is open.
    const KEPT: Duration = Duration::from_secs(1);
    const USE_CORE_KEYBOARD: u32 = 0x100;

    type Layout = [Option<char>; KEYS];

    static LAYOUT: Mutex<Option<(Instant, Layout)>> = Mutex::new(None);

    pub fn typed_char(scancode: u32) -> Option<char> {
        let key = scancode.checked_add(FIRST_KEY)? as usize;
        let mut kept = LAYOUT.lock().ok()?;
        let layout = match &*kept {
            Some((read, layout)) if read.elapsed() < KEPT => layout,
            _ => {
                let layout = read_layout().unwrap_or([None; KEYS]);
                &kept.insert((Instant::now(), layout)).1
            }
        };
        *layout.get(key)?
    }

    /// `None` without an X server.
    #[allow(unsafe_code)]
    fn read_layout() -> Option<Layout> {
        let xlib = Xlib::open().ok()?;
        let mut layout = [None; KEYS];
        // SAFETY: the display is checked and closed here, nothing else uses it. The state is plain
        // numbers, for which zeros are a value, and Xlib only writes to it during the call.
        unsafe {
            let display = (xlib.XOpenDisplay)(std::ptr::null());
            if display.is_null() {
                return None;
            }
            let mut state: XkbStateRec = std::mem::zeroed();
            (xlib.XkbGetState)(display, USE_CORE_KEYBOARD, &mut state);
            for (code, typed) in layout.iter_mut().enumerate().skip(FIRST_KEY as usize) {
                let group = i32::from(state.group);
                let symbol = (xlib.XkbKeycodeToKeysym)(display, code as u8, group, 0);
                *typed = u32::try_from(symbol).ok().and_then(char_of);
            }
            (xlib.XCloseDisplay)(display);
        }
        Some(layout)
    }

    /// The character of an X key symbol, the accent for a key that waits for a letter.
    pub(super) fn char_of(symbol: u32) -> Option<char> {
        Some(match symbol {
            key::dead_grave => '`',
            key::dead_acute => '\u{b4}',
            key::dead_circumflex => '^',
            key::dead_tilde => '~',
            key::dead_macron => '\u{af}',
            key::dead_diaeresis => '\u{a8}',
            key::dead_abovering => '\u{b0}',
            key::dead_cedilla => '\u{b8}',
            _ => return Keysym::new(symbol).key_char(),
        })
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

    #[test]
    fn a_key_symbol_has_its_character() {
        use xkeysym::key;
        let char_of = linux::char_of;
        assert_eq!(char_of(key::z), Some('z'));
        assert_eq!(char_of(key::odiaeresis), Some('\u{f6}'));
        assert_eq!(char_of(key::ssharp), Some('\u{df}'));
        assert_eq!(char_of(key::dead_circumflex), Some('^'));
        assert_eq!(char_of(key::dead_acute), Some('\u{b4}'));
        assert_eq!(char_of(key::Shift_L), None);
    }

    /// With an X server on a German keyboard: the characters behind the names of the real client
    /// (oracle run 52302697450). The scancodes are the kernel's.
    #[test]
    #[ignore = "needs an X server with the German layout"]
    fn the_german_layout_is_read_from_the_x_server() {
        for (scancode, typed) in [
            (21, 'z'),
            (44, 'y'),
            (41, '^'),
            (12, '\u{df}'),
            (13, '\u{b4}'),
            (26, '\u{fc}'),
            (27, '+'),
            (43, '#'),
            (39, '\u{f6}'),
            (40, '\u{e4}'),
            (53, '-'),
            (86, '<'),
        ] {
            assert_eq!(typed_char(scancode), Some(typed), "{scancode}");
        }
    }
}
