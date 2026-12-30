# ToDo

Append-only task log (CommonClaude `CLAUDE.md` section 4).

## 2026-12-30 | Phase 0: repository setup and development plan

Target: a new repository, `coport-uni/kakao-task`. Method: CommonClaude
`RepoSetup.md`, sections 6 and 7. Purpose: tick finished KakaoTalk tasks
through the official API, because the PlayMCP connector can only create
and read them. Requested by the operator in chat. Issue: not created yet,
the GitHub repository does not exist (see below).

- [x] Read `RepoSetup.md`, `CLAUDE.md` and `LearnedPatterns.md` (see LP E4, LP Q4)
- [x] Folders, CommonClaude submodule tracking `main`, sync script, base files
- [x] Rust lint hook and `rustfmt.toml` at 80 columns
- [x] API summary with the unknowns to measure
- [x] Development and verification plan, revision 1
- [x] RepoSetup section 7 checks 1 to 6 and 11, `docs/verification/2026_12_30_repo_setup.md`
- [ ] RepoSetup section 7 checks 7 to 10, in a Claude Code session on the PC
- [ ] Operator: create the private GitHub repository and push `main`
- [ ] Register this entry as a GitHub issue
- [ ] Operator: approve the plan and decide D1 to D4

## Proposed next, waiting for approval

Nothing below starts before the plan is approved. Each phase gets its own
dated entry and issue then. Details: `docs/design/development_plan.md`.

- [ ] Phase 1a: API client, guards, checks A1 to A8
- [ ] Phase 1b: login, encrypted storage, CLI, checks A9 to A14
- [ ] Phase 1c: feasibility on the real account, checks L1 to L7
- [ ] Phase 2: MCP server and Claude Desktop, checks A15 to A17 and L8 to L10
- [ ] Phase 3: shadow mode in the hourly task
- [ ] Phase 4: automatic completion of clear cases

## 2026-12-30 | Phase 1a: API client and guards

Target: `src/`, `tests/kakao/`. Method: Rust, written from the plan, no
patch. Purpose: list, complete and reopen tasks safely before any login
code exists. The operator approved the plan and this phase in chat. No
request goes to the real Kakao server.

- [x] RepoSetup section 7 checks 7 to 10 in a session on the PC (see LP E4)
- [x] Plan revision 3: decisions D1 to D4, guard G8, public repository
- [x] API summary: paging, single-task reply and `to` as documented
- [x] API client: listing in windows, read one, set completion (F5)
- [x] Guards G1 to G8 around complete and reopen (F6, F7)
- [x] Checks A1 to A8 against a loopback server, then broken on purpose
- [x] `cargo fmt`, `cargo clippy` and `cargo test` on Windows
- [ ] Pull request, merge by the operator
