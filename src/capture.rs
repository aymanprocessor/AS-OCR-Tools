use std::io::Cursor;

use anyhow::{Context, Result};
use xcap::{Monitor, image::ImageFormat};

/// Captures a rectangle of the primary monitor and returns it as PNG bytes.
///
/// Coordinates are physical pixels from the monitor's top-left corner.
pub fn capture_region(x: u32, y: u32, width: u32, height: u32) -> Result<Vec<u8>> {
    let monitor = Monitor::all()
        .context("could not list monitors")?
        .into_iter()
        .find(|monitor| monitor.is_primary().unwrap_or(false))
        .context("no primary monitor found")?;

    let mut png = Cursor::new(Vec::new());
    monitor
        .capture_region(x, y, width, height)
        .with_context(|| format!("could not capture {width}x{height} at ({x}, {y})"))?
        .write_to(&mut png, ImageFormat::Png)
        .context("could not encode the capture as PNG")?;
    Ok(png.into_inner())
}
