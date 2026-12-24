use std::fs::{File, TryLockError};
use std::path::PathBuf;
use std::process::{Child, Command};
use std::{io, ptr, thread};

use anyhow::{Context, Result, bail};
use tray_icon::menu::{Menu, MenuEvent, MenuItem};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, GetMessageW, MSG, SetTimer, TranslateMessage, WM_HOTKEY, WM_TIMER,
};
use xcap::image;

use crate::hotkey::{self, Hotkey};
use crate::settings::Settings;

const TRAY_ICON: &[u8] = include_bytes!("../assets/tray.png");

/// The id of a menu item.
const SETTINGS: &str = "settings";

/// How often the settings are read again, in milliseconds.
const SETTINGS_INTERVAL: u32 = 1000;

/// Waits for the hotkey and opens the selection, until the user quits from the tray icon.
///
/// The selection and the settings run in new processes, so a crash there does not stop the hotkey.
/// `show_error` tells the user that the hotkey does not work. The program then goes on, because
/// another one can be chosen in the settings.
pub fn run(lang: Option<&str>, show_error: fn(&str)) -> Result<()> {
    let _lock = lock_single_instance()?;
    let mut hotkey = Settings::load().hotkey;
    let tray = show_tray_icon()?;
    use_hotkey(hotkey, &tray, show_error)?;
    // SAFETY: without a window and a function, the timer sends messages to this thread.
    if unsafe { SetTimer(ptr::null_mut(), 0, SETTINGS_INTERVAL, None) } == 0 {
        return Err(io::Error::last_os_error()).context("could not start a timer");
    }

    let mut selection: Option<Child> = None;
    let mut settings: Option<Child> = None;
    while let Some(message) = next_message()? {
        if message.message == WM_HOTKEY && !is_running(&mut selection) {
            let mut arguments = vec!["--select"];
            arguments.extend(lang.into_iter().flat_map(|lang| ["--lang", lang]));
            selection = Some(start(&arguments)?);
        }
        // When the file cannot be read, the old hotkey stays.
        if message.message == WM_TIMER
            && let Some(settings) = Settings::read()
            && settings.hotkey != hotkey
        {
            hotkey = settings.hotkey;
            use_hotkey(hotkey, &tray, show_error)?;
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

/// Replaces the registered hotkey, and shows the new one on the tray icon.
fn use_hotkey(hotkey: Hotkey, tray: &TrayIcon, show_error: fn(&str)) -> Result<()> {
    hotkey::unregister();
    let tooltip = match hotkey.register() {
        Ok(()) => format!("OCR Translator ({hotkey})"),
        Err(error) => {
            let message =
                format!("{error:#}.\n\nChoose another shortcut in Settings, from the tray icon.");
            // In its own thread, so that the tray icon works while the message is open.
            thread::spawn(move || show_error(&message));
            format!("OCR Translator ({hotkey} does not work)")
        }
    };
    tray.set_tooltip(Some(tooltip))
        .context("could not change the tray icon")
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
            Settings::load().hotkey
        ),
        Err(TryLockError::Error(error)) => {
            Err(error).with_context(|| format!("could not lock {}", path.display()))
        }
    }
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
