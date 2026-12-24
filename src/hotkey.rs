//! The keys that open the selection from any program.

use std::fmt::{self, Display, Formatter};
use std::{io, ptr};

use anyhow::{Context, Result, bail};
use windows_sys::Win32::Foundation::ERROR_HOTKEY_ALREADY_REGISTERED;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, RegisterHotKey, UnregisterHotKey, VK_F1,
};

const ID: i32 = 1;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Hotkey {
    ctrl: bool,
    alt: bool,
    shift: bool,
    /// A virtual key code. For letters and digits it is the ASCII code of the capital letter.
    key: u8,
}

impl Default for Hotkey {
    fn default() -> Self {
        Self {
            ctrl: true,
            alt: true,
            shift: false,
            key: b'T',
        }
    }
}

impl Hotkey {
    /// `key` is a capital letter, a digit or F1 to F12. Returns `None` for keys that would get in
    /// the way of typing or of the clipboard in every program.
    pub fn new(ctrl: bool, alt: bool, shift: bool, key: &str) -> Option<Self> {
        let key = match (key.as_bytes(), key.strip_prefix('F')) {
            (&[key @ (b'A'..=b'Z' | b'0'..=b'9')], _) => key,
            (_, Some(number)) => {
                let number = (1..=12).find(|n| number == n.to_string())?;
                VK_F1 as u8 + number - 1
            }
            _ => return None,
        };
        let is_clipboard = ctrl && !alt && !shift && matches!(key, b'C' | b'X' | b'V');
        ((ctrl || alt) && !is_clipboard).then_some(Self {
            ctrl,
            alt,
            shift,
            key,
        })
    }

    /// Reads the text that `Display` writes, such as `Ctrl+Alt+T`.
    pub fn parse(text: &str) -> Option<Self> {
        let mut names: Vec<&str> = text.split('+').collect();
        let key = names.pop()?;
        let hotkey = Self::new(
            names.contains(&"Ctrl"),
            names.contains(&"Alt"),
            names.contains(&"Shift"),
            key,
        )?;
        (hotkey.to_string() == text).then_some(hotkey)
    }

    /// Makes Windows send `WM_HOTKEY` to this thread when the keys are pressed.
    pub fn register(self) -> Result<()> {
        let modifiers = [
            (self.ctrl, MOD_CONTROL),
            (self.alt, MOD_ALT),
            (self.shift, MOD_SHIFT),
        ]
        .into_iter()
        .filter(|(is_used, _)| *is_used)
        .fold(MOD_NOREPEAT, |all, (_, modifier)| all | modifier);
        // SAFETY: without a window, the hotkey arrives as a message to this thread.
        if unsafe { RegisterHotKey(ptr::null_mut(), ID, modifiers, self.key.into()) } != 0 {
            return Ok(());
        }
        let error = io::Error::last_os_error();
        if error.raw_os_error() == Some(ERROR_HOTKEY_ALREADY_REGISTERED as i32) {
            bail!("{self} is already used by another program");
        }
        Err(error).with_context(|| format!("could not register {self}"))
    }

    /// Fails when another program uses these keys.
    pub fn check_is_free(self) -> Result<()> {
        self.register()?;
        unregister();
        Ok(())
    }
}

/// Ends the effect of `register()` in this thread. Without one it does nothing.
pub fn unregister() {
    // SAFETY: the call has no requirements.
    unsafe { UnregisterHotKey(ptr::null_mut(), ID) };
}

impl Display for Hotkey {
    fn fmt(&self, f: &mut Formatter) -> fmt::Result {
        for (is_used, name) in [
            (self.ctrl, "Ctrl+"),
            (self.alt, "Alt+"),
            (self.shift, "Shift+"),
        ] {
            if is_used {
                f.write_str(name)?;
            }
        }
        if self.key.is_ascii_uppercase() || self.key.is_ascii_digit() {
            write!(f, "{}", char::from(self.key))
        } else {
            write!(f, "F{}", self.key - VK_F1 as u8 + 1)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_become_windows_key_codes_and_come_back() {
        for (text, key) in [
            ("Ctrl+Alt+T", b'T'),
            ("Alt+0", b'0'),
            ("Ctrl+F", b'F'),
            ("Ctrl+Shift+F1", 0x70),
            ("Ctrl+Alt+Shift+F12", 0x7B),
            ("Ctrl+Alt+C", b'C'),
        ] {
            let hotkey = Hotkey::parse(text).unwrap();
            assert_eq!((hotkey.key, hotkey.to_string().as_str()), (key, text));
        }
        assert_eq!(Hotkey::parse("Ctrl+Alt+T"), Some(Hotkey::default()));
    }

    #[test]
    fn keys_that_disturb_other_programs_are_refused() {
        for text in [
            "",
            "T",
            "Shift+T",
            "F5",
            "Ctrl",
            "Ctrl+",
            "Ctrl+F0",
            "Ctrl+F13",
            "Ctrl+F01",
            "Ctrl+t",
            "Ctrl+Enter",
            "Ctrl+Ctrl+T",
            "Win+T",
            "Ctrl+C",
            "Ctrl+X",
            "Ctrl+V",
        ] {
            assert_eq!(Hotkey::parse(text), None, "{text}");
        }
    }

    #[test]
    fn used_keys_are_not_free() {
        let hotkey = Hotkey::parse("Ctrl+Alt+Shift+F11").unwrap();
        hotkey.check_is_free().unwrap();
        let (release, wait) = std::sync::mpsc::channel::<()>();
        let (send, registered) = std::sync::mpsc::channel();
        let other = std::thread::spawn(move || {
            send.send(hotkey.register().is_ok()).unwrap();
            let _ = wait.recv();
        });
        assert!(registered.recv().unwrap());
        let error = hotkey.check_is_free().unwrap_err().to_string();
        assert!(error.contains("already used"), "{error}");
        drop(release);
        other.join().unwrap();
    }
}
