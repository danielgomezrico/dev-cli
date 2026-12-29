---
name: dev
description: >
  Use when the disk is low or full, a command fails with "No space left on device" / ENOSPC,
  or before a large build: lists and deletes build artifacts, caches, stale worktrees and
  emulators without touching work in progress.
---

# dev — free disk space safely

Finds what eats a developer's disk and deletes it safely; agents free space with `dev agent` without touching work in progress.

## Install

```sh
cargo install --git https://github.com/danielgomezrico/mdev-cli   # puts `dev` on PATH
```

Run `dev install --agent claude,codex,opencode --yes` to add the session hook as well.

## Use

- Run `dev agent plan` to list what can be cleaned safely
- Run `dev agent clean <id>...` or `dev agent clean --safe` to free space
- Run `dev config` to see or change the warning thresholds

```sh
dev agent status                 # free space per volume: ok / warn / critical
dev agent plan                   # TOON list: id,size,path,status (safe | global | blocked: why)
dev agent plan --status blocked  # why things are kept
dev agent clean <id> <id>        # delete chosen ids (re-checked first; gone = no-op)
dev agent clean --safe           # fresh scan, delete every safe item
dev agent clean --safe --global  # also clean shared global caches when asked
dev config set disk.warn_free 30GB
```

## Rules

- Disk low, `No space left on device`/ENOSPC, or before big builds: run `dev agent plan`, then `dev agent clean <id>...` (or `dev agent clean --safe`).
- Never `rm -rf` build dirs, caches or worktrees by hand: dev skips anything in use, uncommitted, recent or part of another session.
- Thresholds: `dev config`.
- `global` items are shared caches (Gradle, Cargo, npm…): agents may delete them only at critical disk level (or with `--global` when asked) with no build running.
- Exit codes: 0 done or no-op, 1 nothing could be done, 2 usage error. Errors print `error:` and `help:` on stdout.
