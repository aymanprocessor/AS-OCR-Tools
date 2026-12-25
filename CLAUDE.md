# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## AS OCR Tools

Desktop tool: select an area of the screen, extract its text, translate it.
First module of a larger "OCR Tools" set.

### Main use

English comics to Arabic.

- Speech bubbles are usually ALL CAPS, short, and wrapped over several lines.
- Natural dialogue in context matters more than speed.
- Judge OCR and translation changes on real comic bubbles first.
- What was tried, with results: [docs/comic-experiment.md](docs/comic-experiment.md).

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
- `eframe` (`glow` renderer) for windows
- Phosphor icons (MIT), from the font in `assets/`
- Inter (SIL Open Font License), also in `assets/`: a choice for the interface that Windows does not
  have. One variable font file with every weight. It has no Arabic letters
- `unicode-bidi` to order Arabic text, which egui cannot do
- `arboard` for the clipboard, only through `clipboard::copy()`. Do not use egui's `copy_text()`:
  without its clipboard feature it silently copies nothing
- `rfd` for the save dialog and message boxes
- `windows-sys` for the global hotkey, for starting with Windows and for printing from the release build
- `tray-icon` for the tray icon
- Ollama on localhost with `translategemma:4b`, for offline translation
- `ureq` (blocking) and `serde_json` to talk to Ollama, and to GitHub with the TLS of Windows
- `rten` to run the bubble detector (ONNX) on the CPU. It is pure Rust, so the release stays one file
- `minisign-verify` to check the signature of an update
- `anyhow` for errors

## Commands

```
cargo run                        # wait in the background: Ctrl+Alt+T selects an area, Settings and Quit are in the tray
cargo run -- --select            # select an area once, now
cargo run -- --settings          # open the settings window (--about: at its About page)
cargo run -- path/to/image.png   # OCR and translate an image file, no window
cargo run -- --lang fra image.png  # source language: eng, fra, deu or spa, instead of the one in the settings
cargo test                       # all tests (tests/capture.rs needs a real screen)
cargo test <name>                # tests whose name contains <name>
```

Setup: `rustup component add rustfmt clippy`, `tesseract` on PATH or in its
default folder under Program Files (each `--lang` needs its
`.traineddata` file), and `ollama pull translategemma:4b`. The tests do not need Ollama.

## Pipeline

```mermaid
flowchart LR
    A[Capture screen] --> B[Select area and crop]
    B -->|Translate text: T| C[OCR] --> D[Translate] --> E[Show result]
    B -->|Translate bubbles: by itself, or Enter| H[Find the bubbles]
    H -->|one or none| F[Translate the image] --> E
    H -->|several| I[Read each, translate together] --> E
    F --> G[Check in the background] -->|only if clearly better| E
```

## Architecture

Target layout; files appear as their milestones start.

```
src/
  main.rs        starts the program, connects the modules
  lib.rs         declares the modules
  ocr.rs         image -> text
  capture.rs     screen -> image, image + rectangle -> PNG (milestone 2)
  background.rs  tray icon; starts the selection as a new process when the hotkey is pressed (milestone 5)
  hotkey.rs      the global hotkey: its text, and registering it with Windows
  startup.rs     starts the program with Windows (registry)
  select.rs      window: image -> rectangle and action, chosen with the mouse (milestone 4)
  popup.rs       the card with the translation, inside that window (milestone 5)
  settings.rs    what the user can change, and the file that keeps it
  settings_window.rs  the window that changes the settings
  about.rs       the About page and the banner of a new version, inside that window
  update.rs      GitHub release -> new program file
  theme.rs       colors, fonts, glass and animation of every window
  clipboard.rs   text -> system clipboard (milestone 5)
  arabic.rs      Arabic text -> lines that egui draws correctly (milestone 5)
  translate.rs   text -> translation (milestone 3); also the one function that talks to Ollama
  bubble.rs      image of one bubble -> translation, then the check; images of a group -> translations
  detect.rs      image -> the bubbles in it, in reading order
```

- `main.rs` only starts the program. Logic lives in modules under `lib.rs`.
- The background process starts itself again with `--select` for each selection, so a crash there does
  not stop the hotkey. It opens in about 0.3 seconds in the release build.
- The default hotkey is in `hotkey.rs`. The background process reads the settings again every second,
  so a new hotkey works without a restart. If another program uses it, a message says so and the
  tray icon stays.
- Windows hides the hotkeys of other programs from the settings window, so pressing one there does
  nothing. Only Reset can show "already used".
- The release build has no console. Errors go to a message box, except for an image file, which prints
  to the terminal that started it. PowerShell and cmd do not wait for it, so the prompt can come first.
- Start command-line programs with `CREATE_NO_WINDOW`, or a console window flashes in that build.
- `ocr`, `capture`, `detect`, `select` and `translate` must not depend on each other. `main.rs` gives
  `select` the detection, OCR and translation functions as `Tasks`. `bubble` uses only `translate`.
- The translation starts when the mouse is released (`Selector::finish_drag()`), and again after each
  change of the selection. "After selecting an area" in the settings chooses which one, or none.
- `select` uses `popup` and `settings`. `settings` uses `popup` only for `Kind`. `popup` uses `clipboard`. `settings_window` uses `settings`, `hotkey`, `startup`, `ocr` and
  `popup`, for the size of the preview. All windows use `theme`, and Arabic text goes through `arabic`.
- Every color is in `theme.rs`. Do not write a color in another module, except the white and black of
  the selection on the captured screen.
- The accent color is a setting. In egui it is `visuals.selection.bg_fill`; read it with
  `theme::accent(ui)`. Text on it takes `theme::on_accent(ui)`, because some accents are light.
- The size of the interface is the zoom of egui. `Settings::text_size()` takes it out again, so the
  translation keeps its own size.
- Glass: the settings window is transparent and Windows 11 blurs the desktop behind it (without that,
  the window is opaque). `PrintWindow` does not capture it. The toolbar and the card use a small
  blurred copy of the captured screen (5 ms for 2560x1440).
- The settings window has no title bar of Windows. `settings_window.rs` draws the buttons, and Windows
  still does the moving and resizing (`StartDrag`, `BeginResize`), so snapping works. A top margin in
  `DwmExtendFrameIntoClientArea` brings the old buttons back, faintly, behind ours.
- Animate only through `theme::progress()`, `theme::glide()` and egui's `animate_bool()`. All of them
  stop when "Animation effects" is off in Windows.
- egui's color picker has a copy button that does nothing here, so `settings_window.rs` draws its own.
- The settings window saves each change at once, so it has no Save button.
- The settings are in `%LOCALAPPDATA%\AS OCR Tools\settings.json`. Each selection is a new process,
  so it reads them again. A wrong or missing value becomes the default and is not an error.
- "Launch at startup" is only in the registry (`HKCU\...\Run`), not in that file. It holds the path of
  the program, so it must be turned on again after the program moves. Task Manager can block it
  without the settings window knowing.
- Updates work like in Prism (FortoGraphy/prism-download-manager). `update.rs` reads `latest.json` of
  the newest GitHub release: `version`, `url` and `signature`. The background process asks 5 seconds
  after its start and then every hour, and the settings window asks when it opens. Errors show only
  when the user pressed the button. Nothing is downloaded before that either.
- The signature covers the program and, as its trusted comment, `AS OCR Tools <version>`, so an old
  release cannot be offered as a new one. Nothing unchecked is written to the disk.
- The update is downloaded in pieces over 4 connections. From here one connection to GitHub gave
  between 0.1 and 2.7 MB/s; four took 5 to 19 seconds for 10 MB. No single GitHub server was always fast.
- There is no installer. Windows lets a running program be renamed, so the old file becomes
  `as-ocr-tools.old.exe` and the new one takes its place. The background process sees that its file
  has another time and starts again. It must first release the hotkey and the lock.
- Never change `PUBLIC_KEY` in `update.rs`: installed programs accept only updates signed with its
  secret key.
- `--lang` wins over the source language in the settings.
- OCR and translation run in a thread owned by a `Popup`. Changing the selection drops the `Popup`
  and its channel, so a late result is ignored. The work on a bubble also stops, and Ollama with it.
  A text translation still runs to its end in Ollama.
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
- `preload()` loads the model when the window opens. It must send the same `num_ctx` as the
  translation, or Ollama loads the model twice.
- The answer is streamed, because closing the connection is the only way to stop Ollama.
- Short menu items can get the wrong meaning ("Charge history" became a shipping log).

### Bubbles

- `bubble::translate()` sends the image to `translategemma:4b`. `bubble::correct()` lets the model read
  the text (English to English), translates that, translates both results back, and keeps the first
  one unless the second is at least 0.10 closer (`MIN_GAIN`).
- "Automatic correction" in the settings turns the check off: `Tasks::correct_bubble` is then `None`.
- The check must never make the first translation disappear: if it fails, the card shows no error.
- The text that the model reads is not exact, so the card has no "Copy original".
- An answer stops at 300 tokens or when it repeats itself.
- The same image can get another wording in another session, even at temperature 0. Compare counts
  over many bubbles, not single results.
- An area without text can get an invented description instead of "No text found".

### Groups of bubbles

- `detect::find_bubbles()` finds text, not outlines. Two or more start group mode; otherwise, or if the
  detection fails, the whole selection is one bubble.
- Two bubbles are in one row if they share at least 35% of the height of the shorter one (`SAME_ROW`).
  This is for one panel; across panels the order can be wrong.
- `bubble::translate_group()` reads each crop and translates all texts in one request, with a blank
  line between them. A "..." that goes on in the next bubble gets a single line break instead.
- The answer must have the same paragraphs and lines as the request. If not, every bubble is
  translated alone. Never show rows before this check: they could be shifted.
- A group is not checked by translating back. Only bubbles that are translated alone are.
- The detector is `assets/bubble-detector.onnx`, inside the program. It adds 16 MB with `rten`.

## Arabic text in egui

Tested on egui 0.38.1. Letters always connect, but egui has no bidi support:

- Plain egui reverses the word order, even on one line.
- With Segoe UI alone, one Arabic line is correct, but numbers and English words inside it come out
  reversed and a wrapped paragraph starts with its last line.
- Correct: Segoe UI, wrap the text in reading order, then reorder each line with `unicode-bidi` and
  draw its runs from left to right.
- "%" to the left of the number ("%15") is the standard order in Arabic text, not a bug.

`arabic.rs` does this:

- It loads the chosen font from the Windows fonts folder at runtime. Do not copy a font into the repo.
  If it was removed, Segoe UI replaces it. Without that too, only Translate fails, with an error in
  the card.
- The list is `FONTS` in `settings.rs`. `INTERFACE_FONTS` is only for the interface. All were checked on screen. Look at a new one before adding
  it: egui must connect its letters.
- egui guesses the direction of each piece from its letters, so a right-to-left piece without Arabic
  letters, such as ") (", is reversed and mirrored first.

## Milestones

- [x] 1. OCR an image file passed as an argument (`extract_text()` in `ocr.rs`)
- [x] 2. Capture the screen and crop a fixed rectangle, then OCR it
- [x] 3. Translate the extracted text
- [x] 4. Select the area with the mouse on a dimmed capture of the primary monitor (not a transparent
      window). Part A: selection that can be moved and resized. Part B: toolbar with Translate,
      Copy text, Save PNG and Cancel
- [x] 5. Part A: the translation in a card on the selection, with copy buttons. Part B: background
      process with a global hotkey and a tray icon

## Releases

The repository is `aymanprocessor/AS-OCR-Tools`, and it is public.

1. Change `version` in `Cargo.toml`, and write about it in `docs/RELEASE_NOTES.md`. Commit.
2. Push the commit, and then the tag `v<version>`. Ask me before each push.
3. `.github/workflows/release.yml` tests and builds. In a second job, `scripts/release.ps1` signs the
   program and writes `latest.json`. For a push to `master` the workflow only tests and builds.

- The secret key is in the GitHub secret `UPDATE_KEY`, and I keep a copy. Never read it. If it is
  lost, installed programs cannot be updated any more. It has no password, because `rsign` reads one
  only from a keyboard.
- `release.ps1` checks the signature with `PUBLIC_KEY`, so a wrong key stops the release.
- The published program contains the Visual C++ runtime (`crt-static`). A local build does not.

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
