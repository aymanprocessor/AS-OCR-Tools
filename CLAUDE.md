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
- `anyhow` for errors

## Commands

```
cargo run                        # OCR a fixed rectangle of the primary monitor
cargo run -- path/to/image.png   # OCR an image file
cargo test                       # all tests (the capture tests need a real screen)
cargo test <name>                # tests whose name contains <name>
```

Setup: `rustup component add rustfmt clippy`, and `tesseract` must be on PATH.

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
- Arabic output can contain invisible direction marks (such as U+200F).
  Strip them before translation in milestone 3.
- Use `ara+eng`, not `eng+ara`: with English first, large Arabic words can come out as
  Latin ("مرحبا" -> "Layo", 9 of 60 test images against 2). Dropped lines are not fixed by it.
- Do not add image preprocessing until several real images show the same problem.

## Milestones

- [x] 1. OCR an image file passed as an argument (`extract_text()` in `ocr.rs`)
- [x] 2. Capture the screen and crop a fixed rectangle, then OCR it
- [ ] 3. Translate the extracted text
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
