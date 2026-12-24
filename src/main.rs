use std::path::Path;

use anyhow::{Context, Result};
use ocr_translator::{capture, ocr};

fn main() -> Result<()> {
    let text = match std::env::args_os().nth(1) {
        Some(image) => ocr::extract_text(Path::new(&image))?,
        None => read_screen()?,
    };

    println!("{text}");
    Ok(())
}

/// Captures a fixed rectangle and reads its text. Milestone 4 replaces the
/// fixed numbers with a mouse selection.
fn read_screen() -> Result<String> {
    let image = std::env::temp_dir().join(format!("ocr-translator-{}.png", std::process::id()));
    capture::capture_region(0, 0, 800, 600, &image)?;
    let text = ocr::extract_text(&image);
    // Delete the screenshot even when OCR fails: it may show private content.
    std::fs::remove_file(&image).context("could not delete the temporary screenshot")?;
    text
}
