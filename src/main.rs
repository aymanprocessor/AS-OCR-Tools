use std::path::PathBuf;

use anyhow::{Context, Result};
use ocr_translator::ocr;

fn main() -> Result<()> {
    let image = std::env::args_os()
        .nth(1)
        .map(PathBuf::from)
        .context("usage: ocr-translator <image>")?;

    println!("{}", ocr::extract_text(&image)?);
    Ok(())
}
