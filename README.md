# kakao-task

Marks a KakaoTalk to-do item as done when the work behind it is done.

> **Status: phase 1b.** Login and commands exist and pass their tests
> against a stand-in for Kakao. They have not been tried on a real account
> yet. For now the program changes only items whose text starts with
> `[kakao-task test]`. The assistant connection and a demo image come later.

## The problem

KakaoTalk, the Korean messenger, has a to-do list inside its calendar. An
hourly assistant already adds items to that list. The connector it uses can
add and read items but cannot tick them off, so finished work stays open.

## What it will do

A small program on the user's own PC asks Kakao's official web interface,
its REST API, to tick one item. It speaks MCP, the Model Context Protocol,
which is how an assistant such as Claude calls local tools.

| Tool            | Effect                                 |
|-----------------|----------------------------------------|
| `task_list`     | Reads to-do items and their ids        |
| `task_complete` | Ticks one item                         |
| `task_reopen`   | Unticks one item, to undo a mistake    |

It cannot delete or edit items, and it cannot read chats.

## Commands

Windows only. Build with `cargo build --release --locked`, the program is
then `target\release\kakao-task.exe`. It needs an app of your own on
[Kakao Developers](https://developers.kakao.com/) with Kakao Login, the
`talk_calendar_task` consent item, a client secret and the redirect
address `http://localhost:3000/oauth`.

| Command | Effect |
|---------|--------|
| `kakao-task login` | Asks for the app's key and secret without showing them, then opens the browser |
| `kakao-task status` | Tells whether a login is stored and how long it lasts |
| `kakao-task list --from 2026-12-01 --to 2027-01-31` | Lists items: status, due date, id, text |
| `kakao-task complete --id <task id> --content <text of the task>` | Ticks one item. The text must match, so a wrong id does no harm |
| `kakao-task reopen --id <task id> --content <text of the task>` | Unticks one item |

| Exit code | Meaning |
|-----------|---------|
| 0 | Done, or already in that state |
| 1 | Error, nothing was changed |
| 2 | Refused by a safety rule, nothing was changed |
| 3 | Sent, but the result is unknown. Look in KakaoTalk first |
| 4 | A new login is needed |

The login is encrypted for your Windows account and stored in
`%LOCALAPPDATA%\kakao-task`, next to `changes.jsonl`, a log of the changes
without their text.

## Quick Start for contributors

Needs git, bash, jq and Rust. The tests need no Kakao account: they talk
to a stand-in server on your own PC.

```bash
git clone --recurse-submodules https://github.com/coport-uni/kakao-task
cd kakao-task
bash utils/scripts/sync_commonclaude.sh
cargo test --locked
```

## Where to read next

| Document                                                       | Content                             |
|----------------------------------------------------------------|-------------------------------------|
| [`docs/design/development_plan.md`](docs/design/development_plan.md) | Features, phases, verification |
| [`docs/reference/kakao_rest_api/README.md`](docs/reference/kakao_rest_api/README.md) | The API calls used |
| [`ToDo.md`](ToDo.md)                                           | Task log                            |
| [`CLAUDE.md`](CLAUDE.md)                                       | Project rules                       |
