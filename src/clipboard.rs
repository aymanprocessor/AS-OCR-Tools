use anyhow::{Context, Result};

/// Puts `text` on the system clipboard.
///
/// Not egui's `copy_text()`: without its clipboard feature it only keeps the text inside the
/// window, and it never reports a failure.
pub fn copy(text: &str) -> Result<()> {
    arboard::Clipboard::new()
        .and_then(|mut clipboard| clipboard.set_text(text))
        .context("could not copy the text to the clipboard")
}
