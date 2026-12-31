# Free memory and disk in one run

`dev free` frees safe memory at once, asks on a screen which safe disk items to delete, and prints one TOON answer.

## Decisions

### Free memory and disk at the same time and only what is safe

- **What**: `dev free` runs the memory clean beside the scan of the disk, each with its own rules for `safe`; it has no flag for `ask` items or shared caches and only names them with the command that lists them.
- **Why**: One call covers both shortages, and the question about the disk is ready when the memory is already free.
- **Who**: Agents, and people who want space now.
- **When**: 2026-12-31, accepted.
- **Where**: `src/engine/free.rs` (`free`), `src/commands/free/mod.rs` (`run`), `src/wrappers/parallel.rs` (`both`), `src/engine/ram/service.rs` (`clean`), `src/engine/disk_clean.rs` (`scan_safe`, `delete`).
- **How**: Both halves return results and print nothing. Paths and config are checked before either starts, so a typing error frees nothing. A session that the memory half closes is written down first, and the disk half [keeps its worktree](activity.md#keep-what-a-session-that-dev-closed-needs-to-resume).
- **How much**: As long as the slower half, the scan of the disk. The folder arguments, `--only` and `--skip` limit the disk half only.

### Disk items wait for a yes on a screen

- **What**: `dev free` deletes a disk item only after a person confirms it on the ratatui checklist of `dev free-disk-space`. No flag skips the question. Safe memory needs no answer.
- **Why**: A deleted disk item cannot be undone; a freed process can be started again.
- **Who**: The user decided it. Agents have no terminal, so they get the list and must ask their user.
- **When**: 2026-12-31, accepted. Replaces the first version, which deleted safe disk items at once.
- **Where**: `src/engine/free.rs` (`Person`, `AtTerminal`, `ask_and_delete`, `list_only`), `src/engine/tree_ui.rs` (`select_tree`), `src/wiring/container.rs` (`RuntimeServices`).
- **How**: `clean.lock` is taken after the yes, so an open screen blocks nobody, and each item is checked again before its delete. With no terminal on `stdout`, and with `--dry-run`, the items are listed as `needs a yes` and saved as the plan, so that `dev agent clean <id>` works after the user agrees. A screen that breaks counts as a no with exit 1.
- **How much**: An answer of no, or no terminal, is exit 0 with `disk_kept` or `disk_to_confirm`. `dev agent clean` and `dev free-disk-space --yes` still delete without a question. An agent that runs inside a real terminal sees the screen too.

### One short table with the largest items first

- **What**: The rows of both halves share one table, `from,id,size,what,result`, cut at 20 rows; the rest is one count with its size. Rows that failed, were refused or carry a resume command are never cut.
- **Why**: A home folder can hold thousands of small temp items, and a list of all of them costs more tokens than the answer is worth; a hidden resume command would lose a session.
- **Who**: Agents that read the output.
- **When**: 2026-12-31, accepted.
- **Where**: `src/engine/free.rs` (`report`, `cut`), `src/engine/size_fmt.rs` (`Tally`).
- **How**: `cut` sorts by must-show, then done, then size. All freed rows are in the two deletion logs, whose paths are printed.
- **How much**: 50 items print less than 2,400 B, checked in `tests/wire_contract.rs`.

### Exit 1 when a half could not run

- **What**: A half that cannot start, for example because another clean holds its lock, puts `memory_error` or `disk_error` in the answer with exit 1, and the other half still finishes and reports.
- **Why**: Exit 0 would tell an agent that the disk was cleaned when it was not; stopping the healthy half would free nothing.
- **Who**: Agents that branch on the exit code.
- **When**: 2026-12-31, accepted.
- **Where**: `src/engine/free.rs` (`report`), `src/engine/output.rs` (`Failure`).
- **How**: Each half returns a `Result`; `report` takes both.
- **How much**: Exit 0 also when there was nothing to free.

## Facts of the code with no recorded reason

- None recorded.
