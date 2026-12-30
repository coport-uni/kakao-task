# kakao-task

Marks a KakaoTalk to-do item as done when the work behind it is done.

> **Status: planning.** The repository is set up. There is no program to
> run yet. A demo image and the install steps come with phase 1.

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

## Quick Start for contributors

Needs git, bash, jq and access to this private repository.

```bash
git clone --recurse-submodules https://github.com/coport-uni/kakao-task
cd kakao-task
bash utils/scripts/sync_commonclaude.sh
```

## Where to read next

| Document                                                       | Content                             |
|----------------------------------------------------------------|-------------------------------------|
| [`docs/design/development_plan.md`](docs/design/development_plan.md) | Features, phases, verification |
| [`docs/reference/kakao_rest_api/README.md`](docs/reference/kakao_rest_api/README.md) | The API calls used |
| [`ToDo.md`](ToDo.md)                                           | Task log                            |
| [`CLAUDE.md`](CLAUDE.md)                                       | Project rules                       |
