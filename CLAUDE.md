@external/commonclaude/CLAUDE.md

# kakao-task

Local MCP server and CLI that lists, completes and reopens KakaoTalk Talk
Calendar tasks through the official Kakao REST API. The rules below win
over the imported CommonClaude rules where they differ.

Start with [`docs/design/development_plan.md`](docs/design/development_plan.md).
No feature work starts before the operator has approved the matching phase
in `ToDo.md`.

## Language and Style

| Item      | Rule                                                              |
|-----------|-------------------------------------------------------------------|
| Language  | Rust, edition 2021. CommonClaude's Python naming table is replaced by the standard Rust names: `UpperCamelCase` types, `snake_case` functions, `UPPER_SNAKE_CASE` constants |
| Width     | 80 columns, set in `rustfmt.toml`                                 |
| Lint gate | `cargo fmt --check`, `cargo clippy --all-targets --locked -- -D warnings`, `cargo test --locked` |
| Public items | A `///` doc comment that says what and why                     |

## Secrets

1. The REST API key, client secret, authorization code, access token and
   refresh token never appear in the repository, a log, an error message,
   an MCP response, an issue, a PR or a chat.
2. They are stored only under `%LOCALAPPDATA%\kakao-task`, encrypted for
   the Windows user. That folder is outside every folder Claude can reach.
3. Only the operator types them, at the hidden prompt of
   `kakao-task login`.

## Personal Data

Task text names real people. Issues, PRs, docs, fixtures and test output
use invented text only. A live record states counts, statuses and shapes,
never task text or a `task_id`.

## Writes to the Real Account

The real Kakao account counts as hardware under CommonClaude section 5.1.

1. Live writes run only with the operator present.
2. They touch only a task whose text starts with `[kakao-task test]`.
3. There is no delete or edit function, in the code or as a test helper.
4. A write whose result is unknown is checked with a read. It is never
   sent again blindly.

## Repository Layout

| Path                     | Purpose                                        |
|--------------------------|------------------------------------------------|
| `src/`                   | Program source, created in phase 1             |
| `tests/`                 | Tests that need no Kakao account               |
| `claude_test/`           | One-off diagnostics, see its README            |
| `docs/`                  | Plan, API notes, verification records          |
| `external/commonclaude/` | Rules and hooks, submodule tracking `main`     |
| `utils/scripts/`         | Helper scripts, see `utils/README.md`          |
| `ToDo.md`                | Append-only task log (CommonClaude section 4)  |
