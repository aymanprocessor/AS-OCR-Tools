use std::path::Path;
use std::process::Command;

use anyhow::{Context, Result, bail};

/// Runs Tesseract on `image` and returns the text it finds.
pub fn extract_text(image: &Path) -> Result<String> {
    let output = Command::new("tesseract")
        .arg(image)
        .args(["stdout", "-l", "eng+ara"])
        .output()
        .context("could not run tesseract; is it installed and on PATH?")?;

    if !output.status.success() {
        bail!(
            "tesseract failed on {}: {}",
            image.display(),
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }

    let text = String::from_utf8(output.stdout).context("tesseract output is not valid UTF-8")?;
    Ok(text.trim().to_string())
}
