use std::path::Path;

use ocr_translator::ocr::extract_text;

#[test]
fn reads_text_from_image() {
    let text = extract_text(Path::new("tests/fixtures/hello.png")).unwrap();
    assert!(text.contains("Hello from Rust"), "got: {text}");
}

#[test]
fn missing_image_is_an_error() {
    assert!(extract_text(Path::new("tests/fixtures/missing.png")).is_err());
}
