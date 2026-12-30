# utils

Helper scripts that support the work but are not part of the program
(CommonClaude RepoSetup.md section 4).

| File                           | Purpose                                              |
|--------------------------------|------------------------------------------------------|
| `scripts/sync_commonclaude.sh` | Moves `external/commonclaude` to the newest `main` and regenerates `.claude/settings.json` |
| `scripts/rust_lint_hook.sh`    | PostToolUse hook: `rustfmt --check` on written `.rs` files |

`rust_lint_hook.sh` is registered in `.claude/settings.local.json`, which
is not committed. After a fresh clone, create it with:

```json
{
  "hooks": {
    "PostToolUse": [
      {
        "matcher": "Write|Edit",
        "hooks": [
          {
            "type": "command",
            "command": "bash \"$CLAUDE_PROJECT_DIR\"/utils/scripts/rust_lint_hook.sh",
            "timeout": 30
          }
        ]
      }
    ]
  }
}
```

`bin/` is empty. The program is built from this repository.
