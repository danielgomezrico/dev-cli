# Ongoing-work and worktree activity protection

`activity` captures a point-in-time snapshot of live processes (`lsof` and `ps`), live Claude Code and Codex sessions, recent agent transcripts, and git worktree metadata so `dev agent` never deletes artifacts or worktrees with active or unpushed work.

## Decisions

### Fail closed when process inspection or recent-write budget is exceeded

- **What**: `snapshot_procs` requires `dev`'s own PID to appear in `lsof -Fpcfn` output (otherwise setting `Activity.blind` so every path is treated as in use), and `recently_written` blocks deletion once it stats more than `WRITE_SCAN_BUDGET` (50,000) entries.
- **Why**: A missing, permission-restricted, or timed-out `lsof` returning empty output would otherwise make active working directories appear idle, and an unbounded mtime walk on huge trees either stalls the CLI or misses fresh files if truncated optimistically.
- **Who**: `Activity::capture`, `Activity::refresh_procs`, `Activity::in_use`, and `Activity::any_build`.
- **When**: 2026-12-19, recorded.
- **Where**: `src/engine/activity.rs` (`Activity`, `snapshot_procs`, `recently_written`).
- **How**: `snapshot_procs` runs `lsof -n -P -w +c 0 -Fpcfn` with a 15 s timeout and checks `procs.iter().any(|p| p.pid == self_pid)`; `recently_written` checks 2 directory levels against `RECENT_WRITE` (10 min) and returns a blocking reason when `budget == 0`.
- **How much**: 15 s `lsof` timeout, 5 s `ps` timeout, 50,000 stat budget, 10 min recency window.

### Exclude long-lived LSP and MCP daemons from build-tool blocking

- **What**: Interpreter and SDK processes (`dart`, `flutter`, `node`, `bun`, `deno`, `python`, `java`, `rust-analyzer`) whose `ps` command line matches known language-server, MCP-server, or IDE daemon flags do not count as active builds, while open file handles in `lsof` and recent file writes still block.
- **Why**: Editors keep `dart language-server`, `node ... gitnexus`, `tsserver`, `pyright`, and `jdtls` alive all day with `cwd` set to the project root, which previously blocked `dev agent clean` on idle projects permanently while real builds (`dart run build_runner`, `cargo build`) still write files and carry distinct args.
- **Who**: `Activity::build_running` and `Activity::any_build`.
- **When**: 2026-12-29, recorded.
- **Where**: `src/engine/activity.rs` (`is_non_build_daemon`, `WRITERS`).
- **How**: `Activity::capture` joins `lsof` PIDs with `ps -axo pid=,ppid=,args=` command lines and filters `is_non_build_daemon(&p.comm, &p.args)` before matching `WRITERS`.
- **How much**: Covers 6 runtime families; 0 impact on `lsof` open-file or 10-minute recent-write guards.

### Keep what a session that dev closed needs to resume

- **What**: Before the memory clean ends an idle agent session, its id and folder are written to `closed-sessions.jsonl` in the cache dir; for 7 days its folder counts as in use and its transcript is no candidate.
- **Why**: The memory clean prints a resume command, and the disk clean that ran after it, or in parallel under `dev free`, saw no live session and could remove the worktree that the command needs.
- **Who**: People who resume a session that `dev` closed; `dev agent clean` and `dev free`.
- **When**: 2026-12-31, accepted.
- **Where**: `src/engine/closed_sessions.rs` (`add`, `read`), `src/engine/ram/service.rs` (`clean`), `src/engine/activity.rs` (`capture_snapshot`), `src/engine/scan/agents.rs` (`AgentsScanner`).
- **How**: The writer records before the first signal and the readers read the file after they look for live sessions, so a session is always seen as one or the other. When the record cannot be written, nothing is closed.
- **How much**: One line for each closed session, dropped after 7 days. A session that the user closes is not covered, and the interactive `dev free-disk-space` does not look at sessions.

### Inspect worktrees with no-optional-locks after reading mtimes

- **What**: Worktree inspection stats `.git/worktrees/<name>` metadata (`HEAD`, `index`, `logs/HEAD`, `commondir`, `gitdir`) before running any `git` command, passes `--no-optional-locks` to every `git` invocation, and blocks on dirty/untracked files, non-artifact ignored files (like `.env`), nested `.git` repos inside `build`/`vendor`, submodules, stashes on the branch or untraceable stashes, locked state, or detached HEAD commits on no branch/remote.
- **Why**: Plain `git status` takes optional index locks that update `.git/worktrees/<name>/index` mtime—making every inspected worktree look freshly active for the next 24 hours—and removing a worktree containing `.env`, nested git clones, submodules, or unreferenced detached commits causes permanent data loss.
- **Who**: `WorktreesScanner` and `agent::clean::recheck` / `remove_worktree`.
- **When**: 2026-12-19, recorded.
- **Where**: `src/engine/worktree_inspect.rs` (`inspect`, `verify_linked`, `recently_active`, `only_artifacts`).
- **How**: `inspect` checks `recently_active` and `<gitdir>/locked` first, runs `git --no-optional-locks status --porcelain=v1 --ignored=matching`, classifies any path segment matching `TOOL_OWNED` (including `.ktlint` and monorepo `web/dist` or `android/.gradle`) or verified repo-free `build`/`dist`/`vendor` dirs as artifacts via `holds_repo` (20,000 entry cap), checks `symbolic-ref` / `rev-list --count HEAD --not --branches --remotes`, and checks `git stash list --format=%gs`.
- **How much**: Default 24 h `worktree.active_hours` guard; 20,000 entry cap on nested-repo walk.

### Use agent session files and transcripts only to block deletions

- **What**: Undocumented `~/.claude/sessions/<pid>.json`, `~/.claude/projects/*/*.jsonl`, and `~/.codex/sessions/**/*.jsonl` files are read best-effort (`RECENT` = 2 h, 1 MiB tail, 20,000 file walk cap) strictly to block active working directories, worktrees, and live session transcripts—never to authorize a delete—and missing `startedAt` or `sessionId` fails closed to `UNIX_EPOCH`.
- **Why**: Agent session schemas change without notice; trusting a missing or malformed field as proof of inactivity could delete an active session's transcript or worktree.
- **Who**: `Activity::capture` and `AgentsScanner`.
- **When**: 2026-12-19, recorded.
- **Where**: `src/engine/sessions.rs` (`live`, `claude_live`, `recent_transcripts`).
- **How**: `claude_live` checks `pid_alive(pid)` and defaults unreadable `startedAt` to `UNIX_EPOCH` and missing `sessionId` to `unnamed_live = true`.
- **How much**: 2 h transcript recency window; 1 MiB tail read per transcript; 20,000 file walk cap.
