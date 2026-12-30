#!/usr/bin/env bash
# PostToolUse hook: run rustfmt --check on each Rust file Claude writes.
#
# CommonClaude's post-write-lint.sh only checks Python files, and the
# submodule must not be edited, so this repository registers this script
# in .claude/settings.local.json instead.
set -euo pipefail

if ! command -v jq &>/dev/null; then
    echo "WARNING: jq is not installed; Rust lint hook skipped." >&2
    exit 0
fi

file_path=$(jq -r '.tool_input.file_path // empty')

# Claude Code on Windows passes backslash paths (CommonClaude LP E4).
file_path="${file_path//\\//}"

if [[ "$file_path" != *.rs ]] || [[ ! -f "$file_path" ]]; then
    exit 0
fi

if ! command -v rustfmt &>/dev/null; then
    echo "WARNING: rustfmt is not installed; Rust lint hook skipped." >&2
    exit 0
fi

# A file argument, not standard input: rustfmt --check exits 0 on
# standard input even when it prints a difference (CommonClaude LP Q4).
if ! difference=$(rustfmt --check --edition 2021 "$file_path" 2>&1); then
    printf "rustfmt differences in %s:\n%s\n" "$file_path" "$difference" >&2
    exit 2
fi
