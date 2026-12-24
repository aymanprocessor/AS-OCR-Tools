use std::path::Path;

use anyhow::{Context, Result};
use ocr_translator::{capture, ocr};

fn main() -> Result<()> {
    let image = match std::env::args_os().nth(1) {
        Some(path) => std::fs::read(&path)
            .with_context(|| format!("could not read {}", Path::new(&path).display()))?,
        // Milestone 4 replaces the fixed rectangle with a mouse selection.
        None => capture::capture_region(0, 0, 800, 600)?,
    };

    println!("{}", ocr::extract_text(&image)?);
    Ok(())
}
