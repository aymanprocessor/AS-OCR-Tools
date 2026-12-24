# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## OCR Translator

Desktop tool: select an area of the screen, extract its text, translate it.
First module of a larger "OCR Tools" set.

## How to work with me

I am an experienced full-stack developer who is new to Rust.

- Explain in Arabic; keep code and technical terms in English.
- Work on one milestone at a time. Do not start the next one until I say so.
- Commit after each milestone, once the checks below pass.
- Write the full code yourself, with a short summary after each change.
- When a check fails, fix it yourself and tell me what was wrong.
- Ask before adding a crate, and say why the standard library is not enough.

## Stack

- Rust, stable toolchain
- Tesseract, called as a command-line program through `std::process::Command`
- `xcap` for screen capture (also encodes the PNG)
- Ollama on localhost with `translategemma:4b`, for offline translation
- `ureq` (blocking, no TLS) and `serde_json` to talk to Ollama
- `anyhow` for errors

## Commands

```
cargo run                        # OCR a fixed rectangle of the primary monitor, translate to Arabic
cargo run -- path/to/image.png   # same for an image file
cargo run -- --lang fra image.png  # source language: eng (default), fra, deu, spa
cargo test                       # all tests (the capture tests need a real screen)
cargo test <name>                # tests whose name contains <name>
```

Setup: `rustup component add rustfmt clippy`, `tesseract` on PATH (each `--lang` needs its
`.traineddata` file), and `ollama pull translategemma:4b`. The tests do not need Ollama.

## Pipeline

```mermaid
flowchart LR
    A[Select area] --> B[Capture pixels] --> C[OCR] --> D[Translate] --> E[Show result]
```

## Architecture

Target layout; files appear as their milestones start.

```
src/
  main.rs        starts the program, connects the modules
  lib.rs         declares the modules
  ocr.rs         image -> text
  capture.rs     screen -> image (milestone 2)
  translate.rs   text -> translation (milestone 3)
```

- `main.rs` only starts the program. Logic lives in modules under `lib.rs`.
- `ocr`, `capture` and `translate` must not depend on each other.
- Create a module file when its milestone starts, not before.
- Add a trait only when a second implementation exists (another translator or OCR engine).
- Move to a Cargo workspace with a shared `ocr-core` crate only when the second tool starts.

## Known OCR behavior

- Icons next to text can add stray symbols or make Tesseract drop a line.
  Cropping them out fixed it. On the one image tested, 2x/3x scaling, inverting
  colors, changing language order and `--psm 6` did not.
- Output for right-to-left languages can contain invisible direction marks (such as U+200F).
  Strip them before translation if such a language becomes a source. Today none is.
- The default is `eng` alone, so Arabic on screen comes out as meaningless Latin letters.
  If both are ever needed, use `ara+eng`, not `eng+ara`: with English first, large Arabic words
  can come out as Latin ("مرحبا" -> "Layo", 9 of 60 test images against 2).
  Neither order brings back dropped lines.
- Do not add image preprocessing until several real images show the same problem.

## Translation behavior

- The target is always Arabic. The whole text goes in one request, in the exact prompt format
  from the model's page, including the two blank lines before the text.
- `join_wrapped_lines()` joins a line with the next when it has no ending punctuation and the next
  starts lowercase. Accepted limits: a wrap before a capital letter is not joined, and lowercase
  menu items are. Do not add more rules.
- By default Ollama silently drops the start of a prompt longer than `num_ctx`. Always send
  `truncate: false` and `shift: false`. They are missing from the `/api/chat` docs; tested on 0.21.2.
- Short menu items can get the wrong meaning ("Charge history" became a shipping log).

## Milestones

- [x] 1. OCR an image file passed as an argument (`extract_text()` in `ocr.rs`)
- [x] 2. Capture the screen and crop a fixed rectangle, then OCR it
- [x] 3. Translate the extracted text
- [ ] 4. Select the area with the mouse on a transparent overlay
- [ ] 5. Global hotkey, copy to clipboard, result popup

## Code rules

- Minimal, readable code. No abstractions until something needs them twice.
- Return `anyhow::Result` and add `.context(...)` where a failure needs explaining.
- No `unwrap()` or `expect()` outside tests.
- API keys come from environment variables, never from source files.
- Use Mermaid for diagrams.

## Before calling a change done

```
cargo fmt
cargo clippy -- -D warnings
cargo test
```
