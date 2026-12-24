use std::path::PathBuf;

use anyhow::{Context, Result, bail};
use ocr_translator::{capture, ocr, translate};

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

    let image = match image_path {
        Some(path) => {
            std::fs::read(&path).with_context(|| format!("could not read {}", path.display()))?
        }
        // Milestone 4 replaces the fixed rectangle with a mouse selection.
        None => capture::capture_region(0, 0, 800, 600)?,
    };

    let text = ocr::extract_text(&image, &lang)?;
    if text.is_empty() {
        eprintln!("no text found");
        return Ok(());
    }

    // Printed first, so the text is not lost when the translation fails.
    println!("{text}\n\n---\n");
    println!("{}", translate::translate(&text, source)?);
    Ok(())
}
