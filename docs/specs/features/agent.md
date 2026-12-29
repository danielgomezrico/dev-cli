# Agent features

## Agent status, ranked cleanup plan, and re-verified clean

- **Id**: `agent.clean`
- **What**: Report TOON disk pressure, rank cleanup candidates with stable 8-letter IDs and live activity/worktree blocks, and clean chosen IDs or `--safe` items with pre-delete process re-checks.
- **State**: ready
- **Where**: `src/commands/agent/mod.rs`, `src/commands/agent/plan.rs`, `src/commands/agent/clean.rs`, `src/engine/agent_clean.rs`, `src/engine/agent_service.rs`, `src/engine/classify.rs`, `src/engine/plan_cache.rs`, `src/engine/activity.rs`, `src/engine/worktree_inspect.rs`, `src/engine/worktree_rules.rs`, `src/engine/sessions.rs`, `src/engine/output.rs`, `src/wrappers/toon.rs`, `src/wrappers/cli.rs`
- **Tests**: `src/engine/agent_clean.rs` "in_use_or_blind_at_clean_time_is_refused"
- **Spec**: [AI agent interface](../agent.md#ai-agent-interface)

## Agent session hooks and generated skill guide

- **Id**: `agent.hooks`
- **What**: Emit single-line disk context on `SessionStart`, emit JSON guidance on `ENOSPC` tool failures, and generate `skills/dev/SKILL.md` from a single source of truth.
- **State**: ready
- **Where**: `src/commands/agent/hook.rs`, `src/engine/guide.rs`
- **Tests**: `src/commands/agent/hook.rs` "post_tool_use_needs_stderr_and_low_disk"
- **Spec**: [Gate PostToolUse ENOSPC hook alerts on stderr and actual low disk](../agent.md#gate-posttooluse-enospc-hook-alerts-on-stderr-and-actual-low-disk)
