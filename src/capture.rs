use std::io::Cursor;

use anyhow::{Context, Result, ensure};
use xcap::{
    Monitor,
    image::{ImageFormat, RgbaImage, imageops},
};

/// Captures the whole primary monitor, in physical pixels.
pub fn capture_screen() -> Result<RgbaImage> {
    Monitor::all()
        .context("could not list monitors")?
        .into_iter()
        .find(|monitor| monitor.is_primary().unwrap_or(false))
        .context("no primary monitor found")?
        .capture_image()
        .context("could not capture the primary monitor")
}

/// Cuts a rectangle out of `image`.
pub fn crop(image: &RgbaImage, x: u32, y: u32, width: u32, height: u32) -> Result<RgbaImage> {
    // u64, so that a huge rectangle cannot overflow and look valid.
    let fits = u64::from(x) + u64::from(width) <= u64::from(image.width())
        && u64::from(y) + u64::from(height) <= u64::from(image.height());
    ensure!(
        fits && width > 0 && height > 0,
        "cannot crop {width}x{height} at ({x}, {y}) from a {}x{} image",
        image.width(),
        image.height()
    );

    Ok(imageops::crop_imm(image, x, y, width, height).to_image())
}

/// Cuts a rectangle out of `image` and returns it as PNG bytes.
pub fn crop_to_png(image: &RgbaImage, x: u32, y: u32, width: u32, height: u32) -> Result<Vec<u8>> {
    let mut png = Cursor::new(Vec::new());
    crop(image, x, y, width, height)?
        .write_to(&mut png, ImageFormat::Png)
        .context("could not encode the selection as PNG")?;
    Ok(png.into_inner())
}

#[cfg(test)]
mod tests {
    use xcap::image::{Rgba, load_from_memory};

    use super::*;

    /// Every pixel stores its own position, so a shifted crop is visible.
    fn image() -> RgbaImage {
        RgbaImage::from_fn(20, 10, |x, y| Rgba([x as u8, y as u8, 0, 255]))
    }

    #[test]
    fn crops_the_requested_pixels() {
        let png = crop_to_png(&image(), 5, 3, 15, 7).unwrap();
        let cropped = load_from_memory(&png).unwrap().to_rgba8();
        assert_eq!(cropped.dimensions(), (15, 7));
        assert_eq!(cropped.get_pixel(0, 0), &Rgba([5, 3, 0, 255]));
        assert_eq!(cropped.get_pixel(14, 6), &Rgba([19, 9, 0, 255]));
    }

    #[test]
    fn crop_outside_the_image_is_an_error() {
        assert!(crop_to_png(&image(), 5, 3, 16, 7).is_err());
        assert!(crop_to_png(&image(), 5, 3, 15, 8).is_err());
        assert!(crop_to_png(&image(), u32::MAX, 0, 1, 1).is_err());
        assert!(crop_to_png(&image(), 0, 0, 0, 5).is_err());
    }
}
