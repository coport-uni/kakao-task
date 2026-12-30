# Repository setup checks, 2026-12-30

Checks of CommonClaude `RepoSetup.md` section 7, run in a Linux session
with CommonClaude at `3883269`.

| No. | Check                       | Result |
|-----|-----------------------------|--------|
| 1   | Submodule registered        | Pass, hash without a leading `-` |
| 2   | CommonClaude tracks `main`  | Pass, `main` |
| 3   | CommonClaude is the newest  | Pass, both hashes `3883269b0be93604348ce8746b55dba88c059a6f` |
| 4   | Hook paths rewritten        | Pass, `5` |
| 5   | Settings file valid         | Pass |
| 6   | Rule import line            | Pass, `@external/commonclaude/CLAUDE.md` |
| 7   | Rules applied in a session  | Pass on the PC, the session loaded the file deletion rule of section 1.1 |
| 8   | Write guard in a session    | Pass on the PC, writing `tests/debug_x.py` was blocked with a pointer to `claude_test/` |
| 9   | Read guard in a session     | Pass on the PC, reading `.env` was blocked |
| 10  | Lint hook in a session      | Pass on the PC, ruff reported the unused import F401 in a Python file, and rustfmt the format of a Rust file |
| 11  | Reproducible in a clone     | Pass, checks 1 to 6 repeated in a clone of the local repository, no changes after the sync script |

Checks 7 to 10 ran later the same day in a Claude Code session on the
operator's Windows 11 PC, with the real Write and Read tools (LP E4).
Check 11 used a local path, because the GitHub repository did not exist.
