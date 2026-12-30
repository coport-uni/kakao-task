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
| 7   | Rules applied in a session  | NOT VERIFIED |
| 8   | Write guard in a session    | NOT VERIFIED. The script alone blocks `tests/debug_x.py`, exit 2 |
| 9   | Read guard in a session     | NOT VERIFIED. The script alone blocks `.env`, exit 2 |
| 10  | Lint hook in a session      | NOT VERIFIED. `rust_lint_hook.sh` alone rejects a badly formatted file, exit 2, and accepts a clean one, exit 0. The Python hook was not run |
| 11  | Reproducible in a clone     | Pass, checks 1 to 6 repeated in a clone of the local repository, no changes after the sync script |

Checks 7 to 10 need a Claude Code session opened in this repository on the
operator's PC. A hand-written payload does not replace them (LP E4).
Check 11 used a local path, because the GitHub repository did not exist.
