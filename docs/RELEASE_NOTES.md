# Release notes

The workflow puts the part about a version on its release page.

## 0.3.0

- Select a panel with several bubbles, and each one gets its own translation. The bubbles and the
  translations have the same numbers. The bubbles are translated together, so each one has the context
  of the others.
- Click a translation to copy it, or use *Copy all*.
- Select one panel at a time: across panels, the order of the bubbles can be wrong.
- The program is about 16 MB larger, because it now contains the model that finds the bubbles. It
  runs on your computer, like the translation.

## 0.2.3

- The translation of a bubble starts by itself when you release the mouse. Move or resize the
  selection, and it starts again.
- *Settings > Translation > After selecting an area* can change this to plain text, or to only the
  toolbar, as before.

## 0.2.2

- Updates are downloaded over four connections, so one slow connection does not hold them up. This
  starts with the update after this one.
- A download that is interrupted goes on from where it stopped.
- Another example text in the settings.

## 0.2.1

- A small release to try the updates. The program itself is the same as 0.2.0.
- `SHA256SUMS.txt` can now be checked with `sha256sum -c`.

## 0.2.0

The first public release.

- Select a speech bubble on the screen and read it in Arabic. The translation runs on your computer.
- A better translation can replace the first one a moment later.
- Choose the shortcut, the colors, the fonts and the sizes in Settings.
- Updates: the program tells you about a new version and installs it when you click
  *Restart & update*.
