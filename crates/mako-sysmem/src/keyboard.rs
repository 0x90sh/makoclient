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

#[cfg(not(windows))]
pub fn typed_char(_scancode: u32) -> Option<char> {
    None
}
