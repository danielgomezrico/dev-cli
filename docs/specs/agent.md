# AI agent interface

`dev agent` provides non-interactive disk status, ranked cleanup planning (`safe`, `global`, `blocked`), re-verified deletion by stable 8-letter ID or `--safe`, generated skill documentation, and session/ENOSPC hooks.

## Decisions

### Hash candidate category and canonical target into 8-letter alphabetic IDs

- **What**: Candidate plan IDs are 8 lowercase ASCII letters (`a..z` minus `i,l,o,u`) derived via FNV-1a over `category|target`, stripping mutable flags like `--force` on worktree actions and ignoring human display labels.
- **Why**: Numeric-looking hashes force TOON encoders and LLM parsers to quote IDs inconsistently as numbers vs strings, and including display labels or status-dependent `--force` flags caused IDs to change between `plan` and `clean`.
- **Who**: `dev agent plan` (`SavedPlan` in `plan.json`) and `dev agent clean <id>...`.
- **When**: 2026-12-19, recorded.
- **Where**: `src/engine/classify.rs` (`id_of`, `classify`, `global_allowed`, `rank`), `src/engine/plan_cache.rs` (`save`, `load`).
- **How**: `id_of` hashes `category.slug()` + `target_key(&c.target)` over the 22-letter `ID_ALPHABET`; `plan::build` rejects any hash collision explicitly.
- **How much**: 8 chars per ID (`22^8` = 54.8 billion combinations); saved plan expires after `plan.ttl_min` (30 min).

### Re-read live processes while cleaning and drop only one worktree admin dir

- **What**: Under `clean.lock`, `dev agent clean` reads the live processes again before an item when the last read is 2 seconds old, treats missing targets as exit-0 no-ops, refuses `global` caches unless disk is `Critical` (or `--global` is passed) with zero builds running, exempts a `verify_linked`-proven linked worktree path (never its main repository root) from `SafetyCtx.project_roots`, and removes a worktree by trashing its checkout, deleting only its own `<common-git-dir>/worktrees/<name>` directory, and verifying its branch ref survived.
- **Why**: A developer or sibling agent can start a build or touch a worktree while earlier items are being deleted; `app_detector` intentionally enters `.worktrees/` folders and records each linked worktree checkout as a nested project root; one `lsof` takes about half a second, so a read before each of 3,397 small temp items took longer than an agent waits; and running a repo-wide `git worktree prune` could wipe metadata for another worktree on a temporarily unmounted volume.
- **Who**: `dev agent clean`.
- **When**: 2026-12-29, accepted.
- **Where**: `src/engine/disk_clean.rs` (`clean`, `build_plan`), `src/engine/activity.rs` (`refresh_procs_after`, `FRESH`), `src/engine/agent_clean.rs` (`recheck`, `remove_worktree`), `src/commands/agent/clean.rs` (`run`), `src/commands/agent/plan.rs` (`run`).
- **How**: `recheck` validates `verify_linked`, re-runs `worktree::inspect`, `classify`, `global_allowed`, and `assert_deletable` (filtering only the verified linked worktree path from `project_roots` while keeping `action_root(c)` and all `scan_roots` protected); `remove_worktree` checks `git show-ref --verify` before and after deletion.
- **How much**: At most 1 `lsof` every 2 seconds, so a process that starts inside an item in that time is missed; 0 data loss if target vanished concurrently.

### Gate PostToolUse ENOSPC hook alerts on stderr and actual low disk

- **What**: `dev agent hook enospc` triggers on `PostToolUseFailure` whenever `error` matches disk-full text, but on successful `PostToolUse` (exit 0) it inspects only `tool_response.stderr` (ignoring `stdout`) and fires only when a watched volume is actually `Warn` or `Critical`.
- **Why**: Searching source code (`rg ENOSPC src/` or `cat` of error handlers) prints `"No space left on device"` on `stdout` with exit 0; firing the hook on `stdout` or when disks have plenty of space injects false disk-cleanup prompts into agent context.
- **Who**: Claude Code `PostToolUse` and `PostToolUseFailure` Bash hooks.
- **When**: 2026-12-19, recorded.
- **Where**: `src/commands/agent/hook.rs` (`enospc_response_with`, `session_line`), `src/engine/guide.rs` (`skill_md`, `instructions`).
- **How**: `enospc_response_with` branches on `hook_event_name` and calls the injected `low_disk` predicate before returning `hookSpecificOutput.additionalContext` JSON; `guide.rs` generates both hook hints and `skills/dev/SKILL.md` from one source checked in CI.
- **How much**: 1 plain line on `SessionStart`; 0 bytes printed on unrelated tool calls.
