use std::path::PathBuf;
use std::sync::Arc;

use anyhow::{Context, Result, bail};
use ocr_translator::{
    capture, clipboard, ocr,
    select::{self, Action, Region, Tasks},
    translate::{self, Language},
};
use xcap::image::RgbaImage;

fn main() -> Result<()> {
    let mut lang = "eng".to_string();
    let mut image_path = None;
    let mut args = std::env::args_os().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--lang" {
            let value = args
                .next()
                .context("--lang needs a language code, such as eng")?;
            lang = value.to_string_lossy().into_owned();
        } else if image_path.is_none() {
            image_path = Some(PathBuf::from(arg));
        } else {
            bail!("usage: ocr-translator [--lang <code>] [image]");
        }
    }
    let source = translate::source_language(&lang)?;

    match image_path {
        Some(path) => translate_file(path, &lang, source),
        None => select_on_screen(lang, source),
    }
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

fn select_on_screen(lang: String, source: Language) -> Result<()> {
    let screen = Arc::new(capture::capture_screen()?);
    // A failure is not reported here: the translation itself will show it.
    std::thread::spawn(translate::preload);

    let tasks = Tasks {
        read_text: Box::new({
            let (screen, lang) = (screen.clone(), lang.clone());
            move |region| ocr::extract_text(&crop(&screen, region)?, &lang)
        }),
        translate: Box::new(move |text| translate::translate(text, source)),
    };
    let Some((action, region)) = select::select_region(&screen, tasks)? else {
        return Ok(());
    };

    let image = crop(&screen, region)?;
    match action {
        Action::SavePng => save_png(&image),
        Action::CopyText => copy_text(&ocr::extract_text(&image, &lang)?),
    }
}

fn crop(screen: &RgbaImage, region: Region) -> Result<Vec<u8>> {
    capture::crop_to_png(screen, region.x, region.y, region.width, region.height)
}

fn copy_text(text: &str) -> Result<()> {
    if text.is_empty() {
        eprintln!("no text found");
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
