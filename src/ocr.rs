use std::ffi::OsStr;
use std::io::{self, ErrorKind, Write};
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};

use anyhow::{Context, Result, bail};

/// The Windows flag that starts a command-line program without a console window.
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Runs Tesseract on the bytes of an image file and returns the text it finds.
///
/// `lang` is a Tesseract language code, such as `eng`.
pub fn extract_text(image: &[u8], lang: &str) -> Result<String> {
    let mut tesseract = start_tesseract(&["stdin", "stdout", "-l", lang])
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

/// The codes of the languages that Tesseract has data for. Empty when it cannot be run.
pub fn installed_languages() -> Vec<String> {
    let output = start_tesseract(&["--list-langs"]).and_then(Child::wait_with_output);
    // The first line is a title.
    output.map_or_else(
        |_| Vec::new(),
        |output| {
            String::from_utf8_lossy(&output.stdout)
                .lines()
                .skip(1)
                .map(str::to_owned)
                .collect()
        },
    )
}

/// Uses the tesseract on PATH, or else the one in the default installation folder: a program
/// started from an app that was opened before the installation gets the old PATH.
fn start_tesseract(arguments: &[&str]) -> io::Result<Child> {
    let start = |program: &OsStr| {
        Command::new(program)
            .args(arguments)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
    };
    match (
        start("tesseract".as_ref()),
        std::env::var_os("ProgramFiles"),
    ) {
        (Err(error), Some(folder)) if error.kind() == ErrorKind::NotFound => start(
            PathBuf::from(folder)
                .join(r"Tesseract-OCR\tesseract.exe")
                .as_ref(),
        ),
        (result, _) => result,
    }
}
