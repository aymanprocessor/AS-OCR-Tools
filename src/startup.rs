//! Starts the program together with Windows.
//!
//! The registry is the only place that keeps this, so the switch always shows what Windows does.
//! It holds the path of this program, so a program that was moved counts as off.

use std::{io, ptr};

use anyhow::{Context, Result};
use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS, WIN32_ERROR};
use windows_sys::Win32::System::Registry::{
    HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ, RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW,
};

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const NAME: &str = "OCR Translator";

pub fn is_enabled() -> bool {
    command().is_ok_and(|command| read(RUN, NAME) == Some(command))
}

pub fn set_enabled(enabled: bool) -> Result<()> {
    if enabled {
        write(RUN, NAME, &command()?)
    } else {
        delete(RUN, NAME)
    }
    .context("could not change what starts with Windows")
}

/// The path is in quotes, because it can contain spaces.
fn command() -> Result<String> {
    let program = std::env::current_exe().context("could not find the path of this program")?;
    Ok(format!("\"{}\"", program.display()))
}

/// Reads a text value of the current user. `None` when it does not exist.
fn read(key: &str, name: &str) -> Option<String> {
    let (key, name) = (wide(key), wide(name));
    // Longer than any path that `command()` can get from Windows here.
    let mut value = [0u16; 1024];
    let mut size = size_of_val(&value) as u32;
    // SAFETY: both names end with a zero, and `size` is the size of `value` in bytes.
    let result = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            name.as_ptr(),
            RRF_RT_REG_SZ,
            ptr::null_mut(),
            value.as_mut_ptr().cast(),
            &mut size,
        )
    };
    let end = value.iter().position(|&unit| unit == 0)?;
    (result == ERROR_SUCCESS).then(|| String::from_utf16_lossy(&value[..end]))
}

fn write(key: &str, name: &str, value: &str) -> Result<()> {
    let (key, name, value) = (wide(key), wide(name), wide(value));
    // SAFETY: all three texts end with a zero, and the size of `value` is in bytes.
    check(unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            name.as_ptr(),
            REG_SZ,
            value.as_ptr().cast(),
            size_of_val(value.as_slice()) as u32,
        )
    })
}

fn delete(key: &str, name: &str) -> Result<()> {
    let (key, name) = (wide(key), wide(name));
    // SAFETY: both names end with a zero.
    match unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr()) } {
        ERROR_FILE_NOT_FOUND => Ok(()),
        result => check(result),
    }
}

fn check(result: WIN32_ERROR) -> Result<()> {
    if result == ERROR_SUCCESS {
        return Ok(());
    }
    Err(io::Error::from_raw_os_error(result as i32).into())
}

/// UTF-16 with a zero at the end, as Windows expects.
fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

#[cfg(test)]
mod tests {
    use windows_sys::Win32::System::Registry::RegDeleteKeyW;

    use super::*;

    /// Uses its own key, so that the test never changes what starts with Windows.
    #[test]
    fn written_value_comes_back_until_it_is_deleted() {
        let key = format!(r"Software\OCR Translator test {}", std::process::id());
        let command = r#""C:\أدوات\ocr translator.exe""#;
        assert_eq!(read(&key, NAME), None);
        delete(&key, NAME).unwrap();
        write(&key, NAME, command).unwrap();
        assert_eq!(read(&key, NAME).as_deref(), Some(command));
        delete(&key, NAME).unwrap();
        assert_eq!(read(&key, NAME), None);
        // SAFETY: the name ends with a zero.
        check(unsafe { RegDeleteKeyW(HKEY_CURRENT_USER, wide(&key).as_ptr()) }).unwrap();
    }
}
