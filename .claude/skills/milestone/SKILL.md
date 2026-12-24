---
name: milestone
description: Check that the current milestone is finished, then mark it done
disable-model-invocation: true
---

Finish milestone $ARGUMENTS from CLAUDE.md.

1. Run `cargo fmt`.
2. Run `cargo clippy -- -D warnings`.
3. Run `cargo test`.
4. If a check fails, fix it yourself, rerun the checks, and tell me what was wrong.
5. Mark the milestone `[x]` in CLAUDE.md.
6. Show me the changes and suggest a commit message. Commit only after I say yes.
