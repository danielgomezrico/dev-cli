# dev — reference

The full manual. The story lives in the [README](../README.md).

## How it works

`dev free-disk-space [PATH...]` is the one command to keep a developer machine clean. It runs in five steps:

1. **Scan** — thirteen scanners run in parallel and collect candidates with their on-disk size. Project artifacts are looked for under `PATH...` (default: the current directory, recursing up to 6 levels so `~/projects/<group>/<repo>` layouts are found, into convention worktree folders like `.claude/worktrees/*`, `.worktrees/*` and `.agents/wt/*`, and into nested projects so monorepo packages, `example/` apps and React Native `ios/`/`android/` are their own projects; a Flutter app's platform dirs are not). Everything else is home-wide. While it runs you see what takes the time: a spinner with the directory count and current folder during project discovery, one live line per category showing the path or command it is on, then a bar while sizes are computed in parallel.
2. **Select** — a full-screen tree, Category → Group → Item. The header always says what a confirm would do: **will delete N items · X** (rolling as you toggle) next to *of M · Y found*. Every row shows its size; category and group rows add a bar for their share of the space (categories against everything found, groups against their category) and categories a `selected/total` count. Sizes that could not be measured read `unknown` (or `~X` when partly known). A details pane — on the right from 110 columns, below on narrower terminals, hidden when there is no room — describes the focused row: the exact path(s) deleted or command run, size, category, how the data comes back (*Restore*), any scan warning (*Held*), and whether it will be deleted; for a category or group, its selected/total items and bytes and its largest items. Everything is pre-checked except the **◆ expensive-to-recreate** tier, which is listed and sized but unchecked. Items marked **[held]** were flagged by a scanner (unpushed work…) and are never offered to agents.
3. **Confirm** — `Enter` opens a confirm screen: item count and bytes freed, a per-category breakdown, the 10 largest paths/commands, and warnings for ◆ and [held] items in the selection. `Enter`/`y` deletes, `Esc` goes back to the tree, `q` aborts.
4. **Delete** — the selection is removed in parallel (a progress bar shows bytes freed so far and the item just finished); command-backed items (`git worktree remove`, `go clean -modcache`, `pnpm store prune`, `xcrun simctl delete <udid>`, `xcrun simctl runtime delete <id>`, `docker … prune`) run one after another. Every attempted item is written to the deletion log as it finishes (see [Deletion log](#deletion-log)).
5. **Report** — per-category counts and bytes freed (docker prunes report what docker says it reclaimed), a total, any failures, and the deletion-log path. Exit code is 1 when something failed.

### Keys

| Key | Action |
|---|---|
| `↑` `↓` (`j` `k`) | move |
| `Space` | toggle the node **and everything below it** — toggle a whole category or group in one keystroke; parents show `[-]` when partially selected |
| `←` `→` (`h` `l`) | collapse / expand |
| `a` / `n` | select all / none |
| `/` | filter by name or path (`Enter` keeps the filter, `Esc` clears it) |
| `Enter` | review the selection on the confirm screen |
| `Enter` / `y` (confirm screen) | delete the selection |
| `Esc` (confirm screen) | back to the tree |
| `q` / `Esc` | abort — nothing is deleted |

### What is scanned

| Category | Items | Default |
|---|---|---|
| Projects | per detected project: Flutter `build/ .dart_tool/ ios/Pods android/build …`, Android `build/ app/build .gradle`, iOS `Pods/ build/`, Node `node_modules/ .next/ dist/ …`, Rust `target/`, Go `bin/` (only when git-ignored), Ruby `vendor/bundle .bundle` (+ Rails `tmp/cache`, `log/*.log`), Python `__pycache__ .pytest_cache .mypy_cache .ruff_cache .tox .coverage htmlcov` (+ Django `staticfiles`) | checked; `.venv/ venv/ env/` ◆ |
| Extras | per project: JVM heap dumps / crash logs, core dumps, `npm-debug.log*`, editor backups, `.DS_Store`, `Thumbs.db`, linter caches, `.nyc_output/`, `.playwright-mcp/`, `.aider.tags.cache.v*/`, `.claude/tmp/`, `.claude/cache/`; code index data of GitNexus (`.gitnexus/`, its `wiki/` stays), CodeGraph (`.codegraph/`), code-review-graph (`graph.db`), Graphify (`graphify-out/cache/`), CocoIndex Code (`*.db`), Codanna (`.codanna/index/`), grepai (`*.gob`), Serena (`.serena/cache/`), TokenSave (`tokensave.db`), clangd (`.cache/clangd/index/`, `.clangd/index/`) and ccls (`.ccls-cache/`), also in folders that are no detected project, never when git tracks a file in it | checked; code indexes ◆ |
| Git worktrees | linked worktrees from `git worktree list` (removed with `git worktree remove --force`) and orphaned checkouts (gitdir gone) in convention folders (`.worktree/`, `worktrees/*`, `.claude/worktrees/*`, `.agents/wt/*`); a folder holding a registered worktree is never listed | checked; locked or with uncommitted changes ◆ |
| Temp dirs | entries directly under `/tmp`, `/var/tmp`, `$TMPDIR` owned by you with nothing modified within 2 levels for `--tmp-age` days (default 3), plus zombie worktree checkouts anywhere below them (not when the repo's `/Volumes/*` disk is unmounted). Sockets, FIFOs, symlinks, `com.apple.*`, lock files and live worktrees are never listed | checked |
| Logs | each folder under `~/Library/Logs`, `~/.npm/_logs` | checked |
| AI agents & editors | **Claude Code** `~/.claude/`: session transcripts in `projects/*/` (`<id>.jsonl`, `agent-*.jsonl`, `<id>/` sidecars and orphaned `<id>/` dirs; `memory/` and other files stay; unrelated live tabs do not hide closed transcripts), `file-history`, `shell-snapshots`, `session-env`, `todos`, `tasks`, `debug`, `paste-cache`, `telemetry`, `statsig`. **Claude Desktop**: `vm_bundles` (Cowork VM image), `local-agent-mode-sessions`, `Cache.noindex`, `Cache`, `Code Cache`, `GPUCache`, `Dawn*`, `logs`, `Crashpad/completed`. **Codex**: `~/.codex/sessions` (dated and flat), `archived_sessions`, `log`, `shell_snapshots`, `tmp`, `.tmp`, `~/.cache/codex-runtimes`. **Grok** `~/.grok/`: `sessions`, `downloads`, `logs`, `tmp`. **Gemini CLI & Antigravity** `~/.gemini/`: `tmp`, `chats`, `antigravity/brain`, `conversations`, `browser_recordings`, `code_tracker`, `implicit`, `html_artifacts`, `antigravity-cli/brain`. **Continue**, **opencode**, **Ollama**. **VS Code, Cursor, Windsurf, Antigravity**: `logs`, `CachedData`, `Cache`, `Code Cache`, `GPUCache`, `Dawn*`, `CachedExtensionVSIXs`, `Crashpad/completed`, `User/workspaceStorage`. **JetBrains / IntelliJ**: full IDE `.app` and Toolbox app uninstall (`[held]`), per-version caches (superseded versions checked when idle), per-version `Application Support`/`~/.config` data (superseded versions like `2025.3`/`2026.1` unheld ◆; active version `[held]`), shared metadata, preferences and saved state (`[held]`). Settings, credentials, memory, skills and plugins of AI agents are never listed | checked; transcripts, rollouts, VM bundles, runtimes, workspace storage, active/superseded IDE data and running-app caches ◆ |
| Apps & browsers | auto-updater payloads (`~/Library/Caches/*-updater`, `*.ShipIt`, `~/.cache/*-updater`), desktop Electron caches preserving login/settings (`discord`, `Slack` `Cache`/`Code Cache`/`GPUCache`/`Crashpad`/`logs`, plus `Spotify` cache), browser caches (`BraveSoftware`, `Google`, `Firefox`, `Microsoft Edge`, `Arc`, `Chromium`), and macOS sandboxed dev-app containers (`~/Library/Containers/<bundle-id>` matching a discovered project's `PRODUCT_BUNDLE_IDENTIFIER`, `[held]`); warns when `/Library/Updates` holds system update payloads | updaters and closed desktop-app caches checked; browsers and running-app caches ◆; dev-app containers `[held]` ◆ |
| Xcode (macOS) | `DerivedData/*`, `Archives/*`, `iOS/watchOS/tvOS DeviceSupport/*`, Xcode caches, `CoreSimulator/Caches`; **simulator runtimes** from `xcrun simctl runtime list` (labelled with device count and last use, deleted with `xcrun simctl runtime delete <id>`; runtimes with a booted device are not listed) | checked; Archives, the 2 newest DeviceSupport versions, simulator runtimes and DerivedData while Xcode/xcodebuild runs ◆ |
| Android SDK | `~/.android/cache`, `~/.android/build-cache`, `~/.gradle/daemon`, stale `*.lock` files in AVDs (only when no emulator runs); in the SDK (`$ANDROID_HOME`, `$ANDROID_SDK_ROOT`, else the Android Studio default, only under home) every `system-images/<api>` (labelled with the AVDs using it; used ones hidden while an emulator runs) and every NDK | checked (including system images no AVD uses); `~/.gradle/daemon` while a Gradle daemon runs, AVD-used system images and NDKs ◆ |
| Emulators | **Android emulators**: every AVD in `$ANDROID_AVD_HOME` (else `$ANDROID_EMULATOR_HOME/avd`, `$ANDROID_USER_HOME/avd`, `~/.android/avd`), labelled `name (target)`; deleting removes the `.avd` dir and its `.ini`; `.avd` dirs without an `.ini` are listed as orphaned. **iOS simulators**: every device under `~/Library/Developer/CoreSimulator/Devices`, labelled `name (runtime)` from its `device.plist`; deleted with `xcrun simctl delete <udid>` when `simctl` works (marked `unavailable` when its runtime is gone), else its directory is removed; unreadable devices are listed as orphaned. Running AVDs and booted simulators are never listed. Always sized | all ◆ |
| Package caches | `~/.npm`, `~/.pnpm-store`, the pnpm home store, Yarn, Bun, `pnpm store prune` for each active store, `~/.pub-cache`, full FVM / asdf / mise Flutter SDK versions (`~/fvm/versions/*`, active default `[held]`), standalone Flutter SDK `bin/cache`, Shorebird `~/.shorebird/bin/cache` + `logs`, `~/.dartServer`, `~/.cargo/registry`, `~/.cargo/git/db`, `~/.rustup/downloads` + `tmp` + `toolchains/*` (`rustup toolchain uninstall`, default `[held]`), `~/.gradle/caches/*` (old Gradle versions, superseded `transforms-*` and `build-cache-*` checked when idle), `~/.gradle/wrapper/dists/*` (older than 2 newest checked when idle), `~/.gradle/jdks`, `~/.kotlin`, `~/.m2/repository`, SwiftPM, Playwright, Puppeteer and Cypress browsers, Hugging Face and `~/.rembg` models, Firebase `~/.cache/firebase`, code search indexes (`~/.zoekt`, `~/.cache/codebase-memory-mcp`), Go build cache + `go clean -modcache`, pip, poetry, uv (`~/.cache/uv` + `~/.local/share/uv/python/*` + `tools/*`), pipenv, bundler, gem, CocoaPods, Homebrew, plus any unclaimed `~/.cache/*` tool directory | checked: `~/.dartServer`, Homebrew, rustup downloads/tmp, Shorebird logs, and obsolete Gradle versions/transforms/wrappers when idle; the rest ◆ |
| Docker | Docker Desktop installer/cache dirs (`~/Library/Application Support/com.docker.install`, `~/Library/Caches/com.docker.docker`), `docker builder prune -f` (build cache), `docker container prune -f` (stopped containers) and `docker image prune -af` (all unused images), sized from `docker system df`; when the daemon is stopped, warns and offers `Docker.raw` (`[held]`) when no Docker VM process runs | installer caches and build cache checked; containers, images ◆; stopped `Docker.raw` `[held]` ◆ |
| Disk snapshots (macOS) | local APFS snapshots, which keep the space of deleted files: Time Machine ones (those of `tmutil listlocalsnapshots`) on each writable APFS volume, and ones of other backup tools on the startup volume, from `diskutil apfs listSnapshots`; deleted one by one with `diskutil apfs deleteSnapshot <volume> -uuid <uuid>`. macOS gives no size for a snapshot, so it shows `unknown` until the report says what the volume gained. Snapshots of macOS itself and the history on a backup disk are never listed | all `[held]` ◆ |

Paths nested under another listed path are collapsed so one wipe covers the tree. Scan roots nested under another root are dropped; a git repo root that is itself a project (Cargo workspace, plugin + `example/`) is scanned along with its sub-projects. Scan-time tool calls (`git`, `xcrun`, `docker`, `go`…) give up after 10 s.

### Flags

```
dev free-disk-space [PATH...] [-n|--dry-run] [-y|--yes] [--all] [--only <cats>] [--skip <cats>] [--tmp-age <days>] [--verbose]
dev free-disk-space --log
```

- `-n` prints the whole tree with sizes, share bars and default marks, then the exact *Would delete* list (largest first, ◆ and [held] flagged), and deletes nothing.
- `--log` prints what the last `dev free-disk-space` / `dev agent clean` run deleted and exits.
- `-y` skips the tree and deletes the default selection; add `--all` to include the ◆ tier (whole emulators, simulator runtimes, SDK system images and NDKs, Hugging Face models included).
- `--only` / `--skip` take comma-separated categories: `projects, extras, worktrees, temp, logs, agent-data, apps, xcode, android, emulators, package-caches, docker, snapshots`.
- When stdout is not a terminal and `-y` is absent, the tree and the *Would delete* list are printed and nothing is deleted (exit 2).

### Deletion log

Every real run of `dev free-disk-space` and `dev agent clean` appends to `~/.cache/dev/free-disk-space.log` (`$XDG_CACHE_HOME/dev/free-disk-space.log` when set), one JSON object per line, written as each item finishes so a crash still leaves a record:

```
{"ts":"2026-12-19T21:35:04Z","run":"1797716104411-57864","event":"run-start","source":"free-disk-space"}
{"ts":"…","run":"…","event":"item","status":"deleted","category":"projects","label":"node_modules","target":"/Users/me/app/node_modules","bytes_freed":3002368}
{"ts":"…","run":"…","event":"run-end","items":3,"deleted":3,"bytes_freed":4706304,"elapsed_ms":12}
```

`status` is `deleted`, `covered` (inside a selected parent that removed it), `refused` (failed a safety check) or `failed` (with `error`). `target` is the path(s) removed or the command run. Dry runs are not logged; agent no-ops are not logged. The file rotates to `free-disk-space.log.1` at 5 MB. `dev free-disk-space --log` shows the newest run; a run with no `run-end` record was interrupted.

### Safety

Before any removal every path must be absolute, exist, live under your home, a scan root or a temp root, and must not be the home, a scan root, a project root, a temp root, `/`, `/Users`, `/Volumes/<disk>` or another system location. Paths failing these rules (e.g. a Flutter SDK under Homebrew's Caskroom) are dropped at scan time instead of being listed and refused. Symlinks are never followed when sizing or deleting; hardlinked files count once and other mounted filesystems are not entered. A temp directory's modification time only changes when entries are added or removed, so an old directory may still contain recently written files — review the Temp group before confirming.

## Usage

```sh
dev free-disk-space -n                              # dry run — full tree with sizes + the would-delete list
dev free-disk-space --log                           # what the last run deleted
dev free-disk-space                                 # interactive tree for projects under . + home-wide caches
dev free-disk-space ~/projects                      # scan all projects under ~/projects
dev free-disk-space --only emulators                # just pick which AVDs / simulators to delete
dev free-disk-space --only projects,extras -y       # non-interactive: delete default selection of two categories
dev free-disk-space --skip docker,xcode             # leave Docker and Xcode alone
dev free-disk-space --tmp-age 7 --all               # temp entries older than 7 days, globals pre-selected
```

Deletion of a directory renames it into a sibling `.dev-trash-<pid>-<n>` first (atomic, same volume) and then unlinks it, so a build starting meanwhile never sees a half-deleted tree; a journal in `~/.cache/dev/trash.journal` lets the next run finish trash left by a crash. `dev free-disk-space` and `dev agent clean` share one lock (`~/.cache/dev/clean.lock`): only one deletes at a time.

Worktrees are inspected without taking git locks (`--no-optional-locks`) and fail closed: any git error keeps the worktree. Kept (◆, unchecked, never offered to agents): uncommitted or untracked changes, ignored files that are not build output (`.env`…), locked, detached HEAD with commits on no branch, a stash on its branch or a stash that cannot be traced to a branch, git activity in the last `worktree.active_hours` (24 h). A clean worktree whose branch exists is removed with plain `git worktree remove` — the branch, and any unpushed commits on it, survive.

## Free memory

`dev free-ram-space` lists processes that hold memory and that nobody uses. It never prompts and ends nothing; output is [TOON](https://toonformat.dev), as in `dev agent`.

```sh
dev free-ram-space                                # id,mb,kind,name,status,why (safe and ask items)
dev free-ram-space --status blocked               # what is kept, and why
dev free-ram-space clean --safe [--dry-run]       # new scan, free every safe item
dev free-ram-space clean <id>...                  # free chosen items; an id that is gone is a no-op
dev free-ram-space mcp list [--calls-days 3]      # MCP servers of Claude, Codex, Gemini, opencode: copies, memory, calls
dev free-ram-space mcp disable|enable <name> [--project <path>] [--tool claude,codex]
dev free-ram-space startup list                   # what starts at login (macOS)
dev free-ram-space startup disable|enable <name>
dev free-ram-space history [--days 7]             # biggest programs in the low-memory reports of macOS
```

| Status | What |
|--------|------|
| `safe` | Leftovers of finished tasks (node, python, `mcp-*`, esbuild, next-server, vitest, bun, workerd, headless Chrome, Dart and Flutter testers, agent shells) whose parent is gone, 1 h+ old, with no CPU use, port or connection. Claude sessions idle for 4 h+ that run nothing, with their MCP servers. Gradle and Kotlin daemons with no build connected. Idle models of a llama.cpp router. |
| `ask` | Leftovers that serve a port, hold a connection or use the CPU; MCP servers of a session idle for less than 4 h; apps; login services; iOS simulators. Free one only when its user agrees. |
| `blocked` | Everything that contains the caller, a busy or waiting session, a running build, an emulator, `adb`, a terminal, Herdr or a process of another user. |

- Memory is the physical footprint, compressed and swapped pages included, so it is higher than in `ps`.
- `clean` scans again and compares pid and start time before each signal. Leftovers get TERM, then KILL after 3 s. Apps get a normal quit and are never forced. A closed session prints the command that resumes it; an unsent draft in its prompt is lost.
- `mcp disable` on Claude and Gemini moves the entry to `~/.config/dev/mcp-off.json` (mode 0600), and `enable` moves it back; Codex and opencode have their own switch. Open sessions keep a server until they restart. Claude Code accepts `enable` only from a terminal outside its sessions; until then the entry stays in `mcp-off.json`. An entry with environment values or headers is never copied into a project file.
- `startup disable` applies at the next login. System items print the `sudo` command and change nothing.
- Freed items are added to `~/.cache/dev/free-ram-space.log`.
- On Linux: leftovers, sessions, daemons, models and MCP servers.

## AI agents

`dev` (no command) prints disk status for the current and home volumes plus next steps. `dev agent …` is the agent interface: [TOON](https://toonformat.dev) on stdout, errors as `error:` + `help:` on stdout, no prompts, exit 0 done or no-op, 1 nothing could be done, 2 usage error. `-v`, `-V` and `--version` print the bare version.

```sh
dev agent status                  # free space per volume: ok / warn / critical
dev agent plan [PATH...]          # id,size,path,status — status: safe | global | blocked: <why>
dev agent plan --status blocked   # why things are kept
dev agent plan --fields id,size,path,status,category,volume --limit 200 --full
dev agent clean <id>...           # delete ids from the last plan (valid plan.ttl_min = 30 min)
dev agent clean --safe [--global] [--path P] [--only C,..] [--skip C,..]  # fresh scan, delete safe (+ global) items
dev agent clean <id> --dry-run    # re-check only
```

`dev agent clean` writes every deleted, refused or failed item to the [deletion log](#deletion-log) and prints its path as `log:`.

Every id is re-checked right before its own deletion against a fresh snapshot of all processes (`lsof`; if that fails or times out, everything is refused), so an item is refused when:

- a process works inside it or has a file open in it, or it contains the working dir of `dev`'s caller or of a live Claude Code / Codex session;
- a tool that writes it runs in its project (`cargo` → `target/`, Gradle → `build/ .gradle/`, Node → `node_modules/ .next/ dist/`…) or something under it was written in the last 10 minutes;
- it is a worktree named in a recent agent transcript, or any worktree rule above applies (re-read from git; an orphaned checkout is refused once it holds anything besides build output). Removing a worktree deletes only its own `.git/worktrees/<name>` entry and then confirms its branch still exists;
- it is a Docker image/container prune (human-only; the build cache is allowed) or a disk snapshot (human-only);
- it is a shared cache (`global`: Gradle, Cargo, npm, pnpm, Xcode archives…) and neither critical disk level nor `--global` applies, or a build tool runs (idle LSPs and MCP servers are ignored; Node/Python/Java etc. count only inside a scanned project).

An id that is already gone is a no-op (exit 0); exit 1 when nothing could be deleted. Two ways to give agents this — you only need one:

- **Session hook (recommended)**: `dev install` (interactive) or `dev install --agent claude,codex,opencode --yes`. Adds a SessionStart hook that prints one line (`disk: ok 180GB free on / (21%); …`, and the memory left when it is low), a Claude Code hook that answers a failed command's `No space left on device`/ENOSPC (or such stderr from a command that succeeded, when a disk really is low) with what to run, an OpenCode plugin, and a ≤6-line block between `<!-- dev:begin -->` markers in `CLAUDE.md` / `AGENTS.md` / `GEMINI.md`. Idempotent, repairs the binary path after a reinstall, writes through dotfile symlinks; `--dry-run` previews, `--uninstall` removes everything. Codex runs new hooks only after you trust them. Cursor, Aider and Copilot get a snippet to paste.
- **Skill**: `npx skills add danielgomezrico/mdev-cli --skill dev` installs [skills/dev/SKILL.md](../skills/dev/SKILL.md), generated by `dev agent skill` (a test fails when it is stale).

## Configuration

`dev config` lists every setting with its value, default and source; `dev config set <key> <value>`, `get`, `unset`. File: `~/.config/dev/config.toml` (`$XDG_CONFIG_HOME`). Precedence: flag (`--warn`, `--critical` on `dev agent status` / `plan`) > env (`DEV_DISK_WARN_FREE`…) > file > default. A bad env value or file (e.g. critical above warn) is an error, never ignored.

- Disk level per volume — **warn**: free < `disk.warn_free` (20GB), or < `disk.warn_pct` (15%) while under `disk.warn_cap` (100GB); **critical**: free < `disk.critical_free` (5GB), or < `disk.critical_pct` (5%) while under `disk.critical_cap` (25GB). The caps keep big disks from warning forever.
- `worktree.active_hours` (24), `plan.ttl_min` (30), `plan.limit` (50).
- `ram.idle_hours` (4), `ram.orphan_min` (60), `ram.app_min` (200MB, smaller apps are not listed), `ram.llama_port` (8080).
- Name lists, separated by commas: `ram.protect` (a process whose command contains one is never freed) and `ram.apps` (apps listed at any size).

## Requirements

- macOS or Linux. Xcode, iOS simulator and disk snapshot items are macOS only; `xcrun simctl` is used when available.
- Optional tools enrich the scan when present: `git`, `docker`, `go`, `pgrep`, `plutil`, `diskutil`. `lsof` and `ps` power the in-use checks of `dev agent`.

