#![allow(unsafe_code)]

use std::path::Path;

/// The bytes that this user can still write on the disk of the folder `dir`.
#[cfg(windows)]
pub fn free_room(dir: &Path) -> Option<u64> {
    use std::os::windows::ffi::OsStrExt;
    use std::ptr::null_mut;

    use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;

    let name: Vec<u16> = dir.as_os_str().encode_wide().chain([0]).collect();
    let mut free = 0;
    // SAFETY: the name ends with a zero, `free` takes the answer, and the other two may be null.
    let asked = unsafe { GetDiskFreeSpaceExW(name.as_ptr(), &mut free, null_mut(), null_mut()) };
    (asked != 0).then_some(free)
}

/// The bytes that this user can still write on the disk of the folder `dir`.
#[cfg(any(target_os = "linux", target_os = "macos"))]
#[allow(clippy::unnecessary_cast)]
pub fn free_room(dir: &Path) -> Option<u64> {
    use std::ffi::CString;
    use std::mem::MaybeUninit;
    use std::os::unix::ffi::OsStrExt;

    let name = CString::new(dir.as_os_str().as_bytes()).ok()?;
    let mut answer = MaybeUninit::<libc::statvfs>::uninit();
    // SAFETY: the name ends with a zero, and the answer is only read when the call filled it.
    let answer = unsafe {
        if libc::statvfs(name.as_ptr(), answer.as_mut_ptr()) != 0 {
            return None;
        }
        answer.assume_init()
    };
    // The two numbers have other sizes on macOS.
    (answer.f_bavail as u64).checked_mul(answer.f_frsize as u64)
}

#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
pub fn free_room(_dir: &Path) -> Option<u64> {
    None
}

#[cfg(all(test, any(windows, target_os = "linux", target_os = "macos")))]
mod tests {
    use super::free_room;

    #[test]
    fn a_folder_has_room_and_a_missing_one_has_no_answer() {
        let folder = std::env::temp_dir();
        assert!(free_room(&folder).is_some_and(|room| room > 0));
        assert_eq!(free_room(&folder.join("no such folder here")), None);
    }
}
