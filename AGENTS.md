# Agent Instructions

## Rules and commands

- Rules with their reasons, wrong and right samples: `docs/ai/rules.md`, from `tools/ai/rules.json`. Change a rule only with the skill `ai-architecture:evolve-ai-rules`.
- `make help` lists all commands. After an edit: `make check_quick FILES="…"`. Done means `make check` passes.
- Do not weaken a test, a rule or a limit. When a test contradicts the spec, stop and say so.
- Variables and keys come from 1Password, through `tools/scripts/secrets_run.sh`, and only from the vault `proj-cli-dev`. Never open another vault, never print a value, never write a `.env` file. One is missing: say its name and stop.

## Why is the code like this?

- Ask before you read code or guess: `make specs_ask Q="…"` (ranked spec sections) and `make specs_why FILE=src/main.rs` (decisions that govern a file).
- Code has no comments. A reason that the code cannot show is a decision entry in the spec of its area (`docs/specs/README.md`).
- A change that makes an entry wrong edits the entry in the same commit. `make check_change` checks the change.

## Tasks

- Tasks live in beads (`bd`), never in a Markdown list. Guide: `docs/specs/tasks.md`. What is done and missing: `make tasks_list SPEC=purge.md`.
- Start: `bd ready`, `bd update <id> --claim`. End: `bd close <id> --reason "…"`, `make tasks_save`, and the export goes in the same commit as the work.

## Surprises and prohibitions

- Never print diagnostic logs to `stdout`: `dev agent` emits machine-parsed TOON on `stdout` (and JSON on `dev agent hook enospc`). Use bare `d(...)`, `w(...)`, `e(...)` from `crate::logger`.
- Refresh GitNexus only in the main checkout (`gitnexus analyze --index-only`), never inside a git worktree.
- Run impact analysis via GitNexus before editing symbols and `detect_changes` before committing.
