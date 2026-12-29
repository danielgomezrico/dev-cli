# Tasks

Tasks live in beads (`bd`), an issue tracker for agents with a graph of dependencies. No TODO list in Markdown, in code or in a chat. `bd prime` prints the full reference of the installed version; when it differs from this page, it wins.

## Spec first, then task

Each task names the spec entry that it makes true, as `<file.md>#<heading>`. New behavior: write the feature entry with the state `planned: <reason>` first, then its tasks. A bug names the entry that the product breaks. Only a `chore` or a `spike` may have no spec.

```bash
bd create "Orders keep their price" -t epic -p 1 --spec-id "docs/specs/orders.md#orders-keep-their-price"
bd create "Property test for the price" --parent <epic> --spec-id "docs/specs/orders.md#orders-keep-their-price" \
  --acceptance "make test_unit passes with the new property"
```

The acceptance is something that a command can show. The task does not repeat the spec: a reason that you find while you work goes in a decision entry, not in the task.

## Before a plan

- `make tasks_list SPEC=<file or heading>`: done and missing for each spec.
- `bd ready`, `bd list --all`, `bd show <id>`, `bd search <text>`; what was closed: `bd list --all --closed-after <date>`; the story of one task: `bd history <id> --events`.

## Plan

- Epics with children (`--parent`). Types: bug, feature, task, epic, chore, decision, spike, story, milestone. Priority 0 (highest) to 4.
- `bd dep add <blocked> <blocker>` for order. Tasks with no link between them can run in parallel.
- A fact worth keeping about the work: `bd remember "…"`, and `bd recall <key>`. A fact about the product goes in the specs.

## Work

1. `bd ready`, then `bd update <id> --claim`. One agent for each task.
2. Something new comes up: `bd create "…" --deps discovered-from:<id>`, and go on.
3. Done means that the acceptance was run and passed: `bd close <id> --reason "<what proves it>"`. A `planned` feature becomes `ready` in the same change.
4. `make tasks_save`, and commit `.beads/issues.jsonl` with the work.

## In git

The database is local and not in git. `.beads/issues.jsonl` is its text export and is committed, so that a clone has the tasks.

- After a pull: `make tasks_load`. It skips rows that are older than yours.
- In a new clone: `bd init --from-jsonl -p <prefix of the ids>`. Without `-p`, new tasks get the name of the folder.
- A git worktree uses the database of the main checkout. Run `make tasks_save` in the worktree, so that the export is in the commit of its branch.
- A conflict in the file: do not edit it by hand. Take either side, `make tasks_load` for each of both versions, then `make tasks_save`.
- `bd dolt push` and `bd dolt pull` sync the database itself. Only when the user asks.
