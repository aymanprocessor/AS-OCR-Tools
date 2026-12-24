use std::path::Path;

use anyhow::{Context, Result};
use xcap::Monitor;

/// Saves a rectangle of the primary monitor to `output` as a PNG.
///
/// Coordinates are physical pixels from the monitor's top-left corner.
pub fn capture_region(x: u32, y: u32, width: u32, height: u32, output: &Path) -> Result<()> {
    let monitor = Monitor::all()
        .context("could not list monitors")?
        .into_iter()
        .find(|monitor| monitor.is_primary().unwrap_or(false))
        .context("no primary monitor found")?;

    monitor
        .capture_region(x, y, width, height)
        .with_context(|| format!("could not capture {width}x{height} at ({x}, {y})"))?
        .save(output)
        .with_context(|| format!("could not save the capture to {}", output.display()))
}
