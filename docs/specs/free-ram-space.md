# Memory cleanup

`dev free-ram-space` lists the memory held by processes that nobody uses, and frees it: leftovers of agent tasks, idle agent sessions, daemons, loaded models, apps, startup items and MCP servers.

## Decisions

### Free without asking only what is proven unused

- **What**: An item is `safe` only with positive proof: a leftover needs a runtime, `mcp` or agent-shell name, parent pid 1, no launchd job, `ram.orphan_min` of age, no CPU use between two samples, no listening port and no open connection; a session needs `idle` from its own record and from Herdr for `ram.idle_hours` with no child except MCP servers and helpers. A leftover that fails the last three tests, an app, a login service or a simulator is `ask`. Anything unknown is `ask` or `blocked`.
- **Why**: The older `kill-all` script killed by name, so it also ended the MCP servers of sessions that were working.
- **Who**: Agents that run `dev free-ram-space clean --safe` with no person watching.
- **When**: 2026-12-31, recorded.
- **Where**: `src/engine/ram/orphans.rs`, `src/engine/ram/sessions.rs`, `src/engine/ram/apps.rs`, `src/engine/ram/names.rs`.
- **How**: `Facts::gather` reads processes, launchd, `~/.claude/sessions`, `herdr-core`, the llama.cpp router and `lsof`; each rule turns those facts into items; nothing in a rule touches the system.
- **How much**: Defaults: 4 hours idle, 60 minutes for a leftover. A protected session never becomes safe by age alone.

### One guard after every rule protects the caller, other users and agents

- **What**: After a rule makes an item, `rules::classify` blocks it when its processes include the caller or its parents, a process of another user, or a protected program (agents, Herdr, terminals, emulators, `adb`, `lightpanda`, `ram.protect`). An item that overlaps an earlier one is blocked too.
- **Why**: A property test found a build daemon above the caller that its own rule called safe; a check in each rule is forgotten in the next rule.
- **Who**: Every item kind, also the ones added later.
- **When**: 2026-12-31, recorded.
- **Where**: `src/engine/ram/rules.rs` (`guarded`, `without`).
- **How**: The property `nothing_protected_is_ever_offered` builds random process trees and asserts it for all kinds.
- **How much**: 256 random trees for each test run.

### A process is its pid and its start time

- **What**: Item ids hash the kind, name, pid and start time of the root; `clean` scans again under `ram.lock` and compares the start time before each signal. No plan is saved.
- **Why**: macOS reuses pids, so a saved pid can be another program a minute later; a session that was idle in the list can be working when the user says yes.
- **Who**: Agents that list, ask the user and clean later, or that run at the same time.
- **When**: 2026-12-31, recorded.
- **Where**: `src/engine/ram/item.rs`, `src/engine/ram/clean.rs`.
- **How**: TERM to the whole tree, children first, up to 3 seconds of wait, then KILL for what is left. An id that is gone is a no-op with exit 0.
- **How much**: Listing takes no lock; only `clean` and `mcp` switches wait for each other.

### Read processes with system calls and count the footprint

- **What**: `SystemProcTable` uses `proc_pidinfo`, `proc_pid_rusage` and `KERN_PROCARGS2` on macOS and `/proc` on Linux, and reports the physical footprint (Pss plus swap on Linux). Arguments stop at 4 KB and the environment after them is never read.
- **Why**: `ps` reports resident memory, which showed a swapped-out 25 GB model as 7 MB, and `top` needed more than a second.
- **Who**: The list, that an agent runs when memory is already low.
- **When**: 2026-12-31, recorded.
- **Where**: `src/wrappers/proc_table.rs`, `src/wrappers/proc_types.rs`, `src/wrappers/proc_table_macos.rs`, `src/wrappers/proc_table_linux.rs`, `src/wrappers/sys.rs`.
- **How**: One argument buffer is reused for all processes; `launchctl` and the llama router run next to the Herdr calls, `lsof` next to the pause between CPU samples.
- **How much**: Budget: 300 ms and 15 MB with about 900 processes.

### Apps are asked to quit and never forced

- **What**: An app gets a normal quit event and no signal. A login service is stopped with `launchctl bootout` and the row prints the command that starts it again. A model is unloaded through its router.
- **Why**: A forced app loses unsaved work, and launchd starts a killed service again at once.
- **Who**: Users who agree to an `ask` item.
- **When**: 2026-12-31, recorded.
- **Where**: `src/engine/ram/clean.rs`.
- **How**: `may_be_killed` lists the actions that may end in KILL; an app that is still open after 8 seconds is reported as kept.
- **How much**: macOS only; Linux lists leftovers, sessions and MCP servers.

### Switch MCP servers with the own switch of each tool, else keep the entry in a private file

- **What**: Codex and opencode get `enabled = false`. Claude and Gemini have no global switch, so the entry moves to `mcp-off.json` next to the config of `dev`, with mode 0600, and moves back on `enable`. Claude is changed only through `claude mcp`, with the entry on stdin. An entry with environment values or headers is not copied into a project file.
- **Why**: Running sessions write `~/.claude.json` all the time, so a direct edit can be lost; entries hold tokens, which must not show in `ps` or in a repository.
- **Who**: People with many sessions, where each global server runs once for each session.
- **When**: 2026-12-31, recorded.
- **Where**: `src/engine/ram/mcp/switch.rs`, `src/engine/ram/mcp/config.rs`, `src/wrappers/process.rs` (`run_input`), `src/wrappers/fs.rs` (`replace_contents`), `src/wrappers/toml.rs` (`set_bool_in`).
- **How**: The entry is stored before it is removed and dropped from the store when the removal fails. A config that does not parse is never written.
- **How much**: Open sessions keep a server until they restart. Never part of `--safe`. Claude Code refuses an entry on stdin inside a session, so that its user sees each new server; `dev` does not go around that, keeps the entry and asks for a terminal outside.

### Memory history comes from the reports that macOS already writes

- **What**: `history` sums the `JetsamEvent` reports by program name; `dev` runs no sampler.
- **Why**: A background sampler would hold memory all day to explain why memory is low.
- **Who**: People who decide what to protect or to switch off.
- **When**: 2026-12-31, recorded.
- **Where**: `src/engine/ram/history.rs`.
- **How**: Each report is read alone and released before the next one.
- **How much**: Names and memory only at the moments of low memory; no idle time.

### Command-line definitions and their conversion are two files

- **What**: `cli.rs` holds the `clap` definitions and the parse errors; `cli_convert.rs` turns them into our own request types and imports no crate.
- **Why**: One file passed the size limit, and a second file with `clap` would break the rule of one wrapper for each crate.
- **Who**: Whoever adds a command.
- **When**: 2026-12-31, recorded.
- **Where**: `src/wrappers/cli.rs`, `src/wrappers/cli_convert.rs`, `src/wrappers/cli_types.rs`.
- **How**: `From` implementations, so `cli.rs` calls `into()` and names no function of the other file.
- **How much**: No change for users.

## Facts of the code with no recorded reason

- None recorded.
