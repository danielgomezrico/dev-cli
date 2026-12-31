# Disk cleanup engine and scanners

`dev free-disk-space` discovers rebuildable project artifacts, caches, logs, temp entries, AI agent leftovers, stale git worktrees, SDK images, emulators, and local disk snapshots across 13 parallel categories, builds a tri-state selection tree, and deletes confirmed items safely.

## Decisions

### Rename directories into sibling trash before unlinking

- **What**: Directory deletion renames the target to a same-volume sibling `.dev-trash-<pid>-<tid>-<n>` recorded in `trash.journal` before calling `remove_dir_all` (falling back on `PermissionDenied` or APFS `ENOTEMPTY` to a buffered post-order walk that repairs read-only SDK directory modes), under an exclusive `flock` on `clean.lock`.
- **Why**: Deleting `target/` or `node_modules/` in place leaves a half-deleted directory window where a concurrent compiler or watcher sees corrupt partial artifacts, and a crash mid-unlink otherwise leaves unnamed partial folders behind.
- **Who**: `dev free-disk-space` and `dev agent clean` directory removals and startup trash sweeps.
- **When**: 2026-12-19, recorded.
- **Where**: `src/engine/trash.rs` (`remove_dir`, `sweep`, `lock`), `src/engine/executor.rs` (`execute`, `remove`), `src/engine/executor_actions.rs` (`execute_actions`).
- **How**: `remove_dir` verifies `device_of(parent) == device_of(path)`, appends `<pid>\t<trash_path>` to `trash.journal`, atomically renames, unlinks, and drops the journal row; `sweep` cleans entries whose PID is no longer alive.
- **How much**: O(1) atomic rename before parallel unlink; `clean.lock` serializes concurrent delete runs.

### Fail closed on path safety and parent symlink resolution

- **What**: Every removed path must be absolute, lack macOS/BSD kernel immutable or `SF_NOUNLINK` (`st_flags`) bits, not match system/home/scan/project/temp/volume roots, and resolve via canonicalized ancestor inside `home`, `scan_roots`, `tmp_roots`, or a verified JetBrains `.app` bundle directly inside `app_roots`; safe paths that already vanished before execution or sit inside a selected worktree removal action complete as 0-byte no-ops.
- **Why**: A symlinked ancestor directory inside a project or cache could otherwise redirect deletion outside allowed roots, and candidates under read-only package managers (such as Homebrew Caskroom) would fail mid-delete if listed at scan time.
- **Who**: Scan-time candidate filtering (`run_all`), `executor::execute`, and `agent::clean::recheck`.
- **When**: 2026-11-10, recorded.
- **Where**: `src/engine/safety.rs` (`assert_deletable`, `is_jetbrains_app_bundle`), `src/engine/scan/mod.rs` (`run_all`).
- **How**: `assert_deletable` canonicalizes `path.parent()` without following a leaf symlink, checks root containment, and `is_jetbrains_app_bundle` requires `Contents/Info.plist` containing `<string>com.jetbrains.`.
- **How much**: Checked twice (at scan post-filter and immediately before unlink).

### Count hardlinks once per walk and stay on one filesystem device

- **What**: Directory sizing never follows symlinks, never crosses into child mount points with a different `st_dev`, counts `(dev, ino)` hardlinks (`nlink > 1`) once per walk, and switches to Rayon only at 32+ directory entries.
- **Why**: Content-addressable stores (`pnpm`, Cargo, Gradle, Xcode) link files heavily so naive `stat` summing over-reports space by multiples, mounted volumes under a directory do not free space on the parent disk, and thread-pool scheduling on tiny folders costs more than sequential iteration.
- **Who**: Parallel candidate sizing and freed-byte measurement.
- **When**: 2026-11-10, recorded.
- **Where**: `src/engine/fs_size.rs` (`dir_size`, `SizeMode`), `src/engine/size_fmt.rs` (`human_size`, `compact_size`, `parse_size`).
- **How**: `Walk` records `(meta.dev(), meta.ino())` in a `Mutex<HashSet<(u64, u64)>>` whenever `meta.nlink() > 1`, skips directories whose `device(&meta) != self.dev`, and branches on `PARALLEL_THRESHOLD` (32).
- **How much**: 32-entry threshold; exact block-aligned `blocks * 512` disk bytes on Unix.

### Defer container scan roots to nested projects and protect Flutter platform folders

- **What**: Project discovery walks children of the scan root before recording the scan root itself (keeping the scan root with children only when `.git` marks it as a workspace repo root), descends into convention dot-worktree dirs, skips Flutter `android`/`ios`/`macos`/`linux`/`web`/`windows` subdirs, and ranks native Gradle/Xcode anchors ahead of bare `Gemfile`.
- **Why**: `$HOME` often contains a stray `package.json` or `Gemfile` that previously caused `dev free-disk-space ~` to stop at `$HOME` and miss `~/projects/*`, Flutter platform subdirs are part of the parent Flutter app rather than standalone projects, and mobile repos frequently keep a root Fastlane `Gemfile` that must not shadow `app/build.gradle.kts` or `*.xcodeproj`.
- **Who**: Project discovery for `Projects`, `Extras`, `Worktrees`, `Apps`, and `PackageCaches` scanners.
- **When**: 2026-12-10, recorded.
- **Where**: `src/engine/app_detector.rs` (`AppDetector`), `src/engine/app_classify.rs` (`classify_dir`), `src/engine/free_disk_space_service.rs` (`collect_projects`, `scan_roots`).
- **How**: `discover_recursive` bounded by `MAX_DISCOVERY_DEPTH` (6) checks children first when `is_scan_root`, enters `.worktree*`, `.claude/worktree*`, and `.agents/wt`, and `classify_dir` evaluates anchor precedence 1..11 reading at most `SCAN_BYTES` (64 KiB) for FastAPI detection.
- **How much**: Max depth 6; 64 KiB file-head read bound.

### Bracket pgrep patterns and isolate scanner probe side effects

- **What**: Parallel process probes bracket the first character of each `pgrep -f` pattern (`[q]emu-system`), `go env GOMODCACHE` runs with `$HOME` as working directory, `plutil` converts simulator `device.plist` to `xml1` instead of `json`, and `~/Library/Containers` is probed only by direct `stat` on discovered `PRODUCT_BUNDLE_IDENTIFIER` paths.
- **Why**: Unbracketed `pgrep -f` matches a sibling scanner's own concurrent `pgrep` argv; running `go env` inside a repo with `go.mod` can trigger an unintended `GOTOOLCHAIN` download; `plutil -convert json` fails on `NSDate` `lastBootedAt` fields in booted simulators; and listing `~/Library/Containers` triggers macOS TCC privacy prompts and risks touching personal apps.
- **Who**: `scan::process_running`, `PackageCachesScanner`, `EmulatorsScanner`, `AppsScanner`, `AgentsScanner`, `XcodeScanner`, `AndroidSdkScanner`, `JetbrainsScanner`, `DockerScanner`, `TempScanner`, `WorktreesScanner`.
- **When**: 2026-12-29, recorded.
- **Where**: `src/engine/scan_types.rs` (`process_running`), `src/engine/scan/package_caches.rs` (`PackageCachesScanner`), `src/engine/scan/package_runtimes.rs` (`gradle_candidates`, `flutter_sdk_candidates`, `rustup_candidates`), `src/engine/scan/emulators.rs` (`EmulatorsScanner`), `src/engine/scan/apps.rs` (`AppsScanner`), `src/engine/scan/agents.rs` (`AgentsScanner`), `src/engine/scan/agents_sources.rs` (`sources`).
- **How**: `process_running` defaults to busy when `pgrep` is absent (including `com.docker.backend` for Docker Desktop caches); `WorktreesScanner` anchors `git -C` on the main worktree root from `worktree list --porcelain` rather than nested subprojects; `TempScanner` skips `SF_NOUNLINK`/immutable daemon sandboxes; `executor` retries transient Docker socket `_ping` timeouts and runs parallel path wipes before sequential actions.
- **How much**: 13 categories scanned in parallel; 5 MB rotation cap on `free-disk-space.log` (`DeletionLog`).

### List only the rebuildable parts of a code index and leave them unchecked

- **What**: `ExtrasScanner` lists the index data of code analysis tools in the `Global` tier, by a table that names what each tool can rebuild; it skips an index with a git-tracked file and a tool folder directly in `$HOME`.
- **Why**: One `.gitnexus` reaches 3 GB, but the same folders hold what no tool can rebuild for free (`.serena/memories`, `.code-review-graph/memory`, `settings.yml`, the LLM-written `.gitnexus/wiki`), `~/.gitnexus` holds the registry of all repositories, and a rebuild costs CPU or paid embeddings while an MCP server may still answer from the index.
- **Who**: Developers who run `dev free-disk-space`; agents, which reach an index only at the critical disk level or with `--global`.
- **When**: 2026-12-31, accepted.
- **Where**: `src/engine/scan/code_indexes.rs` (`rebuildable_paths`, `find_outside_projects`, `holds_no_tracked_file`, `home_index_dirs`), `src/engine/scan/extras.rs` (`ExtrasScanner`, `find_extras`), `src/engine/scan/package_caches.rs` (`PackageCachesScanner`).
- **How**: `INDEX_DIRS` maps a folder name to `Only` parts or `AllExcept` kept ones; the walk does not descend into an index; `find_outside_projects` covers the rest of each scan root, since a repository with no language marker is no detected project; `git ls-files` must succeed with no output or say that there is no repository; indexes are deduplicated by folder because `dedupe_covered` ignores `Target::Paths`.
- **How much**: 12 folder names and 2 home folders; one `git` call for each index found.

### Keep the newest simulator runtime of each platform

- **What**: `XcodeScanner` never lists the installed simulator runtime with the highest version of each platform; older ones stay in the `Global` tier.
- **Why**: A cleanup on 2026-12-31 deleted iOS 27.2, the only runtime, and no simulator could start until about 8 GB were downloaded again.
- **Who**: Developers who run `dev free-disk-space`; agents that test on a simulator.
- **When**: 2026-12-31, accepted.
- **Where**: `src/engine/scan/xcode.rs` (`runtimes`, `newest_of_each_platform`).
- **How**: Versions compare by number, so 27.10 is newer than 27.2; a runtime that cannot be deleted or has a booted device still counts as the newest.
- **How much**: One runtime for each platform stays, about 8 GB for iOS; `xcrun simctl runtime delete` removes it by hand.

### List local APFS snapshots as held restore points

- **What**: `SnapshotsScanner` lists the local Time Machine snapshots of each writable APFS volume, and the snapshots of other backup tools only on the startup data volume; every one is unchecked and `[held]`, so agents never delete it.
- **Why**: A snapshot keeps the blocks of deleted files, so a cleanup can free nothing on a full disk; but a snapshot is a restore point, and the ones on a backup disk are the backup history itself.
- **Who**: macOS developers whose disk stays full after `dev free-disk-space`; `dev agent plan` shows them as blocked.
- **When**: 2026-12-31, accepted.
- **Where**: `src/engine/scan/snapshots.rs` (`SnapshotsScanner`, `parse_apfs_volumes`, `restore_point_label`, `is_already_gone`), `src/engine/executor_actions.rs` (`execute_actions`, `volume_free`), `src/engine/candidate.rs` (`Freed`), `src/engine/classify.rs` (`device_of`).
- **How**: Volumes come from `mount`, since `diskutil apfs list` took 6.6 s of the 10 s scan limit; `diskutil apfs listSnapshots -plist` names every snapshot that `tmutil listlocalsnapshots` shows and those of other tools; `com.apple.*` names other than `TimeMachine.*.local` are never listed; deletion is `diskutil apfs deleteSnapshot -uuid …`, which hits one snapshot on one volume and needs no root; it runs without `-wait`, since 1 GB was free again after 0.6 s, while `-wait` and `tmutil deletelocalsnapshots` blocked for 50 to 63 s for each snapshot; macOS drops snapshots by itself, so a failed delete of one that is no longer listed counts as done.
- **How much**: macOS reports no size for a snapshot, so it shows `unknown` and the freed bytes are the free space of the volume after minus before; 1 `mount` call and 1 `diskutil` call (0.1 s) for each volume. Linux snapshots are not listed.

### Compute selection tree subtotals in one reverse pass

- **What**: `SelectionTree::node_totals` computes selected/total counts, byte sums, and unknown-size flags for every tree node in a single reverse index pass, and `outermost` deduplicates nested paths in `O(n log n)` via lexicographic component sort.
- **Why**: Per-row `subtotal`/`check` walks degrade TUI rendering and dry-run formatting to `O(n^2)` on 10,000+ candidates, whereas child `NodeId`s always exceed their parent `NodeId`.
- **Who**: Interactive TUI (`tree_select`), non-interactive `text_ui`, `preview`, and `executor::covered_by_parent`.
- **When**: 2026-12-19, recorded.
- **Where**: `src/engine/tree.rs` (`SelectionTree`), `src/engine/candidate.rs` (`outermost`, `dedupe_covered`), `src/engine/tree_ui.rs` (`App`), `src/engine/tree_ui_confirm.rs` (`confirm_modal_lines`).
- **How**: `node_totals` iterates `(0..nodes.len()).rev()` accumulating each node into `nodes[i].parent`, and `App` eases header byte counters over an 180 ms cubic ease-out `Tween` (`Duration::ZERO` in tests).
- **How much**: 10,000 candidates build, total, and render a 140x50 frame well under 400 ms release / 4 s debug budget.
