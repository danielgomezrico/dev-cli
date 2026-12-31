# Free memory and disk in one run

`dev free` frees every safe memory item and every safe disk item at the same time, asks nothing, and prints one TOON answer.

## Decisions

### Free memory and disk at the same time and only what is safe

- **What**: `dev free` runs the memory clean and the disk clean in parallel, each with its own rules for `safe`; it has no flag for `ask` items or shared caches and only names them with the command that lists them.
- **Why**: An agent that is short of space needs one call with no choices; a call that also took apps or shared caches would need a yes, and then it could not run alone.
- **Who**: Agents, and people who want space now.
- **When**: 2026-12-31, accepted.
- **Where**: `src/engine/free.rs` (`free`), `src/commands/free/mod.rs` (`run`), `src/wrappers/parallel.rs` (`both`), `src/engine/ram/service.rs` (`clean`), `src/engine/disk_clean.rs` (`clean`).
- **How**: Both cleaners return results and print nothing. Paths and config are checked before either starts, so a typing error frees nothing. The memory clean takes `ram.lock` and the disk clean `clean.lock`, so they never wait for each other. A session that the memory half closes is written down first, and the disk half [keeps its worktree](activity.md#keep-what-a-session-that-dev-closed-needs-to-resume).
- **How much**: As long as the slower half, the scan of the disk. The folder arguments, `--only` and `--skip` limit the disk half only.

### Free without a second flag

- **What**: `dev free` frees at once; `--dry-run` shows the same list and frees nothing. `dev free-ram-space` and `dev agent plan` still only list.
- **Why**: The name is an order, and a run that only listed would cost each agent a second call for the thing that it asked for.
- **Who**: Whoever types `dev free`.
- **When**: 2026-12-31, accepted.
- **Where**: `src/wrappers/cli.rs` (`RawFreeArgs`), `src/engine/guide.rs` (`home_hints`, `instructions`).
- **How**: `safe` is always set for both halves; the help says what it never touches.
- **How much**: No undo for disk items; all of them can be built or downloaded again.

### One short table with the largest items first

- **What**: The rows of both halves share one table, `from,id,size,what,result`, cut at 20 rows; the rest is one count with its size. Rows that failed, were refused or carry a resume command are never cut.
- **Why**: A home folder can hold thousands of small temp items, and a list of all of them costs more tokens than the answer is worth; a hidden resume command would lose a session.
- **Who**: Agents that read the output.
- **When**: 2026-12-31, accepted.
- **Where**: `src/engine/free.rs` (`report`, `cut`), `src/engine/size_fmt.rs` (`Tally`).
- **How**: `cut` sorts by must-show, then done, then size. All rows are in the two deletion logs, whose paths are printed.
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
