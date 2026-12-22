//! Auto-start on login, stored in the per-user Run registry key
//! (`HKCU\Software\Microsoft\Windows\CurrentVersion\Run`). Nothing else
//! is touched; `disable` only removes the value SnapRS created.

use std::ptr;

use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
use windows_sys::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegDeleteValueW, RegGetValueW, RegSetValueExW, HKEY,
    HKEY_CURRENT_USER, KEY_SET_VALUE, REG_OPTION_RESERVED, REG_SZ, RRF_RT_REG_SZ,
};

/// Value name under the Run key.
const VALUE_NAME: &str = "SnapRS";
const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";

fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Path to the running executable, quoted for the registry value.
fn exe_path() -> Option<String> {
    std::env::current_exe()
        .ok()
        .map(|p| format!("\"{}\"", p.display()))
}

/// Is SnapRS registered to start at login?
pub fn is_enabled() -> bool {
    let subkey = to_wide(RUN_KEY);
    let value = to_wide(VALUE_NAME);
    let mut size: u32 = 0;
    // First ask for the size; a missing value returns ERROR_FILE_NOT_FOUND.
    let rc = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            subkey.as_ptr(),
            value.as_ptr(),
            RRF_RT_REG_SZ,
            ptr::null_mut(),
            ptr::null_mut(),
            &mut size,
        )
    };
    rc == ERROR_SUCCESS
}

/// Enable auto-start for the current executable. Returns an error text on
/// failure.
pub fn enable() -> Result<(), String> {
    let path = exe_path().ok_or("could not resolve the executable path")?;
    let subkey = to_wide(RUN_KEY);
    let mut key: HKEY = ptr::null_mut();
    let rc = unsafe {
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            subkey.as_ptr(),
            0,
            ptr::null(),
            REG_OPTION_RESERVED,
            KEY_SET_VALUE,
            ptr::null(),
            &mut key,
            ptr::null_mut(),
        )
    };
    if rc != ERROR_SUCCESS {
        return Err(format!("could not open the Run key (code {rc})"));
    }
    let value = to_wide(VALUE_NAME);
    let data: Vec<u16> = path.encode_utf16().chain(std::iter::once(0)).collect();
    let bytes = data.len() * std::mem::size_of::<u16>();
    let rc = unsafe {
        RegSetValueExW(
            key,
            value.as_ptr(),
            0,
            REG_SZ,
            data.as_ptr() as *const u8,
            bytes as u32,
        )
    };
    unsafe { RegCloseKey(key) };
    if rc != ERROR_SUCCESS {
        return Err(format!("could not write the Run value (code {rc})"));
    }
    Ok(())
}

/// Remove the auto-start value. Succeeds when it was already absent.
pub fn disable() -> Result<(), String> {
    let subkey = to_wide(RUN_KEY);
    let mut key: HKEY = ptr::null_mut();
    let rc = unsafe {
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            subkey.as_ptr(),
            0,
            ptr::null(),
            REG_OPTION_RESERVED,
            KEY_SET_VALUE,
            ptr::null(),
            &mut key,
            ptr::null_mut(),
        )
    };
    if rc != ERROR_SUCCESS {
        return Err(format!("could not open the Run key (code {rc})"));
    }
    let value = to_wide(VALUE_NAME);
    let rc = unsafe { RegDeleteValueW(key, value.as_ptr()) };
    unsafe { RegCloseKey(key) };
    if rc == ERROR_SUCCESS || rc == ERROR_FILE_NOT_FOUND {
        Ok(())
    } else {
        Err(format!("could not remove the Run value (code {rc})"))
    }
}

/// Apply the requested state to the registry.
pub fn set_enabled(enabled: bool) -> Result<(), String> {
    if enabled {
        enable()
    } else {
        disable()
    }
}
