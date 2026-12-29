# Agent hook and instruction installer

`dev install` sets up or removes idempotent `SessionStart` / `PostToolUse` hooks, OpenCode session plugins, and marked `<!-- dev:begin v1 -->` instruction blocks across Claude Code, Codex, OpenCode, Gemini CLI, Cursor, Aider, and GitHub Copilot.

## Decisions

### Resolve dotfile symlinks before atomic replace and clean empty dev-only files on uninstall

- **What**: `dev install` canonicalizes target config paths before atomic `.dev-tmp` replacement, repairs stale binary paths in existing `dev agent hook` entries without touching foreign hooks, and deletes `AGENTS.md`, `hooks.json`, `plugins/dev.js`, or fresh `.codex/config.toml` on `--uninstall` only when nothing outside `dev`'s own managed content remains.
- **Why**: Developers commonly manage `~/.claude/CLAUDE.md` and `~/.claude/settings.json` as symlinks into a git dotfiles repository—where renaming a temp file over the symlink path would destroy the symlink—and uninstalling should leave zero orphan files behind without ever deleting user-authored settings.
- **Who**: `dev install` and `dev install --uninstall`.
- **When**: 2026-12-19, recorded.
- **Where**: `src/commands/install/mod.rs` (`run`, `plan_agent`, `hook_exe`), `src/engine/install_edit.rs` (`upsert_block`, `remove_block`, `ensure_hook`, `remove_hooks`, `opencode_plugin`), `src/wrappers/prompt.rs` (`multi_select`, `confirm`).
- **How**: `apply` resolves `std::fs::canonicalize(&c.file)` first, writes sibling `.dev-tmp`, and renames onto the resolved target; `edit::is_ours` matches only executables named `dev` followed by ` agent hook <kind>`.
- **How much**: Supports 7 coding agents; 0 file mutations when already current or in `--dry-run`.
