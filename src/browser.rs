//! Opens the login page in the default browser.

use std::ptr;

use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

/// `ShellExecuteW` returns a value above this one on success.
const LAST_ERROR_VALUE: isize = 32;

/// Opens `address` and tells whether Windows found a browser for it. No
/// command shell is involved, which would read `&` as its own sign.
pub fn open_browser(address: &str) -> bool {
    let to_wide =
        |text: &str| -> Vec<u16> { text.encode_utf16().chain([0]).collect() };
    let (operation, address) = (to_wide("open"), to_wide(address));
    // SAFETY: both texts end with a zero and outlive the call. The other
    // pointers may be null.
    let result = unsafe {
        ShellExecuteW(
            ptr::null_mut(),
            operation.as_ptr(),
            address.as_ptr(),
            ptr::null(),
            ptr::null(),
            SW_SHOWNORMAL,
        )
    };
    result as isize > LAST_ERROR_VALUE
}
