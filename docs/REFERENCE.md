# dev purge — reference

The full manual. The story lives in the [README](../README.md).

## How it works

`dev purge [PATH...]` is the one command to keep a developer machine clean. It runs in four steps:

1. **Scan** — ten scanners run in parallel and collect candidates with their on-disk size. Project artifacts are looked for under `PATH...` (default: the current directory, recursing up to 6 levels so `~/projects/<group>/<repo>` layouts are found, and into projects too, so monorepo packages, `example/` apps and React Native `ios/`/`android/` are their own projects; a Flutter app's platform dirs are not). Everything else is home-wide. While it runs you see what takes the time: a spinner with the directory count and current folder during project discovery, one live line per category showing the path or command it is on, then a bar while sizes are computed in parallel.
2. **Select** — a full-screen tree, Category → Group → Item, every row with its size, the header showing *selected of total*. Everything is pre-checked except the **◆ expensive-to-recreate** tier, which is listed and sized but unchecked.
3. **Delete** — the selection is removed in parallel (a progress bar shows progress); command-backed items (`git worktree remove`, `go clean -modcache`, `pnpm store prune`, `xcrun simctl delete <udid>`, `xcrun simctl runtime delete <id>`, `docker … prune`) run one after another.
4. **Report** — per-category counts and bytes freed (docker prunes report what docker says it reclaimed), a total, and any failures. Exit code is 1 when something failed.

### Keys

| Key | Action |
|---|---|
| `↑` `↓` (`j` `k`) | move |
| `Space` | toggle the node **and everything below it** — toggle a whole category or group in one keystroke; parents show `[-]` when partially selected |
| `←` `→` (`h` `l`) | collapse / expand |
| `a` / `n` | select all / none |
| `/` | filter by name or path (`Enter` keeps the filter, `Esc` clears it) |
| `Enter` | delete the selection |
| `q` / `Esc` | abort — nothing is deleted |

### What is scanned

| Category | Items | Default |
|---|---|---|
| Projects | per detected project: Flutter `build/ .dart_tool/ ios/Pods android/build …`, Android `build/ app/build .gradle`, iOS `Pods/ build/`, Node `node_modules/ .next/ dist/ …`, Rust `target/`, Go `bin/` (only when git-ignored), Ruby `vendor/bundle .bundle` (+ Rails `tmp/cache`, `log/*.log`), Python `__pycache__ .pytest_cache .mypy_cache .ruff_cache .tox .coverage htmlcov` (+ Django `staticfiles`) | checked; `.venv/ venv/ env/` ◆ |
| Extras | per project: JVM heap dumps / crash logs, core dumps, `npm-debug.log*`, editor backups, `.DS_Store`, `Thumbs.db`, linter caches, `.nyc_output/` | checked |
| Git worktrees | linked worktrees from `git worktree list` (removed with `git worktree remove --force`) and orphaned checkouts (gitdir gone) in convention folders (`.worktree/`, `worktrees/*`, `.claude/worktrees/*`, `.agents/wt/*`); a folder holding a registered worktree is never listed | checked; locked or with uncommitted changes ◆ |
| Temp dirs | entries directly under `/tmp`, `/var/tmp`, `$TMPDIR` owned by you with nothing modified within 2 levels for `--tmp-age` days (default 3), plus zombie worktree checkouts anywhere below them (not when the repo's `/Volumes/*` disk is unmounted). Sockets, FIFOs, symlinks, `com.apple.*`, lock files and live worktrees are never listed | checked |
| Logs | each folder under `~/Library/Logs`, `~/.npm/_logs` | checked |
| Xcode (macOS) | `DerivedData/*`, `Archives/*`, `iOS/watchOS/tvOS DeviceSupport/*`, Xcode caches, `CoreSimulator/Caches`; **simulator runtimes** from `xcrun simctl runtime list` (labelled with device count and last use, deleted with `xcrun simctl runtime delete <id>`; runtimes with a booted device are not listed) | checked; Archives, the 2 newest DeviceSupport versions, simulator runtimes and DerivedData while Xcode/xcodebuild runs ◆ |
| Android SDK | `~/.android/cache`, `~/.android/build-cache`, `~/.gradle/daemon`, stale `*.lock` files in AVDs (only when no emulator runs); in the SDK (`$ANDROID_HOME`, `$ANDROID_SDK_ROOT`, else the Android Studio default, only under home) every `system-images/<api>` (labelled with the AVDs using it; used ones hidden while an emulator runs) and every NDK | checked; `~/.gradle/daemon` while a Gradle daemon runs, system images and NDKs ◆ |
| Emulators | **Android emulators**: every AVD in `$ANDROID_AVD_HOME` (else `$ANDROID_EMULATOR_HOME/avd`, `$ANDROID_USER_HOME/avd`, `~/.android/avd`), labelled `name (target)`; deleting removes the `.avd` dir and its `.ini`; `.avd` dirs without an `.ini` are listed as orphaned. **iOS simulators**: every device under `~/Library/Developer/CoreSimulator/Devices`, labelled `name (runtime)` from its `device.plist`; deleted with `xcrun simctl delete <udid>` when `simctl` works (marked `unavailable` when its runtime is gone), else its directory is removed; unreadable devices are listed as orphaned. Running AVDs and booted simulators are never listed. Always sized | all ◆ |
| Package caches | `~/.npm`, `~/.pnpm-store`, the pnpm home store, Yarn, Bun, `pnpm store prune` for each active store (resolved from home and each scan root), `~/.pub-cache`, Flutter SDK `bin/cache` (active, FVM and asdf versions), `~/.dartServer`, `~/.cargo/registry`, `~/.cargo/git/db`, `~/.gradle/caches`, `~/.gradle/wrapper/dists`, `~/.gradle/jdks`, `~/.kotlin`, `~/.m2/repository`, SwiftPM cache, Playwright and Cypress browsers, Hugging Face hub and xet caches (`$HF_HOME`, `$HF_HUB_CACHE`), Go build cache + `go clean -modcache`, pip, poetry, uv, pipenv, bundler, gem, CocoaPods, Homebrew | checked: `~/.dartServer` unless a Dart analysis server runs; the rest ◆ |
| Docker | `docker builder prune -f` (build cache), `docker container prune -f` (stopped containers) and `docker image prune -af` (all unused images), sized from `docker system df`; when the daemon does not answer, a warning says so (with the Docker Desktop disk image size) | build cache checked; containers, images ◆ |

Paths nested under another listed path are collapsed so one wipe covers the tree. Scan roots nested under another root are dropped; a git repo root that is itself a project (Cargo workspace, plugin + `example/`) is scanned along with its sub-projects. Scan-time tool calls (`git`, `xcrun`, `docker`, `go`…) give up after 10 s.

### Flags

```
dev purge [PATH...] [-n|--dry-run] [-y|--yes] [--all] [--only <cats>] [--skip <cats>] [--tmp-age <days>] [--verbose]
```

- `-n` prints the whole tree with sizes and default marks, deletes nothing.
- `-y` skips the tree and deletes the default selection; add `--all` to include the ◆ tier (whole emulators, simulator runtimes, SDK system images and NDKs, Hugging Face models included).
- `--only` / `--skip` take comma-separated categories: `projects, extras, worktrees, temp, logs, xcode, android, emulators, package-caches, docker`.
- When stdout is not a terminal and `-y` is absent, the tree is printed and nothing is deleted (exit 2).

### Safety

Before any removal every path must be absolute, exist, live under your home, a scan root or a temp root, and must not be the home, a scan root, a project root, a temp root, `/`, `/Users`, `/Volumes/<disk>` or another system location. Paths failing these rules (e.g. a Flutter SDK under Homebrew's Caskroom) are dropped at scan time instead of being listed and refused. Symlinks are never followed when sizing or deleting; hardlinked files count once and other mounted filesystems are not entered. A temp directory's modification time only changes when entries are added or removed, so an old directory may still contain recently written files — review the Temp group before confirming.

## Usage

```sh
dev purge -n                              # dry run — full tree with sizes, nothing deleted
dev purge                                 # interactive tree for projects under . + home-wide caches
dev purge ~/projects                      # scan all projects under ~/projects
dev purge --only emulators                # just pick which AVDs / simulators to delete
dev purge --only projects,extras -y       # non-interactive: delete default selection of two categories
dev purge --skip docker,xcode             # leave Docker and Xcode alone
dev purge --tmp-age 7 --all               # temp entries older than 7 days, globals pre-selected
```

Deletion of a directory renames it into a sibling `.dev-trash-<pid>-<n>` first (atomic, same volume) and then unlinks it, so a build starting meanwhile never sees a half-deleted tree; a journal in `~/.cache/dev/trash.journal` lets the next run finish trash left by a crash. `dev purge` and `dev agent clean` share one lock (`~/.cache/dev/clean.lock`): only one deletes at a time.

Worktrees are inspected without taking git locks (`--no-optional-locks`) and fail closed: any git error keeps the worktree. Kept (◆, unchecked, never offered to agents): uncommitted or untracked changes, ignored files that are not build output (`.env`…), locked, detached HEAD with commits on no branch, a stash on its branch or a stash that cannot be traced to a branch, git activity in the last `worktree.active_hours` (24 h). A clean worktree whose branch exists is removed with plain `git worktree remove` — the branch, and any unpushed commits on it, survive.

## AI agents

`dev` (no command) prints disk status for the current and home volumes plus next steps. `dev agent …` is the agent interface: [TOON](https://toonformat.dev) on stdout, errors as `error:` + `help:` on stdout, no prompts, exit 0 done or no-op, 1 nothing could be done, 2 usage error. `-v`, `-V` and `--version` print the bare version.

```sh
dev agent status                  # free space per volume: ok / warn / critical
dev agent plan [PATH...]          # id,size,path,status — status: safe | global | blocked: <why>
dev agent plan --status blocked   # why things are kept
dev agent plan --fields id,size,path,status,category,volume --limit 200 --full
dev agent clean <id>...           # delete ids from the last plan (valid plan.ttl_min = 30 min)
dev agent clean --safe [--path P] [--only C,..] [--skip C,..]  # fresh scan, delete every safe item
dev agent clean <id> --dry-run    # re-check only
```

Every id is re-checked right before its own deletion against a fresh snapshot of all processes (`lsof`; if that fails or times out, everything is refused), so an item is refused when:

- a process works inside it or has a file open in it, or it contains the working dir of `dev`'s caller or of a live Claude Code / Codex session;
- a tool that writes it runs in its project (`cargo` → `target/`, Gradle → `build/ .gradle/`, Node → `node_modules/ .next/ dist/`…) or something under it was written in the last 10 minutes;
- it is a worktree named in a recent agent transcript, or any worktree rule above applies (re-read from git; an orphaned checkout is refused once it holds anything besides build output). Removing a worktree deletes only its own `.git/worktrees/<name>` entry and then confirms its branch still exists;
- it is a Docker image/container prune (human-only; the build cache is allowed);
- it is a shared cache (`global`: Gradle, Cargo, npm, pnpm, Xcode archives…) and the disk is not critical, or a build tool runs (Node/Python/Java etc. count only inside a scanned project).

An id that is already gone is a no-op (exit 0); exit 1 when nothing could be deleted. Two ways to give agents this — you only need one:

- **Session hook (recommended)**: `dev install` (interactive) or `dev install --agent claude,codex,opencode --yes`. Adds a SessionStart hook that prints one line (`disk: ok 180GB free on / (21%); …`), a Claude Code hook that answers a failed command's `No space left on device`/ENOSPC (or such stderr from a command that succeeded, when a disk really is low) with what to run, an OpenCode plugin, and a ≤6-line block between `<!-- dev:begin -->` markers in `CLAUDE.md` / `AGENTS.md` / `GEMINI.md`. Idempotent, repairs the binary path after a reinstall, writes through dotfile symlinks; `--dry-run` previews, `--uninstall` removes everything. Codex runs new hooks only after you trust them. Cursor, Aider and Copilot get a snippet to paste.
- **Skill**: `npx skills add danielgomezrico/mdev-cli --skill dev` installs [skills/dev/SKILL.md](../skills/dev/SKILL.md), generated by `dev agent skill` (a test fails when it is stale).

## Configuration

`dev config` lists every setting with its value, default and source; `dev config set <key> <value>`, `get`, `unset`. File: `~/.config/dev/config.toml` (`$XDG_CONFIG_HOME`). Precedence: flag (`--warn`, `--critical` on `dev agent status` / `plan`) > env (`DEV_DISK_WARN_FREE`…) > file > default. A bad env value or file (e.g. critical above warn) is an error, never ignored.

- Disk level per volume — **warn**: free < `disk.warn_free` (20GB), or < `disk.warn_pct` (15%) while under `disk.warn_cap` (100GB); **critical**: free < `disk.critical_free` (5GB), or < `disk.critical_pct` (5%) while under `disk.critical_cap` (25GB). The caps keep big disks from warning forever.
- `worktree.active_hours` (24), `plan.ttl_min` (30), `plan.limit` (50).

## Requirements

- macOS or Linux. Xcode and iOS simulator items are macOS only; `xcrun simctl` is used when available.
- Optional tools enrich the scan when present: `git`, `docker`, `go`, `pgrep`, `plutil`. `lsof` and `ps` power the in-use checks of `dev agent`.

