---
name: dev
description: >
  Use when the disk is low or full, a command fails with "No space left on device" / ENOSPC,
  or before a large build: lists and deletes build artifacts, caches, stale worktrees and
  emulators without touching work in progress. Also use when memory is low, a process was
  killed for memory, or orphaned node, python, mcp or headless browser processes, idle agent
  sessions or unused MCP servers must be found and stopped.
---

# dev — free disk space and memory safely

Finds what eats a developer's disk and memory and frees it safely; agents use `dev free`, `dev agent` and `dev free-ram-space` without touching work in progress.

## Install

```sh
cargo install --git https://github.com/danielgomezrico/mdev-cli   # puts `dev` on PATH
```

Run `dev install --agent claude,codex,opencode --yes` to add the session hook as well.

## Use

- Run `dev free` to free safe memory now and list the disk items that need a yes from the user
- Run `dev agent plan` to list what can be cleaned safely
- Run `dev agent clean <id>...` or `dev agent clean --safe` to free space
- Run `dev free-ram-space` when memory is low, then `dev free-ram-space clean --safe`
- Run `dev config` to see or change the warning thresholds

```sh
dev free                         # frees safe memory; disk items wait for a yes
dev free --dry-run               # the same list, frees nothing
dev free ~/app --only projects   # disk part limited to a folder and categories

dev agent status                 # free space per volume: ok / warn / critical
dev agent plan                   # TOON list: id,size,path,status (safe | global | blocked: why)
dev agent plan --status blocked  # why things are kept
dev agent clean <id> <id>        # delete chosen ids (re-checked first; gone = no-op)
dev agent clean --safe           # fresh scan, delete every safe item
dev agent clean --safe --global  # also clean shared global caches when asked
dev config set disk.warn_free 30GB

dev free-ram-space                      # TOON list: id,mb,kind,name,status (safe | ask | blocked),why
dev free-ram-space clean --safe         # leftovers, sessions idle for hours, idle daemons and models
dev free-ram-space clean <id>           # one item; prints how to resume a closed session
dev free-ram-space mcp list             # MCP servers with their copies and memory
dev free-ram-space mcp disable <name>   # undo: mcp enable <name> [--project <path>]
dev free-ram-space startup list         # what starts at login
dev free-ram-space history              # what filled memory before
```

## Rules

- Short of memory and disk: `dev free` frees safe memory and lists safe disk items. It deletes from the disk only after a person says yes on its screen; for you it prints the command to run after your user agrees.
- Disk low, `No space left on device`/ENOSPC, or before big builds: run `dev agent plan`, then `dev agent clean <id>...` (or `dev agent clean --safe`).
- Never `rm -rf` build dirs, caches or worktrees by hand: dev skips anything in use, uncommitted, recent or part of another session.
- Memory low, processes killed or leftovers of a finished task: run `dev free-ram-space`, then `dev free-ram-space clean --safe`. Free an `ask` item only when the user agrees; never `kill` or `pkill` by name.
- Thresholds: `dev config`.
- `global` items are shared caches (Gradle, Cargo, npm…): agents may delete them only at critical disk level (or with `--global` when asked) with no build running.
- Exit codes: 0 done or no-op, 1 nothing could be done, 2 usage error. Errors print `error:` and `help:` on stdout.
