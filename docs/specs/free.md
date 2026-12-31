# Free memory and disk in one run

`dev free` frees every safe memory item and every safe disk item at the same time, asks nothing, and prints one TOON answer. `dev ui` is the same work for a person: one full-screen app to look, choose and free.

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

### One screen for people under its own command

- **What**: `dev ui` opens one full-screen app with the tabs Disk, Memory and Startup & MCP; bare `dev` still prints the status, and `dev free-disk-space` keeps its own screen.
- **Why**: Agents read the output of bare `dev`, and some of them run inside a terminal, so a screen there would block them.
- **Who**: People at a terminal; agents that start `dev`.
- **When**: 2026-12-31, accepted.
- **Where**: `src/commands/ui/mod.rs` (`run`), `src/engine/ui/shell.rs` (`Shell`), `src/engine/ui/tab.rs` (`Tab`), `src/wrappers/cli.rs` (`RawCommands`).
- **How**: Each tab is one `Pick` that scans, shows and applies through the `Backend` trait on a worker thread. A tab scans when it is first opened.
- **How much**: With no terminal it exits 2 and names the commands that need none.

### The screen frees only what was shown and confirmed

- **What**: Nothing is freed or switched before a yes in a dialog. `safe` starts checked, `ask` starts unchecked, `blocked` is shown but cannot be checked. A system startup item only shows its `sudo` command.
- **Why**: The list on the screen can be minutes old; a process may have started work since then, and a folder may be in use again.
- **Who**: People who free from the screen, and their running work.
- **When**: 2026-12-31, accepted.
- **Where**: `src/engine/ui/checklist.rs` (`Checklist`), `src/engine/ui/memory_pick.rs` (`MemoryPick`), `src/engine/ui/switch_pick.rs` (`SwitchPick`), `src/engine/ui/picks.rs` (`DiskPick`), `src/engine/ui/live.rs` (`LiveBackend`).
- **How**: The Memory tab sends ids to the clean of `dev free-ram-space`, which scans again under `ram.lock`. The Disk tab uses the deletion of `dev free-disk-space` under `clean.lock`, and scans again instead of deleting when its list is too old.
- **How much**: A disk list is too old after 10 minutes. Property tests press random keys and check that no blocked item is freed.

### Leaving waits for work that has started

- **What**: `q` during a scan leaves at once; `q` while items are freed shows that work is running and leaves when it is done.
- **Why**: Ending the process in the middle of a delete would leave half of the choice done, with no report of which half.
- **Who**: People who press `q` early.
- **When**: 2026-12-31, accepted.
- **Where**: `src/engine/ui/shell.rs` (`Shell`), `src/engine/ui/work.rs` (`Job`), `src/wrappers/parallel.rs` (`spawn`).
- **How**: `Shell` keeps the page `Leaving` until no tab applies. A worker that panics closes its channel, and the screen ends with exit 1 and the name of the tab.
- **How much**: As long as the running deletion. After the screen closes, the terminal shows what was freed and what was kept.

### Log lines wait until the screen is closed

- **What**: While the screen is open, log lines are kept in memory; they go to `stderr` when it closes.
- **Why**: A line on `stderr` in the middle of a frame moves the whole screen, and it stays broken until the next full draw.
- **Who**: People who look at the screen; the scanners, which log from worker threads.
- **When**: 2026-12-31, accepted.
- **Where**: `src/engine/ui/live.rs` (`open`, `HeldLogs`).
- **How**: `open` sets `HeldLogs` as the log sink and puts the console sink back afterwards. Only the main thread prints the report, so the run log records it.
- **How much**: Lines are lost when the process is killed from outside.

## Facts of the code with no recorded reason

- None recorded.
