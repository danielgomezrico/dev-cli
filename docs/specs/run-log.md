# Log of the free-* runs

Every run of `dev free`, `dev ui`, `dev free-disk-space` and `dev free-ram-space` leaves its command, version, exit code, time and output in `~/.cache/dev/free-runs.log`, so that the scanners and the memory rules can be improved from what really happened.

## Decisions

### Keep the output of every free run

- **What**: One JSON object for each run, with `ts`, `version`, `args`, `cwd`, `exit`, `elapsed_ms` and `output`; dry runs, usage errors, warnings and refusals are included, `--log`, `--help` and `dev agent` are not.
- **Why**: The deletion logs hold only what was deleted, so an item that was offered and left, blocked for a wrong reason or refused left no trace to learn from.
- **Who**: The user and agents that review the past runs to improve `dev`.
- **When**: 2026-12-31, accepted.
- **Where**: `src/engine/run_log.rs` (`recorded`), `src/wiring/container.rs` (`recorded_if`), `src/wrappers/stdio.rs` (`with_transcript`, `ConsoleLogSink`), `src/main.rs`, `src/logger.rs` (`scrub_layout`), `src/wrappers/style.rs` (`strip_ansi`).
- **How**: The stdio wrapper copies each printed text of the main thread into a transcript; `ConsoleLogSink` sends logger lines the same way. Colors are removed and secrets redacted before the line is written. A log that cannot be written gives a warning and never changes the exit code.
- **How much**: 10 MB, then one older file `free-runs.log.1`. Local only. A run that is killed leaves no line, and the lines of `--verbose` come from worker threads and stay out; the deletion log has both. A run of `dev ui` holds its closing report, not the lists that were on the screen.

### Record the tree that the screen showed

- **What**: After the full-screen selection, and with `--yes`, the tree with its marks goes into the log and not to the terminal.
- **Why**: The full-screen view leaves nothing in the output, and what the user unchecked is the best hint that a default is wrong.
- **Who**: Whoever tunes the default selection of `dev free-disk-space`.
- **When**: 2026-12-31, accepted.
- **Where**: `src/engine/free_disk_space_service.rs` (`confirm_selection`), `src/wrappers/stdio.rs` (`transcribe`).
- **How**: `confirm_selection` renders the tree as in a dry run and passes it to `transcribe`, also when the user aborts.
- **How much**: One line of text for each item, cut at the width of the terminal.

### Read the runs with make logs_runs

- **What**: `make logs_runs` prints the last runs, five by default, `LAST=20` for more; `dev` gets no new flag.
- **Why**: The reader is somebody who improves `dev` inside this repository, and each flag is paid by every agent that reads the help.
- **Who**: Contributors and agents in this repository.
- **When**: 2026-12-31, accepted.
- **Where**: `Makefile`, `tools/scripts/logs_runs.sh`.
- **How**: The script reads the older file and then the current one with `python3`, as the other tools of the repository do.
- **How much**: No change for users.

## Facts of the code with no recorded reason

- None recorded.
