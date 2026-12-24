use ocr_translator::ocr::extract_text;

#[test]
fn reads_text_from_image() {
    let text = extract_text(include_bytes!("fixtures/hello.png"), "eng").unwrap();
    assert!(text.contains("Hello from Rust"), "got: {text}");
}

#[test]
fn invalid_image_is_an_error() {
    assert!(extract_text(b"not an image", "eng").is_err());
}
