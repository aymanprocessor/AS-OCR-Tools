# Comic translation experiment

December 2026. The goal: find a better way than Tesseract to translate English comics into Arabic,
on an RTX 3060 Ti (8 GB) with 16 GB of RAM.

**Decision:** translate the bubble directly from its image with `translategemma:4b`, then check the
result with the same model. The code is in `src/bubble.rs`.

The Arabic was graded by Claude, not by a native reader. Small differences mean little. Most images
come from one comic. The images are not in the repository.

## Ways to read and translate

10 small images (1 or 2 bubbles), 24 panels (62 bubbles) and 6 full pages. Every way with a
"detector" first cuts out the bubbles with `ogkalu/comic-text-and-bubble-detector`.

| | A | B | C | D |
|---|---|---|---|---|
| Reads | detector | `qwen3.5-9b`, whole image | detector, then `qwen3.5-9b` | as C |
| Translates | `translategemma:4b`, from the image | `qwen3.5-9b` | `qwen3.5-9b` | `translategemma:4b`, from the text |
| Read correctly: images | not measurable | 10/10 | 9/10 | 9/10 |
| Read correctly: panels | not measurable | 18/24 | 21/24 | 21/24 |
| Good Arabic: images | 8/10 | 9/10 | 4/10 | 8/10 |
| Good Arabic: panels | 7/24 | 6/24 | 4/24 | 10/24 |
| Good Arabic: bubbles in panels | 36/62 | 33/62 | 28/62 | 39/62 |
| Seconds per page | 10 | 27 | 58 | 35, plus changing models |

- A panel is good only if all its bubbles are. No way got a full page right.
- Tesseract found no text in 7 of the 24 panels. `--psm 6`, `--psm 11` and the `tessdata_best` model
  did not solve this.
- The detector found all 131 bubbles and captions, with none that were wrong, at a threshold of 0.7
  that was chosen on the same images.
- `qwen3.5-9b` in LM Studio fills the graphics card (7 to 7.5 GB in use) and needs 5 to 7 GB of RAM.
  `translategemma:4b` needs 4.3 GB and 1.5 GB.

## Automatic correction

67 single bubbles. The first translation comes from the image. The second comes from the English text
that a reader found in the image. Both are translated back into English and compared with that text by
chrF2, a score from 0 to 1. The second one wins if it is at least 0.10 closer.

| Reader | Good before | Good after | Fixed | Broken | Seconds per bubble |
|---|---|---|---|---|---|
| none | 39 | | | | 1.0 |
| `translategemma:4b`, English to English | 39 | 43 | 4 | 0 | 2.9 |
| `qwen3.5-9b` | 39 | 45 | 6 | 0 | 3.7, plus changing models |

- The first reader was chosen because it needs no second model.
- The comparison is necessary: always taking the second translation fixes 7 and breaks 6.
- The threshold was not tuned. From 0.001 to 0.2 the result was 43 or 44, with none broken.
- The reader is not exact. It rewords some text and can drop a word, so the card has no
  "Copy original".

## The same bubbles through `src/bubble.rs`

| | Good before | Good after | Fixed | Broken | First result | With the check |
|---|---|---|---|---|---|---|
| Experiment | 39 | 43 | 4 | 0 | 1.0 s | 2.9 s |
| Program, two equal runs | 37 | 42 | 5 | 0 | 1.0 s | 2.9 s |

The difference comes from the model, not from the program. Even at temperature 0, Ollama can word the
same image differently in another session. The experiment's own script also gave the new wordings.

## Several bubbles in one selection

58 bubbles in 19 groups. In B and C the model reads each bubble from its own crop, then translates all
texts in one request.

| | Good | Fixed | Broken | Seconds per group |
|---|---|---|---|---|
| A. each bubble alone, with the check | 35 | | | 8.5 |
| B. together, as numbered lines | 38 | 10 | 7 | 3.4 |
| C. together, with blank lines between | 38 | 8 | 5 | 3.3 |

- C was chosen: it breaks less, and 13 of 19 groups were the same in a second run, against 11 for B.
- Most of what C breaks comes from the reader, which can drop a word.
- With a blank line inside a sentence that goes on in the next bubble, C joined both into one
  translation. A single line break there keeps two.
- Through the program: 24 selections with 2 to 22 bubbles, except for one where the detector found
  only one. The number of translations was right in all of them. 4 bubbles take about 5 seconds and
  22 take 25.

The detector is the smallest file of `ogkalu/comic-text-and-bubble-detector`
(`detector-v4-s_int8.onnx`, 11.1 MB), at a threshold of 0.5. Compared with the large model on 37 images
with 133 texts, it missed a title logo and a poster, and found one extra. It takes 0.2 seconds on the
CPU. Touching bubbles were always separate.

## Known limits

- About a third of the bubbles stay wrong, mostly names, idioms and jokes. In most of them both
  translations are wrong, so a comparison cannot help.
- A bubble that is selected alone is translated without its context.
- In a group, the order can be wrong when the selection covers more than one panel.
- "IT'S BEEN SO LONG..." and "...GOOD, AND YOU?" can be two speakers. They still count as one
  sentence, but each keeps its own translation.
- In an area without text the model can describe the picture instead of saying that there is no text.
  The card can even show "Corrected" for it.
