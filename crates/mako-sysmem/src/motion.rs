//! Whether the user wants programs to move things on the screen.
#![allow(unsafe_code)]

/// Windows' "Animation effects" switch (Settings, Accessibility, Visual effects). Other systems always say yes here.
pub fn animations_wanted() -> bool {
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            SPI_GETCLIENTAREAANIMATION, SystemParametersInfoW,
        };
        let mut wanted: i32 = 1;
        // SAFETY: this query writes one BOOL (an i32) to the pointer, which is valid for the call.
        let answered = unsafe {
            SystemParametersInfoW(
                SPI_GETCLIENTAREAANIMATION,
                0,
                std::ptr::from_mut(&mut wanted).cast(),
                0,
            )
        };
        answered == 0 || wanted != 0
    }
    #[cfg(not(windows))]
    true
}
