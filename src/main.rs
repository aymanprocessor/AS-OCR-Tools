// The debug build keeps its console, to show messages and panics.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::ffi::{OsStr, OsString};
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;

use anyhow::{Context, Result, bail};
use as_ocr_tools::{
    background, bubble, capture, clipboard, detect, ocr,
    select::{self, Action, CorrectBubble, Region, Tasks},
    settings::Settings,
    settings_window::{self, Page},
    translate::{self, Language},
};
use rfd::MessageLevel;
use windows_sys::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole};
use xcap::image::RgbaImage;

/// What the program does, chosen by its arguments.
#[derive(Debug, PartialEq)]
enum Mode {
    /// Waits for the hotkey.
    Background,
    /// Opens the selection once.
    Select,
    /// Changes the settings, in a window that opens at this page.
    Settings(Page),
    Image(PathBuf),
}

fn main() -> ExitCode {
    let arguments = parse_arguments(std::env::args_os().skip(1));
    // The other modes have no use for a terminal, and would stop when it closes.
    let uses_terminal = !matches!(
        arguments,
        Ok((Mode::Background | Mode::Select | Mode::Settings(_), _))
    );
    if uses_terminal {
        attach_to_terminal();
    }
    match arguments.and_then(|(mode, lang)| run(mode, lang)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("Error: {error:#}");
            if !uses_terminal {
                show_message(MessageLevel::Error, &format!("{error:#}"));
            }
            ExitCode::FAILURE
        }
    }
}

/// Returns the mode, and the source language if there is one.
fn parse_arguments(mut args: impl Iterator<Item = OsString>) -> Result<(Mode, Option<String>)> {
    let mut lang = None;
    let mut mode = Mode::Background;
    while let Some(arg) = args.next() {
        if arg == "--lang" {
            let value = args
                .next()
                .context("--lang needs a language code, such as eng")?;
            lang = Some(value.to_string_lossy().into_owned());
        } else if mode != Mode::Background
            || (is_option(&arg)
                && !["--select", "--settings", "--about"]
                    .iter()
                    .any(|name| arg == *name))
        {
            bail!(
                "usage: as-ocr-tools [--lang <code>] [--select | --settings | --about | <image>]"
            );
        } else if arg == "--select" {
            mode = Mode::Select;
        } else if arg == "--settings" {
            mode = Mode::Settings(Page::General);
        } else if arg == "--about" {
            mode = Mode::Settings(Page::About);
        } else {
            mode = Mode::Image(PathBuf::from(arg));
        }
    }
    Ok((mode, lang))
}

fn is_option(arg: &OsStr) -> bool {
    arg.to_string_lossy().starts_with("--")
}

fn run(mode: Mode, chosen_lang: Option<String>) -> Result<()> {
    let settings = Settings::load();
    let lang = chosen_lang
        .clone()
        .unwrap_or_else(|| settings.language.to_owned());
    // Checked in every mode, so that a wrong code is reported before the hotkey is pressed.
    let source = translate::source_language(&lang)?;
    match mode {
        Mode::Background => background::run(chosen_lang.as_deref(), |error| {
            show_message(MessageLevel::Error, error);
        }),
        Mode::Select => select_on_screen(lang, source, &settings),
        Mode::Settings(page) => settings_window::show(page),
        Mode::Image(path) => translate_file(path, &lang, source),
    }
}

/// The release build has no console, so it prints to the terminal that started it, if any.
fn attach_to_terminal() {
    // SAFETY: the call has no requirements. It fails, harmlessly, when there is no terminal or
    // when the program already has a console.
    unsafe { AttachConsole(ATTACH_PARENT_PROCESS) };
}

/// Shows a message box, for the modes that have no terminal.
fn show_message(level: MessageLevel, text: &str) {
    rfd::MessageDialog::new()
        .set_level(level)
        .set_title("AS OCR Tools")
        .set_description(text)
        .show();
}

/// Prints the text of an image file and its translation.
fn translate_file(path: PathBuf, lang: &str, source: Language) -> Result<()> {
    let image =
        std::fs::read(&path).with_context(|| format!("could not read {}", path.display()))?;
    let text = ocr::extract_text(&image, lang)?;
    if text.is_empty() {
        eprintln!("no text found");
        return Ok(());
    }
    // Printed first, so the text is not lost when the translation fails.
    println!("{text}\n\n---\n");
    println!("{}", translate::translate(&text, source)?);
    Ok(())
}

fn select_on_screen(lang: String, source: Language, settings: &Settings) -> Result<()> {
    let screen = Arc::new(capture::capture_screen()?);
    // A failure is not reported here: the translation itself will show it.
    std::thread::spawn(translate::preload);

    let is_checked = settings.correct;
    let tasks = Tasks {
        find_bubbles: Box::new({
            let screen = screen.clone();
            move |region| find_bubbles(&screen, region)
        }),
        translate_group: Box::new({
            let screen = screen.clone();
            move |regions, show, is_needed| {
                let images = regions
                    .iter()
                    .map(|region| crop(&screen, *region))
                    .collect::<Result<Vec<_>>>()?;
                bubble::translate_group(&images, source, is_checked, show, is_needed)
            }
        }),
        read_text: Box::new({
            let (screen, lang) = (screen.clone(), lang.clone());
            move |region| ocr::extract_text(&crop(&screen, region)?, &lang)
        }),
        translate: Box::new(move |text| translate::translate(text, source)),
        translate_bubble: Box::new({
            let screen = screen.clone();
            move |region, is_needed| bubble::translate(&crop(&screen, region)?, source, is_needed)
        }),
        correct_bubble: is_checked.then(|| {
            let screen = screen.clone();
            let correct: CorrectBubble = Box::new(move |region, first, is_needed| {
                bubble::correct(&crop(&screen, region)?, first, source, is_needed)
            });
            correct
        }),
    };
    let Some((action, region)) = select::select_region(&screen, tasks, settings)? else {
        return Ok(());
    };

    let image = crop(&screen, region)?;
    match action {
        Action::SavePng => save_png(&image),
        Action::CopyText => copy_text(&ocr::extract_text(&image, &lang)?),
    }
}

/// Returns the bubbles in `region`, also as regions of the screen.
fn find_bubbles(screen: &RgbaImage, region: Region) -> Result<Vec<Region>> {
    let image = capture::crop(screen, region.x, region.y, region.width, region.height)?;
    let bubbles = detect::find_bubbles(&image)?;
    Ok(bubbles
        .into_iter()
        .map(|bubble| Region {
            x: region.x + bubble.x,
            y: region.y + bubble.y,
            width: bubble.width,
            height: bubble.height,
        })
        .collect())
}

fn crop(screen: &RgbaImage, region: Region) -> Result<Vec<u8>> {
    capture::crop_to_png(screen, region.x, region.y, region.width, region.height)
}

fn copy_text(text: &str) -> Result<()> {
    if text.is_empty() {
        show_message(MessageLevel::Info, "No text found");
        return Ok(());
    }
    clipboard::copy(text)?;
    eprintln!("text copied");
    Ok(())
}

/// Asks where to save the image and writes it there.
fn save_png(image: &[u8]) -> Result<()> {
    let path = rfd::FileDialog::new()
        .set_title("Save PNG")
        .add_filter("PNG image", &["png"])
        .set_file_name("capture.png")
        .save_file();
    let Some(path) = path else {
        eprintln!("not saved");
        return Ok(());
    };
    std::fs::write(&path, image).with_context(|| format!("could not write {}", path.display()))?;
    eprintln!("saved {}", path.display());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Result<(Mode, Option<String>)> {
        parse_arguments(args.iter().map(OsString::from))
    }

    #[test]
    fn arguments_choose_the_mode() {
        assert_eq!(parse(&[]).unwrap(), (Mode::Background, None));
        assert_eq!(parse(&["--select"]).unwrap(), (Mode::Select, None));
        for (arg, page) in [("--settings", Page::General), ("--about", Page::About)] {
            assert_eq!(parse(&[arg]).unwrap(), (Mode::Settings(page), None));
        }
        assert_eq!(
            parse(&["a.png"]).unwrap(),
            (Mode::Image("a.png".into()), None)
        );
        assert_eq!(
            parse(&["--select", "--lang", "fra"]).unwrap(),
            (Mode::Select, Some("fra".to_string()))
        );
    }

    #[test]
    fn wrong_arguments_are_errors() {
        for args in [
            &["--lang"][..],
            &["--selct"],
            &["a.png", "b.png"],
            &["--select", "a.png"],
            &["a.png", "--select"],
            &["--select", "--settings"],
        ] {
            assert!(parse(args).is_err(), "{args:?}");
        }
    }
}
