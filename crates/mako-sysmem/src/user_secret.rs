//! Encrypts small secrets for the signed-in Windows user (the Data Protection API). Another user or another computer
//! cannot decrypt them.
#![allow(unsafe_code)]

use std::io;
use std::ptr::{null, null_mut};

use windows_sys::Win32::Foundation::LocalFree;
use windows_sys::Win32::Security::Cryptography::{
    CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
};

/// `purpose` is not secret. Only the same purpose reads the secret back.
pub fn protect(secret: &[u8], purpose: &[u8]) -> io::Result<Vec<u8>> {
    let (input, purpose) = (blob(secret)?, blob(purpose)?);
    let mut output = EMPTY;
    // SAFETY: the inputs live until the call ends, and Windows only reads them.
    let done = unsafe {
        CryptProtectData(
            &input,
            null(),
            &purpose,
            null(),
            null(),
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut output,
        )
    };
    take(done, output)
}

pub fn unprotect(locked: &[u8], purpose: &[u8]) -> io::Result<Vec<u8>> {
    let (input, purpose) = (blob(locked)?, blob(purpose)?);
    let mut output = EMPTY;
    // SAFETY: as in `protect`.
    let done = unsafe {
        CryptUnprotectData(
            &input,
            null_mut(),
            &purpose,
            null(),
            null(),
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut output,
        )
    };
    take(done, output)
}

const EMPTY: CRYPT_INTEGER_BLOB = CRYPT_INTEGER_BLOB {
    cbData: 0,
    pbData: null_mut(),
};

fn blob(bytes: &[u8]) -> io::Result<CRYPT_INTEGER_BLOB> {
    Ok(CRYPT_INTEGER_BLOB {
        cbData: u32::try_from(bytes.len()).map_err(|_| io::ErrorKind::InvalidInput)?,
        pbData: bytes.as_ptr().cast_mut(),
    })
}

/// Copies the answer, wipes the original and gives its memory back to Windows.
fn take(done: i32, output: CRYPT_INTEGER_BLOB) -> io::Result<Vec<u8>> {
    if done == 0 {
        return Err(io::Error::last_os_error());
    }
    if output.pbData.is_null() {
        return Ok(Vec::new());
    }
    let len = output.cbData as usize;
    // SAFETY: the call succeeded, so `pbData` holds `cbData` bytes that are ours until `LocalFree`.
    unsafe {
        let bytes = std::slice::from_raw_parts(output.pbData, len).to_vec();
        std::ptr::write_bytes(output.pbData, 0, len);
        LocalFree(output.pbData.cast());
        Ok(bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::{protect, unprotect};

    #[test]
    fn only_the_same_purpose_reads_the_secret_back() {
        let locked = protect(b"M.C5-secret", b"steve").unwrap_or_default();
        assert!(!locked.windows(6).any(|part| part == b"secret"));
        assert_eq!(
            unprotect(&locked, b"steve").unwrap_or_default(),
            b"M.C5-secret"
        );
        assert!(unprotect(&locked, b"alex").is_err());
        assert!(unprotect(b"damaged", b"steve").is_err());
        assert!(unprotect(&[], b"steve").is_err());
        let empty = protect(&[], &[]).unwrap_or_default();
        assert!(unprotect(&empty, &[]).is_ok_and(|secret| secret.is_empty()));
    }
}
