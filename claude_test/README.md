# claude_test

One-off diagnostics (CommonClaude section 3). Rules on secrets, personal
data and live writes in the root `CLAUDE.md` apply here too.

| File | Purpose | What was learned |
|------|---------|------------------|
| `login_rehearsal.rs` | Login with invented values, real browser and port 3000, but no Kakao | 2026-12-31: typed words stay hidden, the browser opens and returns the code, both values arrive unchanged |
