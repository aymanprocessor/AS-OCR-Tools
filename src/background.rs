use std::fs::{File, TryLockError};
use std::path::PathBuf;
use std::process::{Child, Command};
use std::{io, ptr};

use anyhow::{Context, Result, bail};
use tray_icon::menu::{Menu, MenuEvent, MenuItem};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder};
use windows_sys::Win32::Foundation::ERROR_HOTKEY_ALREADY_REGISTERED;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, RegisterHotKey,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, GetMessageW, MSG, TranslateMessage, WM_HOTKEY,
};
use xcap::image;

struct Hotkey {
    modifiers: u32,
    /// A virtual key code. For letters and digits it is the ASCII code of the capital letter.
    key: u8,
    name: &'static str,
}

/// Opens the selection from any program.
const HOTKEY: Hotkey = Hotkey {
    modifiers: MOD_CONTROL | MOD_ALT,
    key: b'T',
    name: "Ctrl+Alt+T",
};

const TRAY_ICON: &[u8] = include_bytes!("../assets/tray.png");

/// The id of a menu item.
const SETTINGS: &str = "settings";

/// Waits for the hotkey and opens the selection, until the user quits from the tray icon.
///
/// The selection and the settings run in new processes, so a crash there does not stop the hotkey.
pub fn run(lang: &str) -> Result<()> {
    let _lock = lock_single_instance()?;
    register_hotkey()?;
    let _tray = show_tray_icon()?;

    let mut selection: Option<Child> = None;
    let mut settings: Option<Child> = None;
    while let Some(message) = next_message()? {
        if message.message == WM_HOTKEY && !is_running(&mut selection) {
            selection = Some(start(&["--select", "--lang", lang])?);
        }
        // SAFETY: `message` was filled by GetMessageW.
        unsafe {
            TranslateMessage(&message);
            DispatchMessageW(&message);
        }
        if let Ok(event) = MenuEvent::receiver().try_recv() {
            if event.id != SETTINGS {
                break; // Quit
            }
            if !is_running(&mut settings) {
                settings = Some(start(&["--settings"])?);
            }
        }
    }
    Ok(())
}

/// Fails if the program already runs in the background. Windows releases the lock when the
/// process ends, even after a crash.
fn lock_single_instance() -> Result<File> {
    let folder = std::env::var_os("LOCALAPPDATA").context("LOCALAPPDATA is not set")?;
    let folder = PathBuf::from(folder).join("OCR Translator");
    let path = folder.join("background.lock");
    let file = std::fs::create_dir_all(&folder)
        .and_then(|()| File::create(&path))
        .with_context(|| format!("could not create {}", path.display()))?;
    match file.try_lock() {
        Ok(()) => Ok(file),
        Err(TryLockError::WouldBlock) => bail!(
            "OCR Translator is already running. Press {} to select an area.",
            HOTKEY.name
        ),
        Err(TryLockError::Error(error)) => {
            Err(error).with_context(|| format!("could not lock {}", path.display()))
        }
    }
}

fn register_hotkey() -> Result<()> {
    // SAFETY: without a window, the hotkey arrives as a message to this thread.
    let registered = unsafe {
        RegisterHotKey(
            ptr::null_mut(),
            1,
            HOTKEY.modifiers | MOD_NOREPEAT,
            HOTKEY.key.into(),
        )
    };
    if registered != 0 {
        return Ok(());
    }
    let error = io::Error::last_os_error();
    if error.raw_os_error() == Some(ERROR_HOTKEY_ALREADY_REGISTERED as i32) {
        bail!("{} is already used by another program", HOTKEY.name);
    }
    Err(error).with_context(|| format!("could not register {}", HOTKEY.name))
}

/// The icon disappears when the returned value is dropped.
fn show_tray_icon() -> Result<TrayIcon> {
    let image = image::load_from_memory(TRAY_ICON)?.into_rgba8();
    let (width, height) = image.dimensions();
    let menu = Menu::with_items(&[
        &MenuItem::with_id(SETTINGS, "Settings…", true, None),
        &MenuItem::new("Quit", true, None),
    ])?;
    TrayIconBuilder::new()
        .with_icon(Icon::from_rgba(image.into_raw(), width, height)?)
        .with_tooltip(format!("OCR Translator ({})", HOTKEY.name))
        .with_menu(Box::new(menu))
        .build()
        .context("could not show the tray icon")
}

/// Waits for the next message of this thread. `None` means that Windows asks it to stop.
fn next_message() -> Result<Option<MSG>> {
    let mut message = MSG::default();
    // SAFETY: `message` is valid for writes during the call.
    match unsafe { GetMessageW(&mut message, ptr::null_mut(), 0, 0) } {
        -1 => Err(io::Error::last_os_error()).context("could not read the Windows messages"),
        0 => Ok(None),
        _ => Ok(Some(message)),
    }
}

fn is_running(process: &mut Option<Child>) -> bool {
    process
        .as_mut()
        .is_some_and(|process| matches!(process.try_wait(), Ok(None)))
}

/// Starts this program again, with `arguments`.
fn start(arguments: &[&str]) -> Result<Child> {
    let program = std::env::current_exe().context("could not find the path of this program")?;
    Command::new(program)
        .args(arguments)
        .spawn()
        .with_context(|| format!("could not start the program with {}", arguments[0]))
}
