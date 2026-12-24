//! These tests need a real screen.

use ocr_translator::capture::capture_region;

#[test]
fn returns_region_with_requested_size() {
    let png = capture_region(10, 20, 300, 200).unwrap();
    let image = xcap::image::load_from_memory(&png).unwrap();
    assert_eq!((image.width(), image.height()), (300, 200));
}

#[test]
fn region_outside_screen_is_an_error() {
    assert!(capture_region(0, 0, 100_000, 100_000).is_err());
}
