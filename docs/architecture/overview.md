# Architecture overview

`dev` is a single-binary Rust CLI that scans, selects, and safely deletes developer disk artifacts, caches, stale git worktrees, and emulators for both humans (interactive TUI) and AI coding agents (deterministic TOON stdout and session hooks).

## Layer architecture

- `wiring` (`src/main.rs`, `src/lib.rs`, `src/wiring/*`, `tests/*`): entry points, dependency injection container wiring, and integration tests (`may_use: ["*"]`).
- `logger` (`src/logger.rs`): bare-name logger `d`, `w`, `e` with secret scrubbing and pluggable sink (`seen_by_all: true`, `may_use: []`).
- `commands` (`src/commands/<module>/*`): isolated CLI subcommand controllers (`free`, `ui`, `free-disk-space`, `free-ram-space`, `agent`, `config`, `install`), forbidden from importing sibling command modules (`may_use: ["engine"]`).
- `engine` (`src/engine/*`): domain models, pure safety/selection/classification rules, typed router, and scan/clean/config/install orchestration services (`may_use: ["wrappers"]`).
- `wrappers` (`src/wrappers/*`): coarse domain-shaped wrappers over every third-party crate and OS/storage/process/terminal interface, exposing only our own types (`may_use: []`).

## Decisions

### Three adjacent layers commands engine and wrappers

- **What**: Production code is partitioned into `commands -> engine -> wrappers`, plus `wiring` (`may_use: ["*"]`) and `logger` (`seen_by_all: true`).
- **Why**: Comparing candidate layer tables on the 56-file / 98-edge GitNexus graph showed 4-tier `commands -> services -> domain -> wrappers` produced 50 violations (34 artificial DTO/tunnel crossings), whereas 3-tier `commands -> engine -> wrappers` with per-command module isolation produced 14 actionable violations and eliminated sibling command coupling.
- **Who**: Every Rust module under `src/` and `tests/`, checked by `tools/ai/layers.json`.
- **When**: 2026-12-29, accepted.
- **Where**: `tools/ai/layers.json`, `Cargo.toml`, `src/lib.rs`, `src/main.rs`, `src/wiring/*`, `src/wrappers/*`, `src/engine/*`, `src/commands/*`.
- **How**: `tools/ai/check_arch.py` and `archunit` read `tools/ai/layers.json`, rejecting unassigned files, layer skipping, upward imports, sibling `commands/*` imports, and cycles; `dependency-injector` 2.2.0 wires services in `src/wiring/container.rs` via `src/wrappers/di.rs`.
- **How much**: 5 layer entries; 0 allowed crossings or cycles; 1-line child scope overrides in tests.

### Emit TOON for agent CLI reads and minified JSON for host hooks

- **What**: Agent-facing CLI commands (`dev`, `dev free`, `dev agent status`, `dev agent plan`, `dev agent clean`, `dev config`, `dev install`) emit TOON on stdout, while Claude Code `PostToolUse`/`PostToolUseFailure` hooks emit single-line minified JSON and diagnostic logs go strictly to stderr.
- **Why**: Measuring a real 50-row `dev agent plan` payload showed TOON uses 5,041 B (~1,260 tokens) versus 6,508 B for minified JSON (-22.5%) and 8,723 B for pretty JSON (-42.2%), while Claude Code's hook host requires strict JSON schema objects on stdout and any stray stdout log line corrupts agent parsing.
- **Who**: AI coding agents reading `dev` stdout and Claude Code hook runners invoking `dev agent hook enospc`.
- **When**: 2026-12-19, recorded.
- **Where**: `src/engine/output.rs` (`Doc`), `src/wrappers/toon.rs` (`encode`), `src/commands/agent/hook.rs` (`enospc_response_with`), `src/wrappers/cli.rs` (`render_parse_error`).
- **How**: `Doc::render` encodes structured fields and uniform row tables through `toon::encode`, `enospc_response_with` serializes compact single-line JSON, and `logger` writes only to stderr or a test sink.
- **How much**: Saves 22.5% to 42.2% stdout tokens on tabular plans; exit codes stay 0 (done/no-op), 1 (error), 2 (usage).

### Answer bare version flags before building the CLI command graph

- **What**: Bare `-v`, `-V`, and `--version` exit immediately after printing `VERSION` before constructing the CLI parser, while `-v` under `dev free-disk-space` prints a targeted rename hint pointing to `--verbose`.
- **Why**: Agents probing binary availability call `dev --version` on cold startups, and an earlier CLI version used `-v` for verbose cleanup output; fast-pathing bare version flags avoids command-graph allocation while `RENAMED` prevents wasted retry turns on `dev free-disk-space -v`.
- **Who**: Callers invoking `dev -v`, `dev -V`, `dev --version`, or `dev free-disk-space -v`.
- **When**: 2026-12-19, recorded.
- **Where**: `src/wrappers/env.rs` (`VERSION`), `src/wrappers/cli.rs` (`RENAMED`, `parse_argv`).
- **How**: `main` checks `argv.len() == 2` for `-v | -V | --version` first, and `cli_error::render` matches `(subcommand_path, flag)` against `RENAMED`.
- **How much**: 1 table entry in `RENAMED`; 0 ms parser overhead on version probes.

### Bound subprocess probes with background pipe drain threads

- **What**: Timed subprocess probes close stdin, drain stdout and stderr on dedicated reader threads, poll with exponential backoff up to 50 ms, and kill the child when `timeout` elapses.
- **Why**: Sequential `read_to_end` deadlocks once a child writes more than the OS pipe buffer (~64 KiB), prompts on stdin hang unattended scans indefinitely, and hung grandchildren holding inherited pipe descriptors can block reader join even after the direct child exits.
- **Who**: Every external probe (`git`, `docker`, `xcrun`, `go`, `lsof`, `ps`, `pgrep`) executed through `Runner::run_timeout` and `Timed`.
- **When**: 2026-11-10, recorded.
- **Where**: `src/wrappers/process.rs` (`Runner`, `Timed`, `ProcessRunner`).
- **How**: `ProcessRunner::run_timeout` sets `Stdio::null()` for stdin, spawns `drain` threads sending over `mpsc::channel`, kills the child at `deadline`, and bounds output collection with `recv_timeout`.
- **How much**: 10 s `SCAN_TIMEOUT` ceiling per scanner command; tested with 300 KB stdout payloads without deadlock.

## Facts of the code with no recorded reason

- None recorded; historical invariants from comments and git history are captured in area specs.
