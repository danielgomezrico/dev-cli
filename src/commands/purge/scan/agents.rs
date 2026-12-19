//! What AI coding agents and AI-heavy editors leave behind: transcripts,
//! session rollouts, shell snapshots, debug logs, file history, editor logs
//! and caches. App internals, undocumented: every source is an allowlisted
//! folder whose *children* may go — settings, credentials, memory, skills and
//! plugins are never listed. Only entries untouched for `tmp_age` are listed,
//! and nothing a live Claude Code session wrote or names.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::activity::sessions::{claude_live, ClaudeLive};

use super::super::candidate::{display_path, Candidate, Category, Size, Target, Tier};
use super::temp::{is_protected_name, is_special, newest_mtime};
use super::{child_dirs, process_running, tier_unless_busy, ScanContext, Scanner};

pub struct AgentsScanner;

/// How a source folder is cut into items.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Unit {
    /// Old direct children, gathered into one item.
    Children,
    /// Claude Code `projects/<project>/<id>.jsonl` + `<id>/`, one item per
    /// project folder (its `memory/` and other files stay).
    ClaudeTranscripts,
    /// Codex `sessions/YYYY/MM/DD/rollout-*.jsonl`, one item per month.
    CodexRollouts,
}

/// Where a source's relative path starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Base {
    Home,
    /// `~/Library/Application Support` on macOS, `~/.config` elsewhere.
    AppSupport,
    /// `~/Library/Caches` on macOS, `~/.cache` elsewhere.
    UserCache,
}

#[derive(Debug, Clone)]
struct Source {
    /// Tree group: the tool that wrote it.
    app: &'static str,
    base: Base,
    rel: String,
    unit: Unit,
    tier: Tier,
    /// Process (pgrep ERE) that uses the data while running: `Global` then.
    busy: Option<&'static str>,
    /// Written by Claude Code: live-session protection applies.
    claude: bool,
}

const CLAUDE: &str = "Claude Code";

/// Editors sharing the VS Code layout: (tree group, folder, process).
const EDITORS: &[(&str, &str, &str)] = &[
    ("VS Code", "Code", "[V]isual Studio Code|/[c]ode( |$)"),
    ("Cursor", "Cursor", "[C]ursor\\.app|/[c]ursor( |$)"),
    ("Windsurf", "Windsurf", "[W]indsurf"),
];

fn sources() -> Vec<Source> {
    use Base::*;
    use Tier::*;
    use Unit::*;
    let src = |app, base, rel: &str, unit, tier, claude| Source {
        app,
        base,
        rel: rel.to_string(),
        unit,
        tier,
        busy: None,
        claude,
    };
    let mut out = vec![
        src(
            CLAUDE,
            Home,
            ".claude/projects",
            ClaudeTranscripts,
            Global,
            true,
        ),
        src(CLAUDE, Home, ".claude/file-history", Children, Global, true),
        src(
            CLAUDE,
            Home,
            ".claude/shell-snapshots",
            Children,
            Local,
            true,
        ),
        src(CLAUDE, Home, ".claude/session-env", Children, Local, true),
        src(CLAUDE, Home, ".claude/todos", Children, Local, true),
        src(CLAUDE, Home, ".claude/tasks", Children, Local, true),
        src(CLAUDE, Home, ".claude/debug", Children, Local, true),
        src(CLAUDE, Home, ".claude/paste-cache", Children, Local, true),
        src(CLAUDE, Home, ".claude/telemetry", Children, Local, true),
        src(CLAUDE, Home, ".claude/statsig", Children, Local, true),
        src(
            "Codex",
            Home,
            ".codex/sessions",
            CodexRollouts,
            Global,
            false,
        ),
        src("Codex", Home, ".codex/log", Children, Local, false),
        src(
            "Codex",
            Home,
            ".codex/shell_snapshots",
            Children,
            Local,
            false,
        ),
        src("Codex", Home, ".codex/tmp", Children, Local, false),
        src("Gemini CLI", Home, ".gemini/tmp", Children, Local, false),
        src(
            "Continue",
            Home,
            ".continue/sessions",
            Children,
            Global,
            false,
        ),
        src("Continue", Home, ".continue/index", Children, Global, false),
        src(
            "opencode",
            Home,
            ".local/share/opencode/log",
            Children,
            Local,
            false,
        ),
        src("Ollama", Home, ".ollama/logs", Children, Local, false),
        src("JetBrains", UserCache, "JetBrains", Children, Global, false),
    ];
    for (app, dir, process) in EDITORS {
        let at = |rel: &str| format!("{dir}/{rel}");
        out.push(src(app, AppSupport, &at("logs"), Children, Local, false));
        out.push(Source {
            busy: Some(process),
            ..src(app, AppSupport, &at("CachedData"), Children, Local, false)
        });
        out.push(src(
            app,
            AppSupport,
            &at("CachedExtensionVSIXs"),
            Children,
            Local,
            false,
        ));
        out.push(src(
            app,
            AppSupport,
            &at("Crashpad/completed"),
            Children,
            Local,
            false,
        ));
        out.push(src(
            app,
            AppSupport,
            &at("User/workspaceStorage"),
            Children,
            Global,
            false,
        ));
    }
    out
}

fn base_dir(home: &Path, base: Base) -> PathBuf {
    let mac = cfg!(target_os = "macos");
    match base {
        Base::Home => home.to_path_buf(),
        Base::AppSupport if mac => home.join("Library/Application Support"),
        Base::AppSupport => home.join(".config"),
        Base::UserCache if mac => home.join("Library/Caches"),
        Base::UserCache => home.join(".cache"),
    }
}

/// Which entries may be listed: age cutoff plus, for Claude Code, live
/// session ids and start.
struct Guard {
    cutoff: SystemTime,
    claude: ClaudeLive,
}

impl Guard {
    /// Newest mtime (`depth` levels) before the cutoff, and no live session
    /// named in `name` or started before it was last written.
    fn allows(&self, path: &Path, name: &str, depth: usize, claude: bool) -> bool {
        let Ok(meta) = std::fs::symlink_metadata(path) else {
            return false;
        };
        let ft = meta.file_type();
        if ft.is_symlink() || is_special(&ft) || is_protected_name(name) {
            return false;
        }
        let Some(newest) = newest_mtime(path, &meta, depth) else {
            return false;
        };
        let mut cutoff = self.cutoff;
        if claude {
            if self.claude.ids.iter().any(|id| name.contains(id.as_str())) {
                return false;
            }
            if let Some(since) = self.claude.since {
                cutoff = cutoff.min(since);
            }
        }
        newest < cutoff
    }
}

/// Levels below a listed entry whose mtimes count toward its age.
const AGE_DEPTH: usize = 3;

impl Scanner for AgentsScanner {
    fn category(&self) -> Category {
        Category::AgentData
    }

    fn scan(&self, ctx: &ScanContext) -> Vec<Candidate> {
        let guard = Guard {
            cutoff: ctx
                .now
                .checked_sub(ctx.tmp_age)
                .unwrap_or(SystemTime::UNIX_EPOCH),
            claude: claude_live(&ctx.home, &crate::sys::pid_alive),
        };
        let mut out = Vec::new();
        for s in sources() {
            let dir = base_dir(&ctx.home, s.base).join(&s.rel);
            if !dir.is_dir() || std::fs::symlink_metadata(&dir).is_ok_and(|m| m.is_symlink()) {
                continue;
            }
            ctx.note(format!("listing {}", display_path(&dir, &ctx.home)));
            let items = match s.unit {
                Unit::Children => vec![(dir.clone(), old_children(&dir, &guard, s.claude))],
                Unit::ClaudeTranscripts => claude_transcripts(&dir, &guard),
                Unit::CodexRollouts => codex_rollouts(&dir, &guard),
            };
            let tier = match s.busy {
                Some(p) if s.tier == Tier::Local => tier_unless_busy(process_running(ctx, p)),
                _ => s.tier,
            };
            for (at, paths) in items.into_iter().filter(|(_, p)| !p.is_empty()) {
                let n = paths.len();
                out.push(Candidate::new(
                    Category::AgentData,
                    s.app,
                    format!("{} ({n} old)", display_path(&at, &ctx.home)),
                    Target::Paths(paths),
                    Size::Unknown,
                    tier,
                ));
            }
        }
        out
    }
}

/// Direct children of `dir` the guard allows, sorted.
fn old_children(dir: &Path, guard: &Guard, claude: bool) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| guard.allows(p, n, AGE_DEPTH, claude))
        })
        .collect();
    out.sort();
    out
}

/// `8-4-4-4-12` hex: a Claude Code session id.
fn is_session_id(s: &str) -> bool {
    let parts: Vec<&str> = s.split('-').collect();
    parts.iter().map(|p| p.len()).eq([8, 4, 4, 4, 12])
        && parts
            .iter()
            .all(|p| p.chars().all(|c| c.is_ascii_hexdigit()))
}

/// Per project folder: old session transcripts and their sibling folders
/// (tool results, subagents). A session counts as old only when both are.
fn claude_transcripts(dir: &Path, guard: &Guard) -> Vec<(PathBuf, Vec<PathBuf>)> {
    child_dirs(dir)
        .into_iter()
        .map(|project| {
            let mut paths = Vec::new();
            for e in std::fs::read_dir(&project).into_iter().flatten().flatten() {
                let p = e.path();
                let Some(name) = p.file_name().and_then(|n| n.to_str()) else {
                    continue;
                };
                let Some(id) = name.strip_suffix(".jsonl") else {
                    continue;
                };
                if !is_session_id(id) || !guard.allows(&p, name, 0, true) {
                    continue;
                }
                let side = project.join(id);
                let side_exists = std::fs::symlink_metadata(&side).is_ok();
                if side_exists && !guard.allows(&side, id, AGE_DEPTH, true) {
                    continue;
                }
                paths.push(p);
                if side_exists {
                    paths.push(side);
                }
            }
            paths.sort();
            (project, paths)
        })
        .collect()
}

/// Old `rollout-*.jsonl` files, one group per `YYYY/MM`.
fn codex_rollouts(dir: &Path, guard: &Guard) -> Vec<(PathBuf, Vec<PathBuf>)> {
    let mut months: BTreeMap<PathBuf, Vec<PathBuf>> = BTreeMap::new();
    for year in child_dirs(dir) {
        for month in child_dirs(&year) {
            for day in child_dirs(&month) {
                for e in std::fs::read_dir(&day).into_iter().flatten().flatten() {
                    let p = e.path();
                    let Some(name) = p.file_name().and_then(|n| n.to_str()) else {
                        continue;
                    };
                    if name.starts_with("rollout-")
                        && name.ends_with(".jsonl")
                        && guard.allows(&p, name, 0, false)
                    {
                        months.entry(month.clone()).or_default().push(p);
                    }
                }
            }
        }
    }
    months
        .into_iter()
        .map(|(m, mut ps)| {
            ps.sort();
            (m, ps)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::super::test_support::{ctx, FakeRunner};
    use super::*;
    use crate::runner::RunResult;
    use std::fs;
    use std::time::Duration;
    use tempfile::TempDir;

    const ID: &str = "143c0de4-e94b-4820-80e1-490ed94ed1af";
    const ID2: &str = "0a0b0c0d-0000-1111-2222-333344445555";

    fn put(p: &Path) {
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, b"x").unwrap();
    }

    fn scan_at(home: &Path, now: SystemTime, runner: &FakeRunner) -> Vec<Candidate> {
        let roots: Vec<PathBuf> = vec![];
        let mut c = ctx(&roots, &[], home, vec![], runner);
        c.now = now;
        AgentsScanner.scan(&c)
    }

    fn later() -> SystemTime {
        SystemTime::now() + Duration::from_secs(10 * 24 * 3600)
    }

    fn paths(c: &Candidate, home: &Path) -> Vec<String> {
        c.target
            .removed_paths()
            .iter()
            .map(|p| display_path(p, home))
            .collect()
    }

    fn find<'a>(found: &'a [Candidate], prefix: &str) -> Option<&'a Candidate> {
        found.iter().find(|c| c.label.starts_with(prefix))
    }

    #[test]
    fn nothing_recent_is_listed() {
        let tmp = TempDir::new().unwrap();
        let h = tmp.path();
        put(&h.join(".claude/shell-snapshots/snap.sh"));
        put(&h.join(".codex/log/codex-tui.log"));
        let runner = FakeRunner::new(&[]);
        assert!(scan_at(h, SystemTime::now(), &runner).is_empty());
        assert_eq!(scan_at(h, later(), &runner).len(), 2);
    }

    #[test]
    fn claude_transcripts_take_sidecar_and_keep_memory() {
        let tmp = TempDir::new().unwrap();
        let h = tmp.path();
        let proj = h.join(".claude/projects/-repo");
        put(&proj.join(format!("{ID}.jsonl")));
        put(&proj.join(ID).join("tool-results/a.txt"));
        put(&proj.join(format!("{ID2}.jsonl")));
        put(&proj.join("memory/MEMORY.md"));
        put(&proj.join("notes.jsonl"));
        let runner = FakeRunner::new(&[]);

        let found = scan_at(h, later(), &runner);
        let c = find(&found, "~/.claude/projects/-repo").unwrap();
        assert_eq!(c.tier, Tier::Global);
        assert_eq!(c.group, CLAUDE);
        assert_eq!(
            paths(c, h),
            vec![
                format!("~/.claude/projects/-repo/{ID2}.jsonl"),
                format!("~/.claude/projects/-repo/{ID}"),
                format!("~/.claude/projects/-repo/{ID}.jsonl"),
            ]
        );
        assert!(c.label.ends_with("(3 old)"));
    }

    #[test]
    fn live_claude_session_is_protected() {
        let tmp = TempDir::new().unwrap();
        let h = tmp.path();
        let me = std::process::id();
        let proj = h.join(".claude/projects/-repo");
        put(&proj.join(format!("{ID}.jsonl")));
        put(&h.join(format!(".claude/todos/{ID}-agent-{ID}.json")));
        put(&h.join(format!(".claude/todos/{ID2}-agent-{ID2}.json")));
        put(&h.join(".claude/shell-snapshots/snap.sh"));
        put(&h.join(".codex/log/codex-tui.log"));
        // Started before every file above was written: guards all of Claude's.
        put(&h.join(".claude/sessions/1.json"));
        fs::write(
            h.join(".claude/sessions/1.json"),
            format!(r#"{{"pid":{me},"sessionId":"{ID}","startedAt":0}}"#),
        )
        .unwrap();
        let runner = FakeRunner::new(&[]);
        let found = scan_at(h, later(), &runner);
        assert!(found.iter().all(|c| c.group != CLAUDE), "{found:?}");
        assert!(find(&found, "~/.codex/log").is_some());
    }

    #[test]
    fn live_session_started_late_still_hides_its_own_files() {
        let tmp = TempDir::new().unwrap();
        let h = tmp.path();
        let me = std::process::id();
        put(&h.join(format!(".claude/todos/{ID}-agent-{ID}.json")));
        put(&h.join(format!(".claude/todos/{ID2}-agent-{ID2}.json")));
        let far = later()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap()
            .as_millis();
        put(&h.join(".claude/sessions/1.json"));
        fs::write(
            h.join(".claude/sessions/1.json"),
            format!(r#"{{"pid":{me},"sessionId":"{ID}","startedAt":{far}}}"#),
        )
        .unwrap();
        let runner = FakeRunner::new(&[]);
        let found = scan_at(h, later() + Duration::from_secs(1), &runner);
        let c = find(&found, "~/.claude/todos").unwrap();
        assert_eq!(
            paths(c, h),
            vec![format!("~/.claude/todos/{ID2}-agent-{ID2}.json")]
        );
    }

    #[test]
    fn dead_session_does_not_protect() {
        let tmp = TempDir::new().unwrap();
        let h = tmp.path();
        put(&h.join(format!(".claude/todos/{ID}-agent-{ID}.json")));
        put(&h.join(".claude/sessions/1.json"));
        fs::write(
            h.join(".claude/sessions/1.json"),
            format!(r#"{{"pid":2147483000,"sessionId":"{ID}","startedAt":0}}"#),
        )
        .unwrap();
        let runner = FakeRunner::new(&[]);
        assert!(find(&scan_at(h, later(), &runner), "~/.claude/todos").is_some());
    }

    #[test]
    fn never_lists_config_memory_or_credentials() {
        let tmp = TempDir::new().unwrap();
        let h = tmp.path();
        for f in [
            ".claude/settings.json",
            ".claude/CLAUDE.md",
            ".claude/history.jsonl",
            ".claude/skills/x/SKILL.md",
            ".claude/plugins/p/plugin.json",
            ".claude/agents/a.md",
            ".claude/projects/-repo/memory/MEMORY.md",
            ".codex/auth.json",
            ".codex/config.toml",
            ".codex/history.jsonl",
            ".codex/memories/m.md",
            ".gemini/settings.json",
        ] {
            put(&h.join(f));
        }
        let runner = FakeRunner::new(&[]);
        assert!(scan_at(h, later(), &runner).is_empty());
    }

    #[test]
    fn codex_rollouts_grouped_per_month() {
        let tmp = TempDir::new().unwrap();
        let h = tmp.path();
        let s = h.join(".codex/sessions");
        put(&s.join("2026/02/03/rollout-a.jsonl"));
        put(&s.join("2026/02/09/rollout-b.jsonl"));
        put(&s.join("2026/03/01/rollout-c.jsonl"));
        put(&s.join("2026/03/01/other.txt"));
        let runner = FakeRunner::new(&[]);
        let found = scan_at(h, later(), &runner);
        let labels: Vec<&str> = found.iter().map(|c| c.label.as_str()).collect();
        assert_eq!(
            labels,
            vec![
                "~/.codex/sessions/2026/02 (2 old)",
                "~/.codex/sessions/2026/03 (1 old)"
            ]
        );
        assert!(found.iter().all(|c| c.tier == Tier::Global));
    }

    #[test]
    fn editor_cache_is_global_while_editor_runs() {
        let tmp = TempDir::new().unwrap();
        let h = tmp.path();
        let code = base_dir(h, Base::AppSupport).join("Code");
        put(&code.join("CachedData/abc123/x.code"));
        put(&code.join("logs/20260101T000000/main.log"));
        let idle =
            FakeRunner::new(&["pgrep"]).respond("pgrep", RunResult::failure(1, String::new()));
        let found = scan_at(h, later(), &idle);
        assert!(found.iter().all(|c| c.tier == Tier::Local), "{found:?}");
        assert_eq!(found.len(), 2);

        let busy = FakeRunner::new(&["pgrep"]).respond("pgrep", RunResult::success("1\n".into()));
        let found = scan_at(h, later(), &busy);
        let cached = found
            .iter()
            .find(|c| c.label.contains("CachedData"))
            .unwrap();
        assert_eq!(cached.tier, Tier::Global);
        let logs = found.iter().find(|c| c.label.contains("logs")).unwrap();
        assert_eq!(logs.tier, Tier::Local);
    }

    #[test]
    fn symlinked_source_and_children_are_skipped() {
        let tmp = TempDir::new().unwrap();
        let h = tmp.path();
        let outside = TempDir::new().unwrap();
        put(&outside.path().join("victim.txt"));
        fs::create_dir_all(h.join(".claude")).unwrap();
        std::os::unix::fs::symlink(outside.path(), h.join(".claude/debug")).unwrap();
        fs::create_dir_all(h.join(".codex/log")).unwrap();
        std::os::unix::fs::symlink(
            outside.path().join("victim.txt"),
            h.join(".codex/log/link.log"),
        )
        .unwrap();
        let runner = FakeRunner::new(&[]);
        assert!(scan_at(h, later(), &runner).is_empty());
    }

    #[test]
    fn many_snapshots_make_one_item_and_scale_linearly() {
        let time = |n: usize| {
            let tmp = TempDir::new().unwrap();
            let h = tmp.path();
            let dir = h.join(".claude/shell-snapshots");
            fs::create_dir_all(&dir).unwrap();
            for i in 0..n {
                fs::write(dir.join(format!("snapshot-bash-{i}.sh")), b"x").unwrap();
            }
            let runner = FakeRunner::new(&[]);
            (0..3)
                .map(|_| {
                    let t = std::time::Instant::now();
                    let found = scan_at(h, later(), &runner);
                    assert_eq!(found.len(), 1);
                    assert_eq!(found[0].target.removed_paths().len(), n);
                    t.elapsed()
                })
                .min()
                .unwrap()
        };
        let small = time(2_000);
        let big = time(20_000);
        assert!(
            big < small * 30 + Duration::from_millis(50),
            "2k: {small:?}, 20k: {big:?}"
        );
    }

    mod props {
        use super::*;
        use proptest::prelude::*;

        const DIRS: &[&str] = &[
            ".claude",
            ".claude/projects/-r",
            ".claude/projects/-r/memory",
            ".claude/todos",
            ".claude/debug",
            ".codex",
            ".codex/log",
            ".codex/sessions/2026/01/02",
            ".gemini",
            ".gemini/tmp",
        ];

        fn name() -> impl Strategy<Value = String> {
            prop_oneof![
                Just(format!("{ID}.jsonl")),
                Just(format!("{ID}-agent-x.json")),
                Just(format!("{ID2}.jsonl")),
                Just("rollout-1.jsonl".to_string()),
                Just("settings.json".to_string()),
                Just("state.lock".to_string()),
                Just("MEMORY.md".to_string()),
                "[a-z]{1,6}(\\.log)?",
            ]
        }

        proptest! {
            #![proptest_config(ProptestConfig::with_cases(64))]
            /// Whatever the layout: listed paths sit inside an allowlisted
            /// source, never in memory/, never a lock, never the live session.
            #[test]
            fn listed_paths_stay_inside_sources(
                files in proptest::collection::vec((0..DIRS.len(), name()), 1..20)
            ) {
                let tmp = TempDir::new().unwrap();
                let h = tmp.path();
                for (d, n) in &files {
                    let p = h.join(DIRS[*d]).join(n);
                    // Name clashes (a file where a dir must go) are just skipped.
                    let _ = fs::create_dir_all(p.parent().unwrap())
                        .and_then(|_| fs::write(&p, b"x"));
                }
                fs::create_dir_all(h.join(".claude/sessions")).unwrap();
                let far = later().duration_since(SystemTime::UNIX_EPOCH).unwrap().as_millis();
                fs::write(
                    h.join(".claude/sessions/1.json"),
                    format!(r#"{{"pid":{},"sessionId":"{ID}","startedAt":{far}}}"#, std::process::id()),
                ).unwrap();
                let runner = FakeRunner::new(&[]);
                let roots: Vec<PathBuf> = sources()
                    .iter()
                    .map(|s| base_dir(h, s.base).join(&s.rel))
                    .collect();
                for c in scan_at(h, later() + Duration::from_secs(1), &runner) {
                    for p in c.target.removed_paths() {
                        let s = p.display().to_string();
                        prop_assert!(roots.iter().any(|r| p.starts_with(r) && p != r), "{s}");
                        prop_assert!(!s.contains("/memory"), "{s}");
                        prop_assert!(!(s.contains("/.claude/") && s.contains(ID)), "{s}");
                        prop_assert!(!s.contains("lock"), "{s}");
                    }
                }
            }
        }
    }

    #[test]
    fn session_id_shape() {
        assert!(is_session_id(ID));
        assert!(!is_session_id("agent-1234"));
        assert!(!is_session_id("143c0de4-e94b-4820-80e1-490ed94ed1aZ"));
        assert!(!is_session_id("memory"));
    }
}
