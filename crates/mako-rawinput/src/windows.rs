#![allow(unsafe_code)]

use std::ffi::c_void;

use windows_sys::Win32::UI::Input::{
    GetRawInputBuffer, GetRawInputData, HRAWINPUT, RAWINPUT, RAWINPUTHEADER, RID_INPUT,
    RIM_TYPEMOUSE,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{DefWindowProcW, MSG, WM_INPUT};
use winit::event_loop::EventLoopBuilder;
use winit::platform::windows::EventLoopBuilderExtWindows;

use crate::Motion;

const HEADER: u32 = size_of::<RAWINPUTHEADER>() as u32;
/// In `u64`s, so every `RAWINPUT` in it is aligned.
const BUFFER: usize = 1024;

pub(crate) fn hook(builder: &mut EventLoopBuilder<()>, motion: Motion) {
    let mut buffer = Box::new([0u64; BUFFER]);
    builder.with_msg_hook(move |message: *const c_void| {
        // SAFETY: winit passes the hook a pointer to the `MSG` it just took from the queue.
        let message = unsafe { &*message.cast::<MSG>() };
        if message.message != WM_INPUT {
            return false;
        }
        let mut queue = motion.0.borrow_mut();
        let mut add = |input: &RAWINPUT| {
            if input.header.dwType == RIM_TYPEMOUSE {
                // SAFETY: the header says this is mouse data.
                let mouse = unsafe { input.data.mouse };
                queue.push(mouse.lLastX, mouse.lLastY);
            }
        };

        // SAFETY: all-zero bytes are a valid `RAWINPUT`.
        let mut first: RAWINPUT = unsafe { std::mem::zeroed() };
        let mut size = size_of::<RAWINPUT>() as u32;
        // SAFETY: `lParam` of `WM_INPUT` is the report's handle and `first` holds `size` bytes.
        let read = unsafe {
            GetRawInputData(
                message.lParam as HRAWINPUT,
                RID_INPUT,
                (&raw mut first).cast(),
                &mut size,
                HEADER,
            )
        };
        if read != u32::MAX && read != 0 {
            add(&first);
        }

        loop {
            let mut size = size_of_val(&*buffer) as u32;
            // SAFETY: `buffer` is aligned for `RAWINPUT` and holds `size` bytes.
            let count = unsafe {
                GetRawInputBuffer(buffer.as_mut_ptr().cast::<RAWINPUT>(), &mut size, HEADER)
            };
            if count == 0 || count == u32::MAX {
                break;
            }
            let mut offset = 0;
            for _ in 0..count {
                // SAFETY: Windows wrote `count` reports, each starting at the next multiple of 8.
                let input = unsafe { &*buffer.as_ptr().add(offset).cast::<RAWINPUT>() };
                add(input);
                offset += (input.header.dwSize as usize).div_ceil(8);
            }
        }

        // SAFETY: a `WM_INPUT` message is handed to `DefWindowProcW` so Windows can free it.
        unsafe {
            DefWindowProcW(
                message.hwnd,
                message.message,
                message.wParam,
                message.lParam,
            )
        };
        true
    });
}
