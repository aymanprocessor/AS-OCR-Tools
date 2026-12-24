use std::io::Write;
use std::process::{Command, Stdio};

use anyhow::{Context, Result, bail};

/// Runs Tesseract on the bytes of an image file and returns the text it finds.
///
/// `lang` is a Tesseract language code, such as `eng`.
pub fn extract_text(image: &[u8], lang: &str) -> Result<String> {
    let mut tesseract = Command::new("tesseract")
        .args(["stdin", "stdout", "-l", lang])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .context("could not run tesseract; is it installed and on PATH?")?;

    // Dropping stdin tells Tesseract that the image is complete.
    let mut stdin = tesseract.stdin.take().context("tesseract has no stdin")?;
    let written = stdin.write_all(image);
    drop(stdin);

    let output = tesseract
        .wait_with_output()
        .context("could not read the tesseract output")?;

    // Checked before `written`: if Tesseract stops early, its own message says why.
    if !output.status.success() {
        bail!(
            "tesseract failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }
    written.context("could not send the image to tesseract")?;

    let text = String::from_utf8(output.stdout).context("tesseract output is not valid UTF-8")?;
    Ok(text.trim().to_string())
}
