use std::io::{BufRead, BufReader, ErrorKind};
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
use serde_json::{Value, json};
use ureq::Agent;

pub(crate) const OLLAMA_CHAT_URL: &str = "http://127.0.0.1:11434/api/chat";
const MODEL: &str = "translategemma:4b";
const CONTEXT_LENGTH: u32 = 4096;
/// Long, because the first request also loads the model into memory.
pub(crate) const TIMEOUT: Duration = Duration::from_secs(120);
/// Lets the answer be as long as the context allows.
const NO_LIMIT: i32 = -1;
const TOO_LONG: &str = "the text is too long to translate; select a smaller area";

/// A language, named the way the TranslateGemma prompt expects.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Language {
    pub name: &'static str,
    pub(crate) code: &'static str,
}

pub(crate) const ARABIC: Language = Language {
    name: "Arabic",
    code: "ar",
};

/// The languages to translate from, by their Tesseract code. The first one is the default.
pub const SOURCES: [(&str, Language); 4] = [
    ("eng", language("English", "en")),
    ("fra", language("French", "fr")),
    ("deu", language("German", "de")),
    ("spa", language("Spanish", "es")),
];

const fn language(name: &'static str, code: &'static str) -> Language {
    Language { name, code }
}

/// Finds the source language for a Tesseract code such as `eng`.
pub fn source_language(tesseract_code: &str) -> Result<Language> {
    if tesseract_code == "ara" {
        bail!("the translation is always into Arabic, so the source cannot be ara");
    }
    SOURCES
        .into_iter()
        .find(|(code, _)| *code == tesseract_code)
        .map(|(_, language)| language)
        .with_context(|| format!("unsupported language {tesseract_code}; use eng, fra, deu or spa"))
}

/// Loads the model into memory, so that the first translation does not wait for it.
pub fn preload() -> Result<()> {
    preload_at(OLLAMA_CHAT_URL)
}

fn preload_at(url: &str) -> Result<()> {
    // Without messages Ollama only loads the model. Another context length in the translation
    // would load it again.
    let request = json!({
        "model": MODEL,
        "messages": [],
        "options": { "num_ctx": CONTEXT_LENGTH },
    });
    agent(TIMEOUT)
        .post(url)
        .send_json(&request)
        .map_err(|error| explain(error, TIMEOUT))?;
    Ok(())
}

/// Translates `text` into Arabic with a local Ollama model.
pub fn translate(text: &str, source: Language) -> Result<String> {
    translate_at(OLLAMA_CHAT_URL, TIMEOUT, text, source)
}

fn translate_at(url: &str, timeout: Duration, text: &str, source: Language) -> Result<String> {
    if text.trim().is_empty() {
        return Ok(String::new());
    }

    let content = prompt(&join_wrapped_lines(text), source, ARABIC);
    let message = json!({ "role": "user", "content": content });
    ask(url, timeout, message, NO_LIMIT, |_| true)
}

/// Sends one message to the model and returns its answer.
///
/// `keep_reading` sees the answer after each piece. When it returns false, the answer so far is
/// returned and the connection closes, which also makes Ollama stop.
pub(crate) fn ask(
    url: &str,
    timeout: Duration,
    message: Value,
    max_tokens: i32,
    keep_reading: impl Fn(&str) -> bool,
) -> Result<String> {
    let request = json!({
        "model": MODEL,
        "messages": [message],
        "stream": true,
        // By default Ollama silently drops the start of a text that does not fit.
        // These two make it report the problem instead.
        "truncate": false,
        "shift": false,
        "options": {
            "temperature": 0,
            "num_ctx": CONTEXT_LENGTH,
            "num_predict": max_tokens,
        },
    });

    let mut response = agent(timeout)
        .post(url)
        .send_json(&request)
        .map_err(|error| explain(error, timeout))?;
    let status = response.status().as_u16();

    // One JSON object per line. An error is a single line.
    let mut answer = String::new();
    for line in BufReader::new(response.body_mut().as_reader()).lines() {
        let line = line.map_err(|error| explain(error.into(), timeout))?;
        let part: Value =
            serde_json::from_str(&line).context("could not read the answer from Ollama")?;
        if status != 200 || part.get("error").is_some() {
            let message = part["error"].as_str().unwrap_or("no details");
            if status == 404 {
                bail!("model {MODEL} not found; run: ollama pull {MODEL}");
            }
            if message.contains("exceeds the context length") {
                bail!(TOO_LONG);
            }
            bail!("Ollama returned HTTP {status}: {message}");
        }
        if part["done_reason"] == "length" {
            bail!(TOO_LONG);
        }
        answer.push_str(part["message"]["content"].as_str().unwrap_or_default());
        if part["done"] == true || !keep_reading(&answer) {
            return Ok(answer.trim().to_string());
        }
    }
    bail!("Ollama stopped before the end of its answer")
}

fn agent(timeout: Duration) -> Agent {
    Agent::config_builder()
        .timeout_global(Some(timeout))
        .http_status_as_error(false)
        .proxy(None) // the text must not leave this computer
        .build()
        .into()
}

fn explain(error: ureq::Error, timeout: Duration) -> anyhow::Error {
    match error {
        ureq::Error::Timeout(_) => {
            anyhow!("Ollama did not answer within {} seconds", timeout.as_secs())
        }
        ureq::Error::Io(error) if error.kind() == ErrorKind::ConnectionRefused => {
            anyhow!("Ollama is not running; start it and try again")
        }
        other => anyhow!(other).context("could not talk to Ollama"),
    }
}

/// The prompt format from the TranslateGemma documentation, which requires the
/// two blank lines before the text.
pub(crate) fn prompt(text: &str, source: Language, target: Language) -> String {
    let role = role(source, target);
    let (source, target) = (source.name, target.name);
    format!(
        "{role}\n\
         Produce only the {target} translation, without any additional explanations or commentary. \
         Please translate the following {source} text into {target}:\n\n\n{text}"
    )
}

/// The first line of every TranslateGemma prompt.
pub(crate) fn role(source: Language, target: Language) -> String {
    let (name, code) = (source.name, source.code);
    let (target, target_code) = (target.name, target.code);
    format!(
        "You are a professional {name} ({code}) to {target} ({target_code}) translator. \
         Your goal is to accurately convey the meaning and nuances of the original {name} text \
         while adhering to {target} grammar, vocabulary, and cultural sensitivities."
    )
}

/// Joins lines that were wrapped in the middle of a sentence: the first has no
/// ending punctuation and the next starts with a lowercase letter.
fn join_wrapped_lines(text: &str) -> String {
    let mut joined = String::new();
    let mut previous = "";
    for (index, line) in text.lines().map(str::trim).enumerate() {
        if index > 0 {
            let wrapped = !previous.is_empty()
                && !previous.ends_with(['.', '!', '?', ':', ';', '…'])
                && line.starts_with(char::is_lowercase);
            joined.push(if wrapped { ' ' } else { '\n' });
        }
        joined.push_str(line);
        previous = line;
    }
    joined
}

#[cfg(test)]
pub(crate) mod tests {
    use std::io::Write;
    use std::net::TcpListener;
    use std::thread::{self, JoinHandle};

    use super::*;

    pub(crate) const ENGLISH: Language = Language {
        name: "English",
        code: "en",
    };

    /// Answers one request like Ollama would, and returns the request body.
    fn fake_ollama(status: u16, answer: Value) -> (String, JoinHandle<Value>) {
        let (url, server) = fake_answers(status, vec![answer]);
        (url, thread::spawn(move || server.join().unwrap().remove(0)))
    }

    /// The last line of a successful answer.
    pub(crate) fn done(content: &str) -> Value {
        json!({ "message": { "content": content }, "done": true, "done_reason": "stop" })
    }

    /// Answers one request with each of `answers`, and returns the request bodies.
    pub(crate) fn fake_answers(
        status: u16,
        answers: Vec<Value>,
    ) -> (String, JoinHandle<Vec<Value>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/api/chat", listener.local_addr().unwrap());
        let server = thread::spawn(move || {
            answers
                .into_iter()
                .map(|answer| {
                    let mut reader = BufReader::new(listener.accept().unwrap().0);
                    let request = read_request(&mut reader);
                    let answer = answer.to_string();
                    write!(
                        reader.get_mut(),
                        "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{answer}",
                        answer.len()
                    )
                    .unwrap();
                    request
                })
                .collect()
        });
        (url, server)
    }

    fn read_request(reader: &mut impl BufRead) -> Value {
        let mut length = 0;
        loop {
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            let line = line.trim().to_lowercase();
            if line.is_empty() {
                break;
            }
            if let Some(value) = line.strip_prefix("content-length:") {
                length = value.trim().parse().unwrap();
            }
        }
        let mut body = vec![0; length];
        reader.read_exact(&mut body).unwrap();
        serde_json::from_slice(&body).unwrap()
    }

    /// The error message for one answer from the fake server.
    fn error_for(status: u16, answer: Value) -> String {
        let (url, server) = fake_ollama(status, answer);
        let error = translate_at(&url, TIMEOUT, "Hello", ENGLISH).unwrap_err();
        server.join().unwrap();
        error.to_string()
    }

    fn closed_port_url() -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        format!("http://{}/api/chat", listener.local_addr().unwrap())
    }

    #[test]
    fn joins_a_wrapped_sentence() {
        assert_eq!(
            join_wrapped_lines("The file was\nsaved to\nyour disk."),
            "The file was saved to your disk."
        );
    }

    #[test]
    fn keeps_lines_after_ending_punctuation() {
        for end in ['.', '!', '?', ':', ';', '…'] {
            let text = format!("Done{end}\nnext");
            assert_eq!(join_wrapped_lines(&text), text);
        }
    }

    #[test]
    fn keeps_menu_items_on_separate_lines() {
        assert_eq!(join_wrapped_lines("File\nEdit\nView"), "File\nEdit\nView");
    }

    #[test]
    fn keeps_blank_lines_between_paragraphs() {
        let text = "First paragraph\n\nsecond paragraph";
        assert_eq!(join_wrapped_lines(text), text);
    }

    #[test]
    fn joins_windows_line_endings() {
        assert_eq!(
            join_wrapped_lines("The file\r\nwas saved"),
            "The file was saved"
        );
    }

    #[test]
    fn prompt_matches_the_documented_format() {
        assert_eq!(
            prompt("Hello", ENGLISH, ARABIC),
            "You are a professional English (en) to Arabic (ar) translator. Your goal is to accurately convey the meaning and nuances of the original English text while adhering to Arabic grammar, vocabulary, and cultural sensitivities.\nProduce only the Arabic translation, without any additional explanations or commentary. Please translate the following English text into Arabic:\n\n\nHello"
        );
    }

    #[test]
    fn sends_the_whole_text_in_one_request() {
        let (url, server) = fake_ollama(200, done(" مرحبا \n"));
        let text = "The file was\nsaved.\n\nFile\nEdit";
        assert_eq!(translate_at(&url, TIMEOUT, text, ENGLISH).unwrap(), "مرحبا");

        let request = server.join().unwrap();
        let content = request["messages"][0]["content"].as_str().unwrap();
        assert!(content.ends_with(":\n\n\nThe file was saved.\n\nFile\nEdit"));
        assert_eq!(request["options"]["num_predict"], NO_LIMIT);
        assert_eq!(request["truncate"], false);
        assert_eq!(request["shift"], false);
    }

    #[test]
    fn preload_uses_the_context_length_of_the_translation() {
        let (url, server) = fake_ollama(200, json!({ "done_reason": "load" }));
        preload_at(&url).unwrap();
        let preload = server.join().unwrap();

        let (url, server) = fake_ollama(200, done("مرحبا"));
        translate_at(&url, TIMEOUT, "Hello", ENGLISH).unwrap();
        let translation = server.join().unwrap();

        assert_eq!(preload["messages"], json!([]));
        assert_eq!(preload["model"], translation["model"]);
        assert_eq!(
            preload["options"]["num_ctx"],
            translation["options"]["num_ctx"]
        );
    }

    #[test]
    fn empty_text_sends_no_request() {
        let translation = translate_at(&closed_port_url(), TIMEOUT, " \n ", ENGLISH);
        assert_eq!(translation.unwrap(), "");
    }

    #[test]
    fn explains_a_missing_model() {
        let error = error_for(404, json!({ "error": "model 'x' not found" }));
        assert!(error.contains("ollama pull translategemma:4b"), "{error}");
    }

    #[test]
    fn long_input_is_an_error() {
        let answer = json!({ "error": "the input length exceeds the context length" });
        assert_eq!(error_for(400, answer), TOO_LONG);
    }

    #[test]
    fn cut_translation_is_an_error() {
        let answer = json!({ "message": { "content": "مر" }, "done_reason": "length" });
        assert_eq!(error_for(200, answer), TOO_LONG);
    }

    #[test]
    fn reports_other_ollama_errors() {
        let error = error_for(500, json!({ "error": "out of memory" }));
        assert_eq!(error, "Ollama returned HTTP 500: out of memory");
    }

    #[test]
    fn explains_that_ollama_is_not_running() {
        let error = translate_at(&closed_port_url(), TIMEOUT, "Hello", ENGLISH).unwrap_err();
        assert!(error.to_string().contains("not running"), "{error}");
    }

    #[test]
    fn explains_a_timeout() {
        // Connections wait in the queue of a listener that never accepts them.
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/api/chat", listener.local_addr().unwrap());
        let error = translate_at(&url, Duration::from_secs(1), "Hello", ENGLISH).unwrap_err();
        assert_eq!(error.to_string(), "Ollama did not answer within 1 seconds");
    }

    /// Sends `parts` as one streamed answer and asks for it.
    fn streamed(parts: &[&str], keep_reading: impl Fn(&str) -> bool) -> Result<String> {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/api/chat", listener.local_addr().unwrap());
        let body = parts.join("\n");
        let server = thread::spawn(move || {
            let mut reader = BufReader::new(listener.accept().unwrap().0);
            read_request(&mut reader);
            let length = body.len();
            write!(
                reader.get_mut(),
                "HTTP/1.1 200 X\r\nContent-Length: {length}\r\n\r\n{body}"
            )
            .unwrap();
        });
        let answer = ask(&url, TIMEOUT, json!({}), NO_LIMIT, keep_reading);
        server.join().unwrap();
        answer
    }

    const PARTS: [&str; 3] = [
        r#"{"message":{"content":"one "}}"#,
        r#"{"message":{"content":"two"}}"#,
        r#"{"message":{"content":""},"done":true,"done_reason":"stop"}"#,
    ];

    #[test]
    fn joins_the_pieces_of_an_answer() {
        assert_eq!(streamed(&PARTS, |_| true).unwrap(), "one two");
    }

    #[test]
    fn stops_reading_when_told_to() {
        assert_eq!(streamed(&PARTS, |answer| answer.is_empty()).unwrap(), "one");
    }

    #[test]
    fn half_an_answer_is_an_error() {
        assert!(streamed(&PARTS[..2], |_| true).is_err());
        let failed = [PARTS[0], r#"{"error":"out of memory"}"#];
        let error = streamed(&failed, |_| true).unwrap_err().to_string();
        assert!(error.contains("out of memory"), "{error}");
    }

    #[test]
    fn knows_the_source_languages() {
        assert_eq!(source_language("eng").unwrap(), ENGLISH);
        assert!(source_language("ara").is_err());
        assert!(source_language("xyz").is_err());
    }
}
