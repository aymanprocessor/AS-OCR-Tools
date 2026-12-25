//! Finds the speech bubbles and captions in an image. Runs on the processor, so the graphics card
//! stays free for the translation.

use anyhow::Result;
use rten::{Model, ValueView};
use xcap::image::{
    RgbaImage,
    imageops::{self, FilterType},
    math::Rect,
};

/// `detector-v4-s_int8.onnx` of <https://huggingface.co/ogkalu/comic-text-and-bubble-detector>,
/// Apache License 2.0.
const MODEL: &[u8] = include_bytes!("../assets/bubble-detector.onnx");
/// The model takes a square image of this size.
const SIDE: u32 = 640;
/// Chosen on 24 panels, 6 pages and 7 small images, at three sizes: see `docs/comic-experiment.md`.
const MIN_SCORE: f32 = 0.5;
/// The model also finds the outlines of bubbles. Only the text in them, and captions, are used.
const OUTLINE: i32 = 0;
/// Two boxes that share more than this part of the smaller one are the same text.
const MAX_SHARED: f32 = 0.7;
/// Two bubbles are in the same row if they share this part of the height of the shorter one.
const SAME_ROW: f32 = 0.35;
/// Space kept around the text, in pixels.
const MARGIN: f32 = 8.0;

/// A box around the text of one bubble, in pixels of the image.
#[derive(Debug, Clone, Copy, PartialEq)]
struct TextBox {
    left: f32,
    top: f32,
    right: f32,
    bottom: f32,
}

/// Returns the text of each bubble in `image`, in reading order: rows from top to bottom, and each
/// row from left to right.
pub fn find_bubbles(image: &RgbaImage) -> Result<Vec<Rect>> {
    let small = imageops::resize(image, SIDE, SIDE, FilterType::Triangle);
    // All red values come first, then green, then blue.
    let pixels: Vec<f32> = (0..3)
        .flat_map(|channel| small.pixels().map(move |pixel| pixel.0[channel]))
        .map(|value| f32::from(value) / 255.0)
        .collect();
    let side = SIDE as usize;
    let size = [image.width() as i32, image.height() as i32];

    let model = Model::load_static_slice(MODEL)?;
    let inputs = vec![
        (
            model.node_id("images")?,
            ValueView::from_shape([1, 3, side, side], &pixels)?.into(),
        ),
        (
            model.node_id("orig_target_sizes")?,
            ValueView::from_shape([1, 2], &size)?.into(),
        ),
    ];
    let outputs = [
        model.node_id("labels")?,
        model.node_id("boxes")?,
        model.node_id("scores")?,
    ];
    let [labels, boxes, scores] = model.run_n(inputs, outputs, None)?;
    let (_, labels) = labels.into_shape_vec::<i32, 2>()?;
    let (_, boxes) = boxes.into_shape_vec::<f32, 3>()?;
    let (_, scores) = scores.into_shape_vec::<f32, 2>()?;

    let mut found: Vec<(f32, TextBox)> = labels
        .into_iter()
        .zip(boxes.as_chunks::<4>().0)
        .zip(scores)
        .filter(|((label, _), score)| *label != OUTLINE && *score >= MIN_SCORE)
        .map(|((_, &[left, top, right, bottom]), score)| {
            let text = TextBox {
                left,
                top,
                right,
                bottom,
            };
            (score, text)
        })
        .collect();
    found.sort_by(|a, b| b.0.total_cmp(&a.0));
    let texts = without_copies(found.into_iter().map(|(_, text)| text));
    Ok(reading_order(texts)
        .into_iter()
        .filter_map(|text| text.with_margin(image.dimensions()))
        .collect())
}

/// Keeps the first of several boxes around the same text.
fn without_copies(boxes: impl Iterator<Item = TextBox>) -> Vec<TextBox> {
    let mut kept: Vec<TextBox> = Vec::new();
    for text in boxes {
        if kept.iter().all(|other| text.shared(other) < MAX_SHARED) {
            kept.push(text);
        }
    }
    kept
}

fn reading_order(mut boxes: Vec<TextBox>) -> Vec<TextBox> {
    boxes.sort_by(|a, b| a.top.total_cmp(&b.top));
    let mut rows: Vec<Vec<TextBox>> = Vec::new();
    for text in boxes {
        // Compared with the highest one only, so that a staircase of bubbles is not one row.
        match rows.iter_mut().find(|row| text.is_beside(&row[0])) {
            Some(row) => row.push(text),
            None => rows.push(vec![text]),
        }
    }
    for row in &mut rows {
        row.sort_by(|a, b| a.left.total_cmp(&b.left));
    }
    rows.concat()
}

impl TextBox {
    fn height(&self) -> f32 {
        self.bottom - self.top
    }

    fn area(&self) -> f32 {
        (self.right - self.left) * self.height()
    }

    fn is_beside(&self, other: &Self) -> bool {
        let shared = self.bottom.min(other.bottom) - self.top.max(other.top);
        shared >= SAME_ROW * self.height().min(other.height())
    }

    /// The part of the smaller box that is also in the other one.
    fn shared(&self, other: &Self) -> f32 {
        let width = self.right.min(other.right) - self.left.max(other.left);
        let height = self.bottom.min(other.bottom) - self.top.max(other.top);
        width.max(0.0) * height.max(0.0) / self.area().min(other.area())
    }

    /// The pixels to cut out of an image of this size, or `None` if there are none.
    fn with_margin(&self, (width, height): (u32, u32)) -> Option<Rect> {
        // `as u32` turns negative numbers into 0.
        let x = (self.left - MARGIN) as u32;
        let y = (self.top - MARGIN) as u32;
        let right = ((self.right + MARGIN) as u32).min(width);
        let bottom = ((self.bottom + MARGIN) as u32).min(height);
        (x < right && y < bottom).then(|| Rect {
            x,
            y,
            width: right - x,
            height: bottom - y,
        })
    }
}

#[cfg(test)]
mod tests {
    use xcap::image::Rgba;

    use super::*;

    const fn text(left: f32, top: f32, right: f32, bottom: f32) -> TextBox {
        TextBox {
            left,
            top,
            right,
            bottom,
        }
    }

    /// Checks that `expected` stays as it is when it starts in the opposite order.
    fn assert_order(expected: &[TextBox]) {
        let reversed = expected.iter().rev().copied().collect();
        assert_eq!(reading_order(reversed), expected);
    }

    #[test]
    fn rows_go_down_and_each_row_goes_right() {
        assert_order(&[
            text(10.0, 0.0, 90.0, 50.0),
            text(100.0, 5.0, 190.0, 55.0),
            text(0.0, 100.0, 90.0, 150.0),
            text(100.0, 90.0, 190.0, 140.0),
        ]);
    }

    #[test]
    fn a_shared_height_of_35_percent_makes_a_row() {
        // The right one is higher, so it only comes second if both are in one row.
        let right = text(100.0, 0.0, 190.0, 100.0);
        assert_order(&[text(0.0, 65.0, 90.0, 165.0), right]);
        assert_order(&[right, text(0.0, 66.0, 90.0, 166.0)]);
        // The part of the shorter one counts.
        assert_order(&[text(0.0, 93.0, 90.0, 113.0), right]);
    }

    #[test]
    fn a_staircase_is_not_one_row() {
        assert_order(&[
            text(100.0, 0.0, 190.0, 100.0),
            text(200.0, 50.0, 290.0, 150.0),
            text(0.0, 100.0, 90.0, 200.0),
        ]);
    }

    /// A real panel: a caption, then three bubbles, of which the second is beside the first.
    #[test]
    fn order_of_a_real_panel() {
        assert_order(&[
            text(254.0, 10.0, 472.0, 56.0),
            text(430.0, 68.0, 488.0, 90.0),
            text(522.0, 50.0, 584.0, 98.0),
            text(354.0, 260.0, 458.0, 282.0),
        ]);
    }

    #[test]
    fn two_boxes_around_one_text_are_one() {
        let first = text(0.0, 0.0, 100.0, 50.0);
        let inside = text(10.0, 5.0, 90.0, 45.0);
        let touching = text(98.0, 0.0, 200.0, 50.0);
        assert_eq!(
            without_copies([first, inside, touching].into_iter()),
            [first, touching]
        );
    }

    #[test]
    fn margin_stays_in_the_image() {
        let rect = |x, y, width, height| Rect {
            x,
            y,
            width,
            height,
        };
        let size = (200, 100);
        assert_eq!(
            text(20.0, 30.0, 50.0, 60.0).with_margin(size),
            Some(rect(12, 22, 46, 46))
        );
        assert_eq!(
            text(-3.0, 2.0, 199.0, 101.0).with_margin(size),
            Some(rect(0, 0, 200, 100))
        );
        assert_eq!(text(300.0, 0.0, 400.0, 50.0).with_margin(size), None);
    }

    /// Runs the model, so this also fails when the file is damaged.
    #[test]
    fn empty_image_has_no_bubbles() {
        let image = RgbaImage::from_pixel(300, 200, Rgba([255, 255, 255, 255]));
        assert_eq!(find_bubbles(&image).unwrap(), []);
    }
}
