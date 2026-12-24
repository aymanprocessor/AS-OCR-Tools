//! These tests need a real screen.

use ocr_translator::capture::capture_region;

#[test]
fn saves_region_with_requested_size() {
    let image = std::env::temp_dir().join("ocr-translator-test-size.png");
    capture_region(10, 20, 300, 200, &image).unwrap();
    let size = xcap::image::image_dimensions(&image).unwrap();
    std::fs::remove_file(&image).unwrap();
    assert_eq!(size, (300, 200));
}

#[test]
fn region_outside_screen_is_an_error() {
    let image = std::env::temp_dir().join("ocr-translator-test-outside.png");
    assert!(capture_region(0, 0, 100_000, 100_000, &image).is_err());
    assert!(!image.exists());
}
