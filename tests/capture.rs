//! This test needs a real screen.

use ocr_translator::capture::capture_screen;
use xcap::Monitor;

#[test]
fn captures_the_whole_primary_monitor() {
    let monitor = Monitor::all()
        .unwrap()
        .into_iter()
        .find(|monitor| monitor.is_primary().unwrap())
        .unwrap();
    let image = capture_screen().unwrap();
    assert!(image.width() > 0 && image.height() > 0);
    assert_eq!(
        image.dimensions(),
        (monitor.width().unwrap(), monitor.height().unwrap())
    );
}
