use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::engine::closed_sessions;
use crate::engine::scan_types::{
    child_dirs, process_running, tier_unless_busy, ScanContext, Scanner,
};
use crate::engine::sessions::{claude_live, ClaudeLive};
use crate::wrappers::{fs, sys};

use super::super::candidate::{display_path, Candidate, Category, Size, Target, Tier};
use super::agents_sources::{base_dir, sources, Unit};
use super::temp::{is_protected_name, newest_mtime};

pub struct AgentsScanner;

struct Guard {
    cutoff: SystemTime,
    claude: ClaudeLive,
}

impl Guard {
    fn allows(&self, path: &Path, name: &str, depth: usize, claude: bool) -> bool {
        let Ok(meta) = fs::symlink_metadata(path) else {
            return false;
        };
        if meta.file_type().is_symlink() || fs::is_special_file(&meta) || is_protected_name(name) {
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

    fn allows_transcript(&self, path: &Path, name: &str, depth: usize) -> bool {
        let Ok(meta) = fs::symlink_metadata(path) else {
            return false;
        };
        if meta.file_type().is_symlink() || fs::is_special_file(&meta) || is_protected_name(name) {
            return false;
        }
        if self.claude.ids.iter().any(|id| name.contains(id.as_str())) {
            return false;
        }
        let Some(newest) = newest_mtime(path, &meta, depth) else {
            return false;
        };
        let mut cutoff = self.cutoff;
        if self.claude.unnamed_live {
            if let Some(since) = self.claude.since {
                cutoff = cutoff.min(since);
            }
        }
        newest < cutoff
    }
}

const AGE_DEPTH: usize = 4;

impl Scanner for AgentsScanner {
    fn category(&self) -> Category {
        Category::AgentData
    }

    fn scan(&self, ctx: &ScanContext) -> Vec<Candidate> {
        let mut claude = claude_live(&ctx.home, &sys::pid_alive);
        claude.ids.extend(
            closed_sessions::read(&ctx.cache_dir, ctx.now)
                .into_iter()
                .map(|s| s.id),
        );
        let guard = Guard {
            cutoff: ctx
                .now
                .checked_sub(ctx.tmp_age)
                .unwrap_or(SystemTime::UNIX_EPOCH),
            claude,
        };
        let mut out = Vec::new();
        for s in sources() {
            let dir = base_dir(&ctx.home, s.base).join(&s.rel);
            if !dir.is_dir() || fs::symlink_metadata(&dir).is_ok_and(|m| m.is_symlink()) {
                continue;
            }
            ctx.note(format!("listing {}", display_path(&dir, &ctx.home)));
            let is_cache = s.unit == Unit::CacheChildren;
            let items = match s.unit {
                Unit::Children => vec![(dir.clone(), old_children(&dir, &guard, s.claude))],
                Unit::CacheChildren => vec![(dir.clone(), cache_children(&dir))],
                Unit::ClaudeTranscripts => claude_transcripts(&dir, &guard),
                Unit::CodexRollouts => codex_rollouts(&dir, &guard),
            };
            let tier = match s.busy {
                Some(p) if s.tier == Tier::Local => tier_unless_busy(process_running(ctx, p)),
                _ => s.tier,
            };
            for (at, paths) in items.into_iter().filter(|(_, p)| !p.is_empty()) {
                let n = paths.len();
                let unit_note = if is_cache {
                    format!("{n} item{}", if n == 1 { "" } else { "s" })
                } else {
                    format!("{n} old")
                };
                out.push(Candidate::new(
                    Category::AgentData,
                    s.app,
                    format!("{} ({unit_note})", display_path(&at, &ctx.home)),
                    Target::Paths(paths),
                    Size::Unknown,
                    tier,
                ));
            }
        }
        out.extend(super::jetbrains::scan(ctx));
        out
    }
}

fn cache_children(dir: &Path) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            let Some(name) = p.file_name().and_then(|n| n.to_str()) else {
                return false;
            };
            let Ok(meta) = fs::symlink_metadata(p) else {
                return false;
            };
            !meta.file_type().is_symlink()
                && !fs::is_special_file(&meta)
                && !is_protected_name(name)
        })
        .collect();
    out.sort();
    out
}

fn old_children(dir: &Path, guard: &Guard, claude: bool) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = fs::read_dir(dir)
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

fn is_session_id(s: &str) -> bool {
    let parts: Vec<&str> = s.split('-').collect();
    parts.iter().map(|p| p.len()).eq([8, 4, 4, 4, 12])
        && parts
            .iter()
            .all(|p| p.chars().all(|c| c.is_ascii_hexdigit()))
}

fn claude_transcripts(dir: &Path, guard: &Guard) -> Vec<(PathBuf, Vec<PathBuf>)> {
    child_dirs(dir)
        .into_iter()
        .map(|project| {
            let mut paths = Vec::new();
            let mut claimed_dirs = HashSet::new();
            for e in fs::read_dir(&project).into_iter().flatten().flatten() {
                let p = e.path();
                let Some(name) = p.file_name().and_then(|n| n.to_str()) else {
                    continue;
                };
                if let Some(id) = name.strip_suffix(".jsonl") {
                    let is_subagent = id.starts_with("agent-")
                        && id.len() > 6
                        && id[6..]
                            .chars()
                            .all(|c| c.is_ascii_alphanumeric() || c == '-');
                    if (!is_session_id(id) && !is_subagent) || !guard.allows_transcript(&p, name, 0)
                    {
                        continue;
                    }
                    let side = project.join(id);
                    let side_exists = fs::symlink_metadata(&side).is_ok();
                    if side_exists && !guard.allows_transcript(&side, id, AGE_DEPTH) {
                        continue;
                    }
                    paths.push(p);
                    if side_exists {
                        claimed_dirs.insert(side.clone());
                        paths.push(side);
                    }
                }
            }
            for d in child_dirs(&project) {
                if claimed_dirs.contains(&d) {
                    continue;
                }
                let Some(name) = d.file_name().and_then(|n| n.to_str()) else {
                    continue;
                };
                if is_session_id(name)
                    && fs::symlink_metadata(&project.join(format!("{name}.jsonl"))).is_err()
                    && guard.allows_transcript(&d, name, AGE_DEPTH)
                {
                    paths.push(d);
                }
            }
            paths.sort();
            (project, paths)
        })
        .collect()
}

fn is_four_digits(s: &str) -> bool {
    s.len() == 4 && s.chars().all(|c| c.is_ascii_digit())
}

fn codex_rollouts(dir: &Path, guard: &Guard) -> Vec<(PathBuf, Vec<PathBuf>)> {
    let mut months: BTreeMap<PathBuf, Vec<PathBuf>> = BTreeMap::new();
    let mut flat: Vec<PathBuf> = Vec::new();
    for e in fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = e.path();
        let Some(name) = p.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        let is_year_dir = is_four_digits(name)
            && fs::symlink_metadata(&p).is_ok_and(|m| m.is_dir() && !m.file_type().is_symlink());
        if is_year_dir {
            for month in child_dirs(&p) {
                for day in child_dirs(&month) {
                    for de in fs::read_dir(&day).into_iter().flatten().flatten() {
                        let dp = de.path();
                        let Some(dn) = dp.file_name().and_then(|n| n.to_str()) else {
                            continue;
                        };
                        if dn.ends_with(".jsonl") && guard.allows(&dp, dn, 0, false) {
                            months.entry(month.clone()).or_default().push(dp);
                        }
                    }
                }
            }
        } else {
            let is_jsonl = name.ends_with(".jsonl");
            let is_dir =
                fs::symlink_metadata(&p).is_ok_and(|m| m.is_dir() && !m.file_type().is_symlink());
            if (is_jsonl || is_dir) && guard.allows(&p, name, AGE_DEPTH, false) {
                flat.push(p);
            }
        }
    }
    let mut out: Vec<(PathBuf, Vec<PathBuf>)> = Vec::new();
    if !flat.is_empty() {
        flat.sort();
        out.push((dir.to_path_buf(), flat));
    }
    out.extend(months.into_iter().map(|(m, mut ps)| {
        ps.sort();
        (m, ps)
    }));
    out
}

#[cfg(test)]
mod tests {
    use super::super::agents_sources::{Base, CLAUDE};
    use super::*;
    use crate::engine::scan_types::test_support::{ctx, FakeRunner};
    use crate::wrappers::env::process_id;
    use crate::wrappers::process::RunResult;
    use crate::wrappers::test_support::{prop::*, TempSandbox};
    use std::time::Duration;

    const ID: &str = "143c0de4-e94b-4820-80e1-490ed94ed1af";
    const ID2: &str = "0a0b0c0d-0000-1111-2222-333344445555";

    fn put(p: &Path) {
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write_string(p, b"x").unwrap();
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
    fn age_cutoff_transcripts_and_live_session_protection() {
        let tmp = TempSandbox::new();
        let h = tmp.path();
        put(&h.join(".claude/shell-snapshots/snap.sh"));
        put(&h.join(".codex/log/codex-tui.log"));
        let runner = FakeRunner::new(&[]);
        assert!(scan_at(h, SystemTime::now(), &runner).is_empty());
        assert_eq!(scan_at(h, later(), &runner).len(), 2);

        let tr = TempSandbox::new();
        let proj = tr.path().join(".claude/projects/-repo");
        put(&proj.join(format!("{ID}.jsonl")));
        put(&proj.join(ID).join("tool-results/a.txt"));
        put(&proj.join(format!("{ID2}.jsonl")));
        put(&proj.join("memory/MEMORY.md"));
        put(&proj.join("notes.jsonl"));
        let tr_found = scan_at(tr.path(), later(), &runner);
        let c = find(&tr_found, "~/.claude/projects/-repo").unwrap();
        assert_eq!(c.tier, Tier::Global);
        assert_eq!(c.group, CLAUDE);
        assert_eq!(c.target.removed_paths().len(), 3);

        let live = TempSandbox::new();
        let me = process_id();
        put(&live
            .path()
            .join(format!(".claude/projects/-repo/{ID}.jsonl")));
        put(&live
            .path()
            .join(format!(".claude/projects/-repo/{ID2}.jsonl")));
        put(&live
            .path()
            .join(".claude/projects/-repo/agent-a1b2c3.jsonl"));
        put(&live
            .path()
            .join(format!(".claude/todos/{ID}-agent-{ID}.json")));
        put(&live
            .path()
            .join(format!(".claude/todos/{ID2}-agent-{ID2}.json")));
        put(&live.path().join(".claude/sessions/1.json"));
        fs::write_string(
            &live.path().join(".claude/sessions/1.json"),
            format!(r#"{{"pid":{me},"sessionId":"{ID}","startedAt":0}}"#),
        )
        .unwrap();
        let live_found = scan_at(live.path(), later(), &runner);
        assert!(find(&live_found, "~/.claude/todos").is_none());
        let tr_live = find(&live_found, "~/.claude/projects/-repo").unwrap();
        assert_eq!(
            paths(tr_live, live.path()),
            vec![
                format!("~/.claude/projects/-repo/{ID2}.jsonl"),
                "~/.claude/projects/-repo/agent-a1b2c3.jsonl".to_string(),
            ]
        );
    }

    #[test]
    fn transcript_of_a_session_that_dev_closed_is_kept() {
        let tmp = TempSandbox::new();
        let h = tmp.path();
        for id in [ID, ID2] {
            put(&h.join(format!(".claude/projects/-repo/{id}.jsonl")));
        }
        let closed = closed_sessions::ClosedSession {
            id: ID.into(),
            cwd: "/repo".into(),
        };
        closed_sessions::add(&h.join(".cache/dev"), later(), &[closed]).unwrap();
        let found = scan_at(h, later(), &FakeRunner::new(&[]));
        assert_eq!(
            paths(&found[0], h),
            vec![format!("~/.claude/projects/-repo/{ID2}.jsonl")]
        );
    }

    #[test]
    fn late_and_dead_sessions_protected_configs_codex_editors_and_symlinks() {
        let runner = FakeRunner::new(&[]);
        let me = process_id();
        let late = TempSandbox::new();
        put(&late
            .path()
            .join(format!(".claude/todos/{ID}-agent-{ID}.json")));
        put(&late
            .path()
            .join(format!(".claude/todos/{ID2}-agent-{ID2}.json")));
        let far = later()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap()
            .as_millis();
        put(&late.path().join(".claude/sessions/1.json"));
        fs::write_string(
            &late.path().join(".claude/sessions/1.json"),
            format!(r#"{{"pid":{me},"sessionId":"{ID}","startedAt":{far}}}"#),
        )
        .unwrap();
        let late_found = scan_at(late.path(), later() + Duration::from_secs(1), &runner);
        assert_eq!(
            paths(find(&late_found, "~/.claude/todos").unwrap(), late.path()),
            vec![format!("~/.claude/todos/{ID2}-agent-{ID2}.json")]
        );

        let dead = TempSandbox::new();
        put(&dead
            .path()
            .join(format!(".claude/todos/{ID}-agent-{ID}.json")));
        put(&dead.path().join(".claude/sessions/1.json"));
        fs::write_string(
            &dead.path().join(".claude/sessions/1.json"),
            format!(r#"{{"pid":2147483000,"sessionId":"{ID}","startedAt":0}}"#),
        )
        .unwrap();
        assert!(find(&scan_at(dead.path(), later(), &runner), "~/.claude/todos").is_some());

        let safe = TempSandbox::new();
        for f in [
            ".claude/settings.json",
            ".claude/CLAUDE.md",
            ".claude/skills/x/SKILL.md",
            ".claude/projects/-repo/memory/MEMORY.md",
            ".codex/auth.json",
            ".gemini/settings.json",
        ] {
            put(&safe.path().join(f));
        }
        assert!(scan_at(safe.path(), later(), &runner).is_empty());

        let codex = TempSandbox::new();
        put(&codex
            .path()
            .join(".codex/sessions/2026/02/03/rollout-a.jsonl"));
        put(&codex
            .path()
            .join(".codex/sessions/2026/03/01/rollout-c.jsonl"));
        assert_eq!(scan_at(codex.path(), later(), &runner).len(), 2);

        let ed = TempSandbox::new();
        let code = base_dir(ed.path(), Base::AppSupport).join("Code");
        put(&code.join("CachedData/abc123/x.code"));
        put(&code.join("logs/20260101T000000/main.log"));
        let busy = FakeRunner::new(&["pgrep"]).respond("pgrep", RunResult::success("1\n".into()));
        let ed_found = scan_at(ed.path(), later(), &busy);
        assert_eq!(
            ed_found
                .iter()
                .find(|c| c.label.contains("CachedData"))
                .unwrap()
                .tier,
            Tier::Global
        );

        #[cfg(unix)]
        {
            let (sym, outside) = (TempSandbox::new(), TempSandbox::new());
            put(&outside.path().join("victim.txt"));
            fs::create_dir_all(&sym.path().join(".claude")).unwrap();
            fs::unix_symlink(outside.path(), &sym.path().join(".claude/debug")).unwrap();
            assert!(scan_at(sym.path(), later(), &runner).is_empty());
        }
    }

    #[test]
    fn snapshots_scale_linearly_and_desktop_grok_gemini_sources_scan() {
        assert!(is_session_id(ID) && !is_session_id("agent-1234"));
        let time = |n: usize| {
            let tmp = TempSandbox::new();
            let dir = tmp.path().join(".claude/shell-snapshots");
            fs::create_dir_all(&dir).unwrap();
            for i in 0..n {
                fs::write_string(&dir.join(format!("snapshot-bash-{i}.sh")), b"x").unwrap();
            }
            let runner = FakeRunner::new(&[]);
            let before = crate::wrappers::test_support::thread_cpu_time();
            let found = scan_at(tmp.path(), later(), &runner);
            assert_eq!(found.len(), 1);
            assert_eq!(found[0].target.removed_paths().len(), n);
            crate::wrappers::test_support::thread_cpu_time().saturating_sub(before)
        };
        let small = time(100);
        let big = time(1_000);
        assert!(big < small * 30 + Duration::from_millis(50));

        let tmp = TempSandbox::new();
        let h = tmp.path();
        let claude_desk = base_dir(h, Base::AppSupport).join("Claude");
        put(&claude_desk.join("vm_bundles/cowork.img"));
        put(&claude_desk.join("Cache.noindex/data_0"));
        put(&claude_desk.join("local-agent-mode-sessions/sess-1/transcript.json"));
        put(&h.join(".grok/sessions/s1.jsonl"));
        put(&h.join(".codex/.tmp/work"));
        put(&h.join(".cache/codex-runtimes/rt-1/rootfs"));
        put(&h.join(".gemini/antigravity/brain/conv-1/plan.md"));
        put(&h.join(".gemini/antigravity-cli/brain/conv-2/notes.md"));
        let idle =
            FakeRunner::new(&["pgrep"]).respond("pgrep", RunResult::failure(1, String::new()));
        let now_found = scan_at(h, SystemTime::now(), &idle);
        assert!(now_found
            .iter()
            .any(|c| c.label.contains("vm_bundles") && c.tier == Tier::Global));
        assert!(now_found
            .iter()
            .any(|c| c.label.contains("Cache.noindex") && c.tier == Tier::Local));
        let old_found = scan_at(h, later(), &idle);
        assert!(old_found
            .iter()
            .any(|c| c.label.contains(".gemini/antigravity-cli/brain")));
    }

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

    fn gen_name() -> impl Strategy<Value = String> {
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
        #![proptest_config(ProptestConfig::with_cases(24))]
        #[test]
        fn listed_paths_stay_inside_sources(
            files in collection::vec((0..DIRS.len(), gen_name()), 1..12)
        ) {
            let tmp = TempSandbox::new();
            let h = tmp.path();
            for (d, n) in &files {
                let p = h.join(DIRS[*d]).join(n);
                let _ = fs::create_dir_all(p.parent().unwrap())
                    .and_then(|_| fs::write_string(&p, b"x"));
            }
            fs::create_dir_all(&h.join(".claude/sessions")).unwrap();
            let far = later().duration_since(SystemTime::UNIX_EPOCH).unwrap().as_millis();
            fs::write_string(
                &h.join(".claude/sessions/1.json"),
                format!(r#"{{"pid":{},"sessionId":"{ID}","startedAt":{far}}}"#, process_id()),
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
