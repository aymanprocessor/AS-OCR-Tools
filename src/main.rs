use std::path::PathBuf;

use anyhow::{Context, Result, bail};
use ocr_translator::{
    capture, ocr,
    select::{self, Action},
    translate,
};

fn main() -> Result<()> {
    let mut lang = "eng".to_string();
    let mut image_path = None;
    let mut args = std::env::args_os().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--lang" {
            lang = args
                .next()
                .and_then(|value| value.into_string().ok())
                .context("--lang needs a language code, such as eng")?;
        } else if image_path.is_none() && !arg.to_string_lossy().starts_with('-') {
            image_path = Some(PathBuf::from(arg));
        } else {
            bail!("usage: ocr-translator [--lang eng] [image]");
        }
    }
    let source = translate::source_language(&lang)?;

    let (action, image) = match image_path {
        Some(path) => {
            let image = std::fs::read(&path)
                .with_context(|| format!("could not read {}", path.display()))?;
            (Action::Translate, image)
        }
        None => {
            let screen = capture::capture_screen()?;
            let Some((action, region)) = select::select_region(&screen)? else {
                eprintln!("selection cancelled");
                return Ok(());
            };
            let image =
                capture::crop_to_png(&screen, region.x, region.y, region.width, region.height)?;
            (action, image)
        }
    };

    if action == Action::SavePng {
        return save_png(&image);
    }

    let text = ocr::extract_text(&image, &lang)?;
    if text.is_empty() {
        eprintln!("no text found");
        return Ok(());
    }

    if action == Action::CopyText {
        arboard::Clipboard::new()
            .and_then(|mut clipboard| clipboard.set_text(&text))
            .context("could not copy the text to the clipboard")?;
        eprintln!("text copied");
        return Ok(());
    }

    // Printed first, so the text is not lost when the translation fails.
    println!("{text}\n\n---\n");
    println!("{}", translate::translate(&text, source)?);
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
