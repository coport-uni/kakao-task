//! Encryption for the current Windows user through DPAPI.

use std::{ptr, slice};

use windows_sys::Win32::Foundation::LocalFree;
use windows_sys::Win32::Security::Cryptography::{
    CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN,
    CRYPT_INTEGER_BLOB,
};

use crate::credentials::{Cipher, CipherError};

/// Uses a key Windows keeps for the signed-in user, so the program has no
/// key of its own to protect.
pub struct DpapiCipher;

impl Cipher for DpapiCipher {
    fn encrypt(&self, plain: &[u8]) -> Result<Vec<u8>, CipherError> {
        let input = to_blob(plain)?;
        let mut output = CRYPT_INTEGER_BLOB::default();
        // SAFETY: `input` points to `plain`, which outlives the call and
        // is only read. The optional arguments may be null.
        let is_done = unsafe {
            CryptProtectData(
                &input,
                ptr::null(),
                ptr::null(),
                ptr::null(),
                ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        };
        // SAFETY: `output` was filled by the call above.
        unsafe { take_output(is_done, output) }
    }

    fn decrypt(&self, secret: &[u8]) -> Result<Vec<u8>, CipherError> {
        let input = to_blob(secret)?;
        let mut output = CRYPT_INTEGER_BLOB::default();
        // SAFETY: as in `encrypt`.
        let is_done = unsafe {
            CryptUnprotectData(
                &input,
                ptr::null_mut(),
                ptr::null(),
                ptr::null(),
                ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        };
        // SAFETY: `output` was filled by the call above.
        unsafe { take_output(is_done, output) }
    }
}

fn to_blob(data: &[u8]) -> Result<CRYPT_INTEGER_BLOB, CipherError> {
    Ok(CRYPT_INTEGER_BLOB {
        cbData: data.len().try_into().map_err(|_| CipherError)?,
        // The API takes a mutable pointer but does not write to inputs.
        pbData: data.as_ptr().cast_mut(),
    })
}

/// Copies a DPAPI result and frees the original.
///
/// # Safety
///
/// `output` must come from a DPAPI call that returned `is_done`, and must
/// not be used afterwards.
unsafe fn take_output(
    is_done: i32,
    output: CRYPT_INTEGER_BLOB,
) -> Result<Vec<u8>, CipherError> {
    if is_done == 0 || output.pbData.is_null() {
        return Err(CipherError);
    }
    let length = output.cbData as usize;
    let data = slice::from_raw_parts(output.pbData, length).to_vec();
    LocalFree(output.pbData.cast());
    Ok(data)
}
