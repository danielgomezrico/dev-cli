# Disk cleanup features

## Interactive and non-interactive disk cleanup

- **Id**: `free-disk-space.command`
- **What**: Scan every category in parallel, preview or select items in a full-screen tree, delete in parallel with atomic trash journaling, and inspect the deletion log.
- **State**: ready
- **Where**: `src/main.rs`, `src/lib.rs`, `src/wiring/*`, `src/wrappers/*`, `src/commands/free_disk_space/mod.rs`, `src/engine/free_disk_space_service.rs`, `src/engine/router.rs`, `src/engine/candidate.rs`, `src/engine/tree.rs`, `src/engine/preview.rs`, `src/engine/text_ui.rs`, `src/engine/report.rs`, `src/engine/safety.rs`, `src/engine/executor.rs`, `src/engine/executor_actions.rs`, `src/engine/deletion_log.rs`, `src/engine/mothers.rs`, `src/engine/perf_tests.rs`, `src/logger.rs`, `src/engine/trash.rs`, `src/engine/fs_size.rs`, `src/engine/size_fmt.rs`, `src/engine/tree_ui.rs`, `src/engine/tree_ui_confirm.rs`, `tests/architecture.rs`, `tests/e2e_tui.rs`, `tests/support/tui_robot.rs`
- **Tests**: `tests/e2e_tui.rs` "browse_filter_toggle_confirm_and_delete_selected_artifact"
- **Spec**: [Disk cleanup engine and scanners](../free-disk-space.md#disk-cleanup-engine-and-scanners)

## Project discovery and parallel scan

- **Id**: `free-disk-space.scan`
- **What**: Detect nested Flutter, Android, iOS, Node, Rust, Go, Ruby, and Python projects, then run every scanner in parallel and size what it lists. Each scanner is one `free-disk-space.scan.<category>` entry below, where `<category>` is the name that `--only` and `--skip` take; ◆ marks what is unchecked by default because it is costly to recreate, `[held]` what also shows a warning and agents never delete.
- **State**: ready
- **Where**: `src/engine/app_detector.rs`, `src/engine/app_classify.rs`, `src/engine/models.rs`, `src/engine/scan_types.rs`, `src/engine/scan/mod.rs`
- **Tests**: `src/engine/app_detector.rs` "discover_finds_deeply_nested_projects_and_skips_symlinks_and_flutter_platforms", `src/engine/scan/mod.rs` "every_category_has_one_scanner"
- **Spec**: [Defer container scan roots to nested projects and protect Flutter platform folders](../free-disk-space.md#defer-container-scan-roots-to-nested-projects-and-protect-flutter-platform-folders)

## Build output of detected projects

- **Id**: `free-disk-space.scan.projects`
- **What**: Per detected project: Flutter `build/ .dart_tool/ ios/Pods android/build …`, Android `build/ app/build .gradle`, iOS `Pods/ build/`, Node `node_modules/ .next/ dist/ …`, Rust `target/`, Go `bin/` (only when git-ignored), Ruby `vendor/bundle .bundle` (+ Rails `tmp/cache`, `log/*.log`), Python `__pycache__ .pytest_cache .mypy_cache .ruff_cache .tox .coverage htmlcov` (+ Django `staticfiles`).
- **Default**: checked; `.venv/ venv/ env/` ◆.
- **State**: ready
- **Where**: `src/engine/scan/projects.rs`
- **Tests**: `src/engine/scan/projects.rs` "node_python_rust_and_rails_projects_list_expected_targets"
- **Spec**: [Defer container scan roots to nested projects and protect Flutter platform folders](../free-disk-space.md#defer-container-scan-roots-to-nested-projects-and-protect-flutter-platform-folders)

## Leftover files and code indexes

- **Id**: `free-disk-space.scan.extras`
- **What**: Per project: JVM heap dumps / crash logs, core dumps, `npm-debug.log*`, editor backups, `.DS_Store`, `Thumbs.db`, linter caches, `.nyc_output/`, `.playwright-mcp/`, `.aider.tags.cache.v*/`, `.claude/tmp/`, `.claude/cache/`; code index data of GitNexus (`.gitnexus/`, its `wiki/` stays), CodeGraph (`.codegraph/`), code-review-graph (`graph.db`), Graphify (`graphify-out/cache/`), CocoIndex Code (`*.db`), Codanna (`.codanna/index/`), grepai (`*.gob`), Serena (`.serena/cache/`), TokenSave (`tokensave.db`), clangd (`.cache/clangd/index/`, `.clangd/index/`) and ccls (`.ccls-cache/`), also in folders that are no detected project, never when git tracks a file in it.
- **Default**: checked; code indexes ◆.
- **State**: ready
- **Where**: `src/engine/scan/extras.rs`, `src/engine/scan/code_indexes.rs`
- **Tests**: `src/engine/scan/extras.rs` "code_indexes_are_listed_once_unchecked_and_never_from_the_tool_home"
- **Spec**: [List only the rebuildable parts of a code index and leave them unchecked](../free-disk-space.md#list-only-the-rebuildable-parts-of-a-code-index-and-leave-them-unchecked)

## Git worktrees

- **Id**: `free-disk-space.scan.worktrees`
- **What**: Linked worktrees from `git worktree list` (removed with `git worktree remove --force`) and orphaned checkouts (gitdir gone) in convention folders (`.worktree/`, `worktrees/*`, `.claude/worktrees/*`, `.agents/wt/*`); a folder holding a registered worktree is never listed.
- **Default**: checked; locked or with uncommitted changes ◆.
- **State**: ready
- **Where**: `src/engine/scan/worktrees.rs`
- **Tests**: `src/engine/scan/worktrees.rs` "scanner_handles_locked_dedup_no_git_and_main_repo_anchoring"
- **Spec**: [Bracket pgrep patterns and isolate scanner probe side effects](../free-disk-space.md#bracket-pgrep-patterns-and-isolate-scanner-probe-side-effects)

## Temp dirs

- **Id**: `free-disk-space.scan.temp`
- **What**: Entries directly under `/tmp`, `/var/tmp`, `$TMPDIR` owned by you with nothing modified within 2 levels for `--tmp-age` days (default 3), plus zombie worktree checkouts anywhere below them (not when the repo's `/Volumes/*` disk is unmounted). Sockets, FIFOs, symlinks, `com.apple.*`, lock files and live worktrees are never listed.
- **Default**: checked.
- **State**: ready
- **Where**: `src/engine/scan/temp.rs`
- **Tests**: `src/engine/scan/temp.rs` "lists_only_old_owned_plain_entries_and_respects_protected_names"
- **Spec**: [Bracket pgrep patterns and isolate scanner probe side effects](../free-disk-space.md#bracket-pgrep-patterns-and-isolate-scanner-probe-side-effects)

## Logs

- **Id**: `free-disk-space.scan.logs`
- **What**: Each folder under `~/Library/Logs`, `~/.npm/_logs`.
- **Default**: checked.
- **State**: ready
- **Where**: `src/engine/scan/logs.rs`
- **Tests**: `src/engine/scan/logs.rs` "lists_each_log_folder_and_npm_logs"
- **Spec**: [Disk cleanup engine and scanners](../free-disk-space.md#disk-cleanup-engine-and-scanners)

## AI agents and editors

- **Id**: `free-disk-space.scan.agent-data`
- **What**: **Claude Code** `~/.claude/`: session transcripts in `projects/*/` (`<id>.jsonl`, `agent-*.jsonl`, `<id>/` sidecars and orphaned `<id>/` dirs; `memory/` and other files stay; unrelated live tabs do not hide closed transcripts), `file-history`, `shell-snapshots`, `session-env`, `todos`, `tasks`, `debug`, `paste-cache`, `telemetry`, `statsig`. **Claude Desktop**: `vm_bundles` (Cowork VM image), `local-agent-mode-sessions`, `Cache.noindex`, `Cache`, `Code Cache`, `GPUCache`, `Dawn*`, `logs`, `Crashpad/completed`. **Codex**: `~/.codex/sessions` (dated and flat), `archived_sessions`, `log`, `shell_snapshots`, `tmp`, `.tmp`, `~/.cache/codex-runtimes`. **Grok** `~/.grok/`: `sessions`, `downloads`, `logs`, `tmp`. **Gemini CLI & Antigravity** `~/.gemini/`: `tmp`, `chats`, `antigravity/brain`, `conversations`, `browser_recordings`, `code_tracker`, `implicit`, `html_artifacts`, `antigravity-cli/brain`. **Continue**, **opencode**, **Ollama**. **VS Code, Cursor, Windsurf, Antigravity**: `logs`, `CachedData`, `Cache`, `Code Cache`, `GPUCache`, `Dawn*`, `CachedExtensionVSIXs`, `Crashpad/completed`, `User/workspaceStorage`. **JetBrains / IntelliJ**: full IDE `.app` and Toolbox app uninstall (`[held]`), per-version caches (superseded versions checked when idle), per-version `Application Support`/`~/.config` data (superseded versions like `2025.3`/`2026.1` unheld ◆; active version `[held]`), shared metadata, preferences and saved state (`[held]`). Settings, credentials, memory, skills and plugins of AI agents are never listed.
- **Default**: checked; transcripts, rollouts, VM bundles, runtimes, workspace storage, active/superseded IDE data and running-app caches ◆.
- **State**: ready
- **Where**: `src/engine/scan/agents.rs`, `src/engine/scan/agents_sources.rs`, `src/engine/scan/jetbrains.rs`
- **Tests**: `src/engine/scan/agents.rs` "age_cutoff_transcripts_and_live_session_protection"
- **Spec**: [Bracket pgrep patterns and isolate scanner probe side effects](../free-disk-space.md#bracket-pgrep-patterns-and-isolate-scanner-probe-side-effects)

## Apps and browsers

- **Id**: `free-disk-space.scan.apps`
- **What**: Auto-updater payloads (`~/Library/Caches/*-updater`, `*.ShipIt`, `~/.cache/*-updater`), desktop Electron caches preserving login/settings (`discord`, `Slack` `Cache`/`Code Cache`/`GPUCache`/`Crashpad`/`logs`, plus `Spotify` cache), browser caches (`BraveSoftware`, `Google`, `Firefox`, `Microsoft Edge`, `Arc`, `Chromium`), and macOS sandboxed dev-app containers (`~/Library/Containers/<bundle-id>` matching a discovered project's `PRODUCT_BUNDLE_IDENTIFIER`, `[held]`); warns when `/Library/Updates` holds system update payloads.
- **Default**: updaters and closed desktop-app caches checked; browsers and running-app caches ◆; dev-app containers `[held]` ◆.
- **State**: ready
- **Where**: `src/engine/scan/apps.rs`
- **Tests**: `src/engine/scan/apps.rs` "scans_updaters_discord_caches_browsers_and_dev_containers_preserving_auth"
- **Spec**: [Bracket pgrep patterns and isolate scanner probe side effects](../free-disk-space.md#bracket-pgrep-patterns-and-isolate-scanner-probe-side-effects)

## Xcode on macOS

- **Id**: `free-disk-space.scan.xcode`
- **What**: `DerivedData/*`, `Archives/*`, `iOS/watchOS/tvOS DeviceSupport/*`, Xcode caches, `CoreSimulator/Caches`; **simulator runtimes** from `xcrun simctl runtime list` (labelled with device count and last use, deleted with `xcrun simctl runtime delete <id>`; runtimes with a booted device and the newest runtime of each platform are never listed).
- **Default**: checked; Archives, the 2 newest DeviceSupport versions, simulator runtimes and DerivedData while Xcode/xcodebuild runs ◆.
- **State**: ready
- **Where**: `src/engine/scan/xcode.rs`
- **Tests**: `src/engine/scan/xcode.rs` "newest_versions_derived_data_device_support_and_runtimes"
- **Spec**: [Keep the newest simulator runtime of each platform](../free-disk-space.md#keep-the-newest-simulator-runtime-of-each-platform)

## Android SDK

- **Id**: `free-disk-space.scan.android`
- **What**: `~/.android/cache`, `~/.android/build-cache`, `~/.gradle/daemon`, stale `*.lock` files in AVDs (only when no emulator runs); in the SDK (`$ANDROID_HOME`, `$ANDROID_SDK_ROOT`, else the Android Studio default, only under home) every `system-images/<api>` (labelled with the AVDs using it; used ones hidden while an emulator runs) and every NDK.
- **Default**: checked (including system images no AVD uses); `~/.gradle/daemon` while a Gradle daemon runs, AVD-used system images and NDKs ◆.
- **State**: ready
- **Where**: `src/engine/scan/android_sdk.rs`
- **Tests**: `src/engine/scan/android_sdk.rs` "sdk_root_and_system_images_and_ndks"
- **Spec**: [Bracket pgrep patterns and isolate scanner probe side effects](../free-disk-space.md#bracket-pgrep-patterns-and-isolate-scanner-probe-side-effects)

## Emulators and simulators

- **Id**: `free-disk-space.scan.emulators`
- **What**: **Android emulators**: every AVD in `$ANDROID_AVD_HOME` (else `$ANDROID_EMULATOR_HOME/avd`, `$ANDROID_USER_HOME/avd`, `~/.android/avd`), labelled `name (target)`; deleting removes the `.avd` dir and its `.ini`; `.avd` dirs without an `.ini` are listed as orphaned. **iOS simulators**: every device under `~/Library/Developer/CoreSimulator/Devices`, labelled `name (runtime)` from its `device.plist`; deleted with `xcrun simctl delete <udid>` when `simctl` works (marked `unavailable` when its runtime is gone), else its directory is removed; unreadable devices are listed as orphaned. Running AVDs and booted simulators are never listed. Always sized.
- **Default**: all ◆.
- **State**: ready
- **Where**: `src/engine/scan/emulators.rs`, `src/engine/scan/plist.rs`
- **Tests**: `src/engine/scan/emulators.rs` "ios_simulators_with_and_without_simctl_and_xml_parsers"
- **Spec**: [Bracket pgrep patterns and isolate scanner probe side effects](../free-disk-space.md#bracket-pgrep-patterns-and-isolate-scanner-probe-side-effects)

## Package caches

- **Id**: `free-disk-space.scan.package-caches`
- **What**: `~/.npm`, `~/.pnpm-store`, the pnpm home store, Yarn, Bun, `pnpm store prune` for each active store, `~/.pub-cache`, full FVM / asdf / mise Flutter SDK versions (`~/fvm/versions/*`, active default `[held]`), standalone Flutter SDK `bin/cache`, Shorebird `~/.shorebird/bin/cache` + `logs`, `~/.dartServer`, `~/.cargo/registry`, `~/.cargo/git/db`, `~/.rustup/downloads` + `tmp` + `toolchains/*` (`rustup toolchain uninstall`, default `[held]`), `~/.gradle/caches/*` (old Gradle versions, superseded `transforms-*` and `build-cache-*` checked when idle), `~/.gradle/wrapper/dists/*` (older than 2 newest checked when idle), `~/.gradle/jdks`, `~/.kotlin`, `~/.m2/repository`, SwiftPM, Playwright, Puppeteer and Cypress browsers, Hugging Face and `~/.rembg` models, Firebase `~/.cache/firebase`, code search indexes (`~/.zoekt`, `~/.cache/codebase-memory-mcp`), Go build cache + `go clean -modcache`, pip, poetry, uv (`~/.cache/uv` + `~/.local/share/uv/python/*` + `tools/*`), pipenv, bundler, gem, CocoaPods, Homebrew, plus any unclaimed `~/.cache/*` tool directory.
- **Default**: checked: `~/.dartServer`, Homebrew, rustup downloads/tmp, Shorebird logs, and obsolete Gradle versions/transforms/wrappers when idle; the rest ◆.
- **State**: ready
- **Where**: `src/engine/scan/package_caches.rs`, `src/engine/scan/package_runtimes.rs`
- **Tests**: `src/engine/scan/package_caches.rs` "dart_server_go_modcache_fvm_rustup_uv_gradle_and_xdg_caches"
- **Spec**: [Bracket pgrep patterns and isolate scanner probe side effects](../free-disk-space.md#bracket-pgrep-patterns-and-isolate-scanner-probe-side-effects)

## Docker

- **Id**: `free-disk-space.scan.docker`
- **What**: Docker Desktop installer/cache dirs (`~/Library/Application Support/com.docker.install`, `~/Library/Caches/com.docker.docker`), `docker builder prune -f` (build cache), `docker container prune -f` (stopped containers) and `docker image prune -af` (all unused images), sized from `docker system df`; when the daemon is stopped, warns and offers `Docker.raw` (`[held]`) when no Docker VM process runs.
- **Default**: installer caches and build cache checked; containers, images ◆; stopped `Docker.raw` `[held]` ◆.
- **State**: ready
- **Where**: `src/engine/scan/docker.rs`
- **Tests**: `src/engine/scan/docker.rs` "build_cache_local_others_global_and_dead_daemon_warns"
- **Spec**: [Bracket pgrep patterns and isolate scanner probe side effects](../free-disk-space.md#bracket-pgrep-patterns-and-isolate-scanner-probe-side-effects)

## Disk snapshots on macOS

- **Id**: `free-disk-space.scan.snapshots`
- **What**: Local APFS snapshots, which keep the space of deleted files: Time Machine ones (those of `tmutil listlocalsnapshots`) on each writable APFS volume, and ones of other backup tools on the startup volume, from `diskutil apfs listSnapshots`; deleted one by one with `diskutil apfs deleteSnapshot <volume> -uuid <uuid>`. macOS gives no size for a snapshot, so it shows `unknown` until the report says what the volume gained. Snapshots of macOS itself and the history on a backup disk are never listed.
- **Default**: all `[held]` ◆.
- **State**: ready
- **Where**: `src/engine/scan/snapshots.rs`, `src/engine/scan/plist.rs`
- **Tests**: `src/engine/scan/snapshots.rs` "lists_time_machine_and_backup_tool_snapshots_as_held_and_skips_the_rest"
- **Spec**: [List local APFS snapshots as held restore points](../free-disk-space.md#list-local-apfs-snapshots-as-held-restore-points)
