//! Translates one speech bubble directly from its image, then checks the result.
//!
//! The method and its limits were measured on real comics: see `docs/comic-experiment.md`.

use std::collections::HashMap;

use anyhow::{Result, ensure};
use serde_json::json;

use crate::translate::{ARABIC, Language, OLLAMA_CHAT_URL, TIMEOUT, ask, prompt, role};

/// Far more than a bubble needs.
const MAX_TOKENS: i32 = 300;
/// How much closer to the original the second translation must be to replace the first.
const MIN_GAIN: f64 = 0.10;
/// The longest group of letters that `similarity()` compares.
const MAX_GROUP: usize = 6;

/// Tells whether the result is still needed.
pub type IsNeeded<'a> = &'a dyn Fn() -> bool;

/// Translates the text in `image`, a PNG file, into Arabic.
pub fn translate(image: &[u8], source: Language, is_needed: IsNeeded) -> Result<String> {
    Model::new(OLLAMA_CHAT_URL, is_needed).translate_image(image, source, ARABIC)
}

/// Looks for a better translation than `first`, the result of `translate()`.
///
/// The model reads the original text and translates that. Both translations are then translated
/// back, and the second one is returned if it is clearly closer to the original.
pub fn correct(
    image: &[u8],
    first: &str,
    source: Language,
    is_needed: IsNeeded,
) -> Result<Option<String>> {
    correct_with(
        &Model::new(OLLAMA_CHAT_URL, is_needed),
        image,
        first,
        source,
    )
}

fn correct_with(
    model: &Model,
    image: &[u8],
    first: &str,
    source: Language,
) -> Result<Option<String>> {
    // With the same language on both sides, the model copies the text instead of translating it.
    let original = model.translate_image(image, source, source)?;
    if original.is_empty() {
        return Ok(None);
    }
    let second = model.translate_text(&original, source, ARABIC)?;
    if second == first {
        return Ok(None);
    }
    let first_back = model.translate_text(first, ARABIC, source)?;
    let second_back = model.translate_text(&second, ARABIC, source)?;
    Ok(is_better(&second_back, &first_back, &original).then_some(second))
}

/// Whether `second` is clearly closer to `original` than `first`.
fn is_better(second: &str, first: &str, original: &str) -> bool {
    similarity(second, original) - similarity(first, original) >= MIN_GAIN
}

/// How much two texts have in common, from 0 to 1. This is the chrF2 score: it compares groups
/// of 1 to 6 letters, and missing letters count more than extra ones. Capital letters, spaces
/// and punctuation do not matter.
fn similarity(text: &str, original: &str) -> f64 {
    let letters = |text: &str| -> Vec<char> {
        text.to_lowercase()
            .chars()
            .filter(|letter| letter.is_alphanumeric())
            .collect()
    };
    let (text, original) = (letters(text), letters(original));
    let longest = MAX_GROUP.min(text.len()).min(original.len());

    let (mut precision, mut recall) = (0.0, 0.0);
    for length in 1..=longest {
        let (found, expected) = (groups(&text, length), groups(&original, length));
        let shared: usize = found
            .iter()
            .map(|(group, count)| *count.min(expected.get(group).unwrap_or(&0)))
            .sum();
        precision += shared as f64 / (text.len() - length + 1) as f64;
        recall += shared as f64 / (original.len() - length + 1) as f64;
    }
    if precision + recall == 0.0 {
        return 0.0;
    }
    5.0 * precision * recall / (4.0 * precision + recall) / longest as f64
}

/// Counts every group of `length` letters in a row.
fn groups(letters: &[char], length: usize) -> HashMap<&[char], usize> {
    let mut counts = HashMap::new();
    for group in letters.windows(length) {
        *counts.entry(group).or_default() += 1;
    }
    counts
}

struct Model<'a> {
    url: &'a str,
    is_needed: IsNeeded<'a>,
}

impl<'a> Model<'a> {
    fn new(url: &'a str, is_needed: IsNeeded<'a>) -> Self {
        Self { url, is_needed }
    }

    fn translate_image(&self, image: &[u8], source: Language, target: Language) -> Result<String> {
        self.ask(&image_prompt(source, target), &[base64(image)])
    }

    fn translate_text(&self, text: &str, source: Language, target: Language) -> Result<String> {
        self.ask(&prompt(text, source, target), &[])
    }

    /// Returns the answer on one line, because the lines of a bubble are only wrapping.
    fn ask(&self, content: &str, images: &[String]) -> Result<String> {
        let message = json!({ "role": "user", "content": content, "images": images });
        let answer = ask(self.url, TIMEOUT, message, MAX_TOKENS, |answer| {
            (self.is_needed)() && cut_loop(answer).is_none()
        })?;
        ensure!((self.is_needed)(), "the translation is no longer needed");
        let answer = cut_loop(&answer).unwrap_or(&answer);
        Ok(answer.split_whitespace().collect::<Vec<_>>().join(" "))
    }
}

/// The prompt format for images from the TranslateGemma documentation. Ollama puts the image in
/// the place of `[img]`.
fn image_prompt(source: Language, target: Language) -> String {
    let role = role(source, target);
    let (source, target) = (source.name, target.name);
    format!(
        "{role}\n\
         Please translate the {source} text in the provided image into {target}. \
         Produce only the {target} translation, without any additional explanations, \
         alternatives or commentary. Focus only on the text, do not output where the text is \
         located, surrounding objects or any other explanation about the picture. \
         Ignore symbols, pictogram, and arrows!\n\n\n[img]"
    )
}

/// If `answer` ends with the same text over and over, returns it with only three copies.
/// The model can get stuck like this until it reaches its limit.
fn cut_loop(answer: &str) -> Option<&str> {
    const MIN_COPIES: usize = 6;
    /// So that a long laugh or scream is not a loop.
    const MIN_LETTERS: usize = 60;

    let letters: Vec<(usize, char)> = answer.char_indices().collect();
    (1..=letters.len() / MIN_COPIES).find_map(|length| {
        let same = (length..letters.len())
            .rev()
            .take_while(|&index| letters[index].1 == letters[index - length].1)
            .count();
        let repeated = same + length;
        if repeated < MIN_LETTERS || repeated < MIN_COPIES * length {
            return None;
        }
        let end = letters.len() - repeated + 3 * length;
        Some(&answer[..letters[end].0])
    })
}

/// Ollama takes images as base64 text, which the standard library cannot write.
fn base64(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

    let mut text = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let byte = |index: usize| u32::from(chunk.get(index).copied().unwrap_or(0));
        let bits = byte(0) << 16 | byte(1) << 8 | byte(2);
        for position in 0..4 {
            // Three bytes fill four letters. "=" stands for the ones that are missing.
            text.push(if position <= chunk.len() {
                char::from(ALPHABET[(bits >> (18 - 6 * position) & 63) as usize])
            } else {
                '='
            });
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::translate::tests::{ENGLISH, done, fake_answers};

    /// Runs the check with these answers from the model, and returns its requests too.
    fn check(first: &str, answers: &[&str]) -> (Result<Option<String>>, Vec<serde_json::Value>) {
        let answers = answers.iter().map(|answer| done(answer)).collect();
        let (url, server) = fake_answers(200, answers);
        let result = correct_with(&Model::new(&url, &|| true), b"png", first, ENGLISH);
        (result, server.join().unwrap())
    }

    #[test]
    fn replaces_a_wrong_translation() {
        let (result, requests) = check(
            "كل شيء على ما يرام!",
            &[
                "YOU'RE\nRIGHT!",
                "أنت على حق!",
                "Everything is fine!",
                "You are absolutely right!",
            ],
        );
        assert_eq!(result.unwrap().as_deref(), Some("أنت على حق!"));

        let content = |index: usize| requests[index]["messages"][0]["content"].as_str().unwrap();
        assert!(content(0).contains("English (en) to English (en)"));
        assert!(content(0).ends_with("\n\n\n[img]"));
        assert_eq!(requests[0]["messages"][0]["images"], json!(["cG5n"]));
        assert!(content(1).ends_with("into Arabic:\n\n\nYOU'RE RIGHT!"));
        assert!(content(2).contains("Arabic (ar) to English (en)"));
        assert!(content(2).ends_with("كل شيء على ما يرام!"));
        assert!(content(3).ends_with("أنت على حق!"));
        for request in &requests {
            assert_eq!(request["options"]["num_predict"], MAX_TOKENS);
        }
    }

    #[test]
    fn keeps_the_first_when_the_second_is_not_clearly_better() {
        let (result, _) = check(
            "أ",
            &[
                "Are you narrating?",
                "ب",
                "Are you commenting?",
                "Are you reading?",
            ],
        );
        assert_eq!(result.unwrap(), None);
    }

    #[test]
    fn stops_early_without_text_or_with_the_same_translation() {
        let (result, requests) = check("نعم!", &["YES!", "نعم!"]);
        assert_eq!((result.unwrap(), requests.len()), (None, 2));
        let (result, requests) = check("نعم!", &[" "]);
        assert_eq!((result.unwrap(), requests.len()), (None, 1));
    }

    #[test]
    fn stops_when_the_result_is_no_longer_needed() {
        let (url, server) = fake_answers(200, vec![done("YES!")]);
        let model = Model::new(&url, &|| false);
        assert!(correct_with(&model, b"png", "نعم", ENGLISH).is_err());
        assert_eq!(server.join().unwrap().len(), 1, "no second request");
    }

    #[test]
    fn similarity_is_between_zero_and_one() {
        assert!((similarity("You're RIGHT!", "youre right") - 1.0).abs() < 1e-9);
        assert_eq!(similarity("abc", "xyz"), 0.0);
        assert_eq!(similarity("", "abc"), 0.0);
        assert_eq!(similarity("abc", "?!"), 0.0);
        assert!((similarity("Été", "été") - 1.0).abs() < 1e-9);
    }

    /// Scores from the experiment, where this function was written in Python.
    #[test]
    fn similarity_matches_the_experiment() {
        for (text, original, expected) in [
            ("Everything is fine!", "You're right!", 0.12),
            ("You are absolutely right!", "You're right!", 0.36),
            ("Are you commenting?", "ARE YOU NARRATING?", 0.39),
            ("Are you reading?", "ARE YOU NARRATING?", 0.37),
        ] {
            let score = similarity(text, original);
            assert!((score - expected).abs() < 0.005, "{text}: {score}");
        }
    }

    #[test]
    fn a_small_gain_is_not_enough() {
        assert!(is_better(
            "You are absolutely right!",
            "Everything is fine!",
            "You're right!"
        ));
        assert!(!is_better(
            "You are right",
            "You are right",
            "You're right!"
        ));
        // 0.02 closer, in the experiment.
        assert!(!is_better(
            "Are you commenting?",
            "Are you reading?",
            "ARE YOU NARRATING?"
        ));
    }

    #[test]
    fn cuts_an_endless_answer() {
        let answer = format!("ماذا؟ {}", "لا، ".repeat(30));
        assert_eq!(cut_loop(&answer), Some("ماذا؟ لا، لا، لا،"));
        let sentence = format!("{}لقد", "لقد غادر المكان! ".repeat(7));
        assert_eq!(cut_loop(&sentence).unwrap().matches("غادر").count(), 3);
    }

    #[test]
    fn keeps_normal_repetition() {
        for answer in ["", "لا! لا! لا! لا! لا! لا!", "ههههههههههههههههههههههههه", "نعم"]
        {
            assert_eq!(cut_loop(answer), None, "{answer}");
        }
    }

    #[test]
    fn base64_matches_the_standard() {
        for (bytes, expected) in [
            ("", ""),
            ("f", "Zg=="),
            ("fo", "Zm8="),
            ("foo", "Zm9v"),
            ("foobar", "Zm9vYmFy"),
        ] {
            assert_eq!(base64(bytes.as_bytes()), expected);
        }
        assert_eq!(base64(&[0xfb, 0xff, 0xfe]), "+//+");
    }
}
