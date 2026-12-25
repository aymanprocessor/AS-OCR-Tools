# AS OCR Tools

A Windows program that translates what is on your screen into Arabic. Made for English comics: press
a shortcut, draw a box around a speech bubble, and read it in Arabic on top of the page.

The text is translated on your computer and is not sent anywhere. The program only contacts GitHub,
to look for a new version. You can turn that off in Settings.

## Install

1. Install [Ollama](https://ollama.com) and run `ollama pull translategemma:4b`.
2. To copy or translate plain text, also install
   [Tesseract](https://github.com/UB-Mannheim/tesseract/wiki). Bubbles do not need it.
3. Download `as-ocr-tools.exe` from the
   [newest release](https://github.com/aymanprocessor/AS-OCR-Tools/releases/latest) into a folder of
   your own, and start it. An icon appears next to the clock.

Windows may warn about an unknown publisher, because the program has no paid certificate. Compare its
hash with `SHA256SUMS.txt` if you want to be sure.

## Use

| Key | Action |
|---|---|
| Ctrl+Alt+T | Select an area, from any program |
| Enter | Translate the bubbles, or try again after an error |
| T | Translate plain text |
| Ctrl+C | Copy the text |
| Ctrl+S | Save as PNG |
| Esc | Cancel |

The bubble is translated as soon as you release the mouse. Settings > Translation can change this to
plain text, or to nothing until you press a key.

You can also select a panel with several bubbles. Each one gets a number, and the card shows its
translation next to the same number. Click a translation to copy it. Select one panel at a time: across
panels, the order of the bubbles can be wrong.

Settings and Quit are in the menu of the icon. Only the primary monitor is captured.

## Build

`cargo build --release`, with the stable Rust toolchain.

## License

[MIT](LICENSE). The Inter font is under the [SIL Open Font License](assets/Inter-LICENSE.txt), the
Phosphor icons are under the [MIT License](assets/Phosphor-LICENSE.txt), and the
[bubble detector](https://huggingface.co/ogkalu/comic-text-and-bubble-detector) is under the
[Apache License 2.0](assets/bubble-detector-LICENSE.txt).
