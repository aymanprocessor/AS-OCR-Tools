---
name: build-release
description: Build the release version of OCR Translator. Use right after every successful git commit in this project, without being asked, and when the user asks for a release build.
---

Build the release version from the last commit.

1. Run `git status --short`. If there are uncommitted changes, still build, but say that the build
   contains them.
2. Check whether the release program is running, because Windows locks its file:

   ```powershell
   Get-Process ocr-translator -ErrorAction SilentlyContinue | Where-Object Path -eq "$PWD\target\release\ocr-translator.exe" | Select-Object Id, StartTime
   ```

   If it is running, do not stop it. Ask me to choose Quit in the tray, and build after I say it is
   closed.
3. Run `cargo build --release`.
4. If the build fails, show the error and fix it, but do not commit the fix until I say yes.
5. Tell me the short hash of the commit, the size of `target\release\ocr-translator.exe`, and this
   command to start it:

   ```powershell
   Start-Process "L:\DATA\AS OCR Tools\target\release\ocr-translator.exe"
   ```

Do not start the program, push, or make a tag or a GitHub release.
