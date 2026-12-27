#![allow(unsafe_code)]

use std::ffi::c_void;
use std::mem::{offset_of, size_of};
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::ptr::null;
use std::rc::Rc;
use std::time::{Duration, Instant};

use windows_sys::Win32::System::Threading::{
    CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, CreateWaitableTimerExW, INFINITE, SetWaitableTimer,
    TIMER_ALL_ACCESS,
};
use windows_sys::Win32::UI::Input::{
    GetRawInputBuffer, GetRawInputData, HRAWINPUT, RAWINPUT, RAWINPUTHEADER, RAWMOUSE, RID_INPUT,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    DefWindowProcW, GetQueueStatus, GetSystemMetrics, MSG, MWMO_INPUTAVAILABLE,
    MsgWaitForMultipleObjectsEx, QS_ALLINPUT, QS_HOTKEY, QS_KEY, QS_MOUSEBUTTON, QS_MOUSEMOVE,
    QS_RAWINPUT, SM_CXSCREEN, SM_CXVIRTUALSCREEN, SM_CYSCREEN, SM_CYVIRTUALSCREEN, WM_INPUT,
};

use super::{HEADER_WORDS, REPORT_WORDS, RawMouse, is_mouse};

// The layout of a 64-bit program. A 32-bit one would get two different ones, so it does not build.
const _: () = assert!(
    size_of::<RAWINPUTHEADER>() == HEADER_WORDS * 8
        && size_of::<RAWINPUT>() == REPORT_WORDS * 8
        && offset_of!(RAWINPUTHEADER, dwSize) == 4
        && offset_of!(RAWINPUT, data) == HEADER_WORDS * 8
        && offset_of!(RAWMOUSE, usFlags) == 0
        && offset_of!(RAWMOUSE, lLastX) == 12
        && offset_of!(RAWMOUSE, lLastY) == 16
);

const HEADER_SIZE: u32 = size_of::<RAWINPUTHEADER>() as u32;
/// Room for the reports of 64 ms at 8000 Hz. After a longer frame the rest takes another call.
const BUFFER_WORDS: usize = 512 * REPORT_WORDS;
/// Input whose order with the movement matters.
const KEYS_AND_CLICKS: u32 = QS_KEY | QS_MOUSEBUTTON | QS_HOTKEY;
const ALL_BUT_MOVEMENT: u32 = QS_ALLINPUT & !(QS_RAWINPUT | QS_MOUSEMOVE);

/// A message hook for winit that collects the movement of the mouse in `mouse`. winit then sends no mouse
/// `DeviceEvent` for these reports; clicks, the wheel and the cursor come as messages of the window as before.
/// It reads the message behind the pointer it is given, so hand it to `with_msg_hook` and call it from nowhere else.
pub fn hook(mouse: Rc<RawMouse>) -> impl FnMut(*const c_void) -> bool + 'static {
    let mut reader = Reader {
        buffer: vec![0; BUFFER_WORDS],
        timer: precise_timer(),
    };
    move |message: *const c_void| {
        // SAFETY: winit passes a pointer to the `MSG` that PeekMessageW filled, or nothing at all, and it stays
        // valid and unchanged during this call.
        let message = unsafe { message.cast::<MSG>().as_ref() };
        message.is_some_and(|message| message.message == WM_INPUT && reader.read(message, &mouse))
    }
}

struct Reader {
    buffer: Vec<u64>,
    /// `None` before Windows 10 1803. Every report then wakes the thread, as without the hook.
    timer: Option<OwnedHandle>,
}

impl Reader {
    /// Takes the report of `message` and all that wait behind it. `false` leaves the message to winit.
    fn read(&mut self, message: &MSG, mouse: &RawMouse) -> bool {
        if !self.read_report(message.lParam as HRAWINPUT) || !is_mouse(self.buffer[0]) {
            return false;
        }
        mouse.add(&self.buffer, 1, screen_size);
        // SAFETY: these are the unchanged values of a message of this thread. Windows frees the report here.
        unsafe {
            DefWindowProcW(
                message.hwnd,
                message.message,
                message.wParam,
                message.lParam,
            )
        };
        if self.read_queue(mouse)
            && let Some(pause) = mouse.pause(Instant::now())
        {
            self.wait(pause);
        }
        true
    }

    /// The report of a message that is no longer in the queue, where `read_queue` would not find it.
    fn read_report(&mut self, report: HRAWINPUT) -> bool {
        let mut size = self.buffer_size();
        // SAFETY: the buffer is writable for `size` bytes and aligned to eight; Windows checks the handle.
        let read = unsafe {
            GetRawInputData(
                report,
                RID_INPUT,
                self.buffer.as_mut_ptr().cast(),
                &mut size,
                HEADER_SIZE,
            )
        };
        read != 0 && read != u32::MAX
    }

    /// Reads the queue empty, or stops and returns `false` while a key or a click waits in it: movement from after
    /// the click would count before it. The reports in front of it then come one message at a time. What is not
    /// read here stays in the queue, so nothing is lost.
    fn read_queue(&mut self, mouse: &RawMouse) -> bool {
        while !key_or_click_waits() {
            let mut size = self.buffer_size();
            // SAFETY: the buffer is writable for `size` bytes and aligned to eight, as the reports need.
            let count = unsafe {
                GetRawInputBuffer(self.buffer.as_mut_ptr().cast(), &mut size, HEADER_SIZE)
            };
            if count == 0 || count == u32::MAX {
                return true;
            }
            let used = mouse.add(&self.buffer, count, screen_size);
            if used + REPORT_WORDS <= self.buffer.len() {
                return true;
            }
        }
        false
    }

    fn buffer_size(&self) -> u32 {
        size_of_val(self.buffer.as_slice()) as u32
    }

    /// Sleeps for `pause`. Everything but mouse movement ends it early.
    fn wait(&self, pause: Duration) {
        let Some(timer) = &self.timer else {
            return;
        };
        let timer = timer.as_raw_handle();
        // Negative for a time from now, in steps of 100 ns.
        let due = -i64::try_from(pause.as_nanos() / 100).unwrap_or(i64::MAX);
        // SAFETY: `timer` is an open timer handle, `due` lives through the call and there is no callback.
        if unsafe { SetWaitableTimer(timer, &due, 0, None, null(), 0) } == 0 {
            return;
        }
        // SAFETY: the pointer is to one open handle, as the count says. Messages that were seen before count too,
        // so one that already waits ends the call at once.
        unsafe {
            MsgWaitForMultipleObjectsEx(1, &timer, INFINITE, ALL_BUT_MOVEMENT, MWMO_INPUTAVAILABLE)
        };
    }
}

fn precise_timer() -> Option<OwnedHandle> {
    // SAFETY: both pointers may be null: default security and no name.
    let timer = unsafe {
        CreateWaitableTimerExW(
            null(),
            null(),
            CREATE_WAITABLE_TIMER_HIGH_RESOLUTION,
            TIMER_ALL_ACCESS,
        )
    };
    // SAFETY: the handle is new, not null and owned by nothing else.
    (!timer.is_null()).then(|| unsafe { OwnedHandle::from_raw_handle(timer) })
}

fn key_or_click_waits() -> bool {
    // SAFETY: the call takes no pointers. The upper half says what is in the queue now.
    let waiting = unsafe { GetQueueStatus(KEYS_AND_CLICKS) } >> 16;
    waiting & KEYS_AND_CLICKS != 0
}

fn screen_size(all: bool) -> (i32, i32) {
    let (width, height) = if all {
        (SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN)
    } else {
        (SM_CXSCREEN, SM_CYSCREEN)
    };
    // SAFETY: the calls take no pointers.
    unsafe { (GetSystemMetrics(width), GetSystemMetrics(height)) }
}
