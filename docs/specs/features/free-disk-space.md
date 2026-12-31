# Disk cleanup features

## Interactive and non-interactive disk cleanup

- **Id**: `free-disk-space.command`
- **What**: Scan 13 developer artifact categories in parallel, preview or select items in a full-screen tree, delete in parallel with atomic trash journaling, and inspect the deletion log.
- **State**: ready
- **Where**: `src/main.rs`, `src/lib.rs`, `src/wiring/*`, `src/wrappers/*`, `src/commands/free_disk_space/mod.rs`, `src/engine/free_disk_space_service.rs`, `src/engine/router.rs`, `src/engine/candidate.rs`, `src/engine/tree.rs`, `src/engine/preview.rs`, `src/engine/text_ui.rs`, `src/engine/report.rs`, `src/engine/safety.rs`, `src/engine/executor.rs`, `src/engine/executor_actions.rs`, `src/engine/deletion_log.rs`, `src/engine/mothers.rs`, `src/engine/perf_tests.rs`, `src/logger.rs`, `src/engine/trash.rs`, `src/engine/fs_size.rs`, `src/engine/size_fmt.rs`, `src/engine/tree_ui.rs`, `src/engine/tree_ui_confirm.rs`, `tests/architecture.rs`, `tests/e2e_tui.rs`, `tests/support/tui_robot.rs`
- **Tests**: `tests/e2e_tui.rs` "browse_filter_toggle_confirm_and_delete_selected_artifact"
- **Spec**: [Disk cleanup engine and scanners](../free-disk-space.md#disk-cleanup-engine-and-scanners)

## Multi-stack project discovery and 13-category scanners

- **Id**: `free-disk-space.scanners`
- **What**: Detect nested Flutter, Android, iOS, Node, Rust, Go, Ruby, and Python projects and scan projects, extras (with the indexes of code analysis tools), worktrees, temp dirs, logs, AI agents/editors, JetBrains IDEs, desktop/browser apps, Xcode, Android SDK, emulators, package caches, Docker, and local APFS snapshots.
- **State**: ready
- **Where**: `src/engine/app_detector.rs`, `src/engine/app_classify.rs`, `src/engine/models.rs`, `src/engine/scan_types.rs`, `src/engine/scan/mod.rs`, `src/engine/scan/projects.rs`, `src/engine/scan/extras.rs`, `src/engine/scan/code_indexes.rs`, `src/engine/scan/worktrees.rs`, `src/engine/scan/temp.rs`, `src/engine/scan/logs.rs`, `src/engine/scan/agents.rs`, `src/engine/scan/agents_sources.rs`, `src/engine/scan/jetbrains.rs`, `src/engine/scan/apps.rs`, `src/engine/scan/xcode.rs`, `src/engine/scan/android_sdk.rs`, `src/engine/scan/emulators.rs`, `src/engine/scan/package_caches.rs`, `src/engine/scan/package_runtimes.rs`, `src/engine/scan/docker.rs`, `src/engine/scan/snapshots.rs`, `src/engine/scan/plist.rs`
- **Tests**: `src/engine/app_detector.rs` "discover_finds_deeply_nested_projects_and_skips_symlinks_and_flutter_platforms"
- **Spec**: [Defer container scan roots to nested projects and protect Flutter platform folders](../free-disk-space.md#defer-container-scan-roots-to-nested-projects-and-protect-flutter-platform-folders)
