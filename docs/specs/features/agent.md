# Agent features

## Agent status, ranked cleanup plan, and re-verified clean

- **Id**: `agent.clean`
- **What**: Report TOON disk pressure, rank cleanup candidates with stable 8-letter IDs and live activity/worktree blocks, and clean chosen IDs or `--safe` items with pre-delete process re-checks.
- **State**: ready
- **Where**: `src/commands/agent/mod.rs`, `src/commands/agent/plan.rs`, `src/commands/agent/clean.rs`, `src/engine/disk_clean.rs`, `src/engine/agent_clean.rs`, `src/engine/agent_service.rs`, `src/engine/classify.rs`, `src/engine/plan_cache.rs`, `src/engine/activity.rs`, `src/engine/worktree_inspect.rs`, `src/engine/worktree_rules.rs`, `src/engine/sessions.rs`, `src/engine/closed_sessions.rs`, `src/engine/output.rs`, `src/wrappers/toon.rs`, `src/wrappers/cli.rs`, `tests/e2e_cli.rs`, `tests/support/cli_robot.rs`, `tests/support/cli_fakes.rs`
- **Tests**: `tests/e2e_cli.rs` "agent_plan_and_clean_removes_safe_artifacts_and_linked_worktree_in_both_modes"
- **Spec**: [AI agent interface](../agent.md#ai-agent-interface)

## Agent session hooks and generated skill guide

- **Id**: `agent.hooks`
- **What**: Emit single-line disk context on `SessionStart`, with the memory left when macOS or Linux is short of it, emit JSON guidance on `ENOSPC` tool failures, and generate `skills/dev/SKILL.md` from a single source of truth.
- **State**: ready
- **Where**: `src/commands/agent/hook.rs`, `src/engine/guide.rs`, `tests/wire_contract.rs`, `tests/support/wire_robot.rs`
- **Tests**: `tests/wire_contract.rs` "claude_hooks_emit_single_line_minified_json_or_silence_within_budget"
- **Spec**: [Gate PostToolUse ENOSPC hook alerts on stderr and actual low disk](../agent.md#gate-posttooluse-enospc-hook-alerts-on-stderr-and-actual-low-disk)
