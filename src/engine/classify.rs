//! What an AI agent may delete: every candidate becomes safe, global
//! (shared caches, only at critical disk level) or blocked with a reason.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::engine::activity::Activity;
use crate::engine::candidate::{display_path, Candidate, Category, Freed, Target, Tier};
use crate::engine::disk::{Level, Volume};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Status {
    Safe,
    Global,
    Blocked(String),
}

impl Status {
    pub fn text(&self) -> String {
        match self {
            Status::Safe => "safe".to_string(),
            Status::Global => "global".to_string(),
            Status::Blocked(r) => format!("blocked: {r}"),
        }
    }

    pub fn word(&self) -> &'static str {
        match self {
            Status::Safe => "safe",
            Status::Global => "global",
            Status::Blocked(_) => "blocked",
        }
    }

    fn rank(&self) -> u8 {
        match self {
            Status::Safe => 0,
            Status::Global => 1,
            Status::Blocked(_) => 2,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Item {
    pub id: String,
    pub status: Status,
    /// Device id of the volume this frees space on.
    pub device: Option<u64>,
    pub candidate: Candidate,
}

/// Letters only, so TOON never quotes an id as a number.
const ID_ALPHABET: &[u8] = b"abcdefghjkmnpqrstuvwxyz";

/// 8-letter FNV-1a of category + target: stable across scans, never from labels.
pub fn id_of(c: &Candidate) -> String {
    let key = format!("{}|{}", c.category.slug(), target_key(&c.target));
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in key.bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    let mut out = String::with_capacity(8);
    for _ in 0..8 {
        out.push(ID_ALPHABET[(h % ID_ALPHABET.len() as u64) as usize] as char);
        h /= ID_ALPHABET.len() as u64;
    }
    out
}

fn target_key(t: &Target) -> String {
    match t {
        // Worktree removals etc.: identity is the path, not the flags
        // (`--force` changes with status).
        Target::Action {
            freed: Freed::Paths(ps),
            exe,
            ..
        } if !ps.is_empty() => format!(
            "{exe} {}",
            ps.iter()
                .map(|p| p.display().to_string())
                .collect::<Vec<_>>()
                .join("|")
        ),
        Target::Path { path, .. } => path.display().to_string(),
        Target::Paths(ps) => ps
            .iter()
            .map(|p| p.display().to_string())
            .collect::<Vec<_>>()
            .join("|"),
        Target::Action { exe, args, cwd, .. } => format!(
            "{exe} {}{}",
            args.join(" "),
            cwd.as_ref()
                .map(|c| format!(" @{}", c.display()))
                .unwrap_or_default()
        ),
    }
}

/// Paths the candidate frees (removed paths, or the paths an action affects).
pub fn freed_paths(c: &Candidate) -> Vec<PathBuf> {
    c.target
        .sized_paths()
        .into_iter()
        .map(Path::to_path_buf)
        .collect()
}

pub fn is_docker_build_cache(c: &Candidate) -> bool {
    matches!(&c.target, Target::Action { exe, args, .. } if exe == "docker" && args.first().is_some_and(|a| a == "builder"))
}

pub fn is_worktree_removal(c: &Candidate) -> bool {
    c.category == Category::Worktrees
        && matches!(&c.target, Target::Action { exe, args, .. } if exe == "git" && args.iter().any(|a| a == "worktree"))
}

/// Status from scanner holds, live activity and tier.
pub fn classify(c: &Candidate, act: &Activity, projects: &[PathBuf]) -> Status {
    if let Some(h) = &c.hold {
        return Status::Blocked(h.clone());
    }
    if c.category == Category::Docker && !is_docker_build_cache(c) {
        return Status::Blocked("docker images and containers are human-only (`dev purge`)".into());
    }
    for p in freed_paths(c) {
        if let Some(r) = act.in_use(&p) {
            return Status::Blocked(r);
        }
        if c.category == Category::Worktrees && act.mentioned(&p) {
            return Status::Blocked("named in a recent agent session".into());
        }
        if c.category == Category::Projects {
            if let Some(root) = project_of(&p, projects) {
                if let Some(r) = act.build_running(root, Some(&p)) {
                    return Status::Blocked(r);
                }
            }
        }
    }
    if c.tier == Tier::Global {
        Status::Global
    } else {
        Status::Safe
    }
}

/// Longest project root containing `path`.
fn project_of<'a>(path: &Path, projects: &'a [PathBuf]) -> Option<&'a Path> {
    projects
        .iter()
        .filter(|r| path.starts_with(r))
        .max_by_key(|r| r.components().count())
        .map(PathBuf::as_path)
}

/// Global items need a critical disk on their volume (unless `--global` was
/// passed) and no build anywhere.
pub fn global_allowed(
    level: Level,
    allow_global: bool,
    act: &Activity,
    projects: &[PathBuf],
) -> Result<(), String> {
    if !allow_global && level < Level::Critical {
        return Err(
            "shared cache: agents may clean it only at critical disk level (or pass --global)"
                .into(),
        );
    }
    if let Some(b) = act.any_build(projects) {
        return Err(format!("shared cache: a build is running ({b})"));
    }
    Ok(())
}

pub fn device_of(c: &Candidate, home: &Path) -> Option<u64> {
    let paths = freed_paths(c);
    let probe = paths
        .iter()
        .find(|p| p.exists())
        .cloned()
        .unwrap_or_else(|| home.to_path_buf());
    crate::wrappers::sys::device_of(probe.ancestors().find(|p| p.exists()).unwrap_or(home))
}

/// What the agent sees in the `path` column.
pub fn shown_path(c: &Candidate, home: &Path) -> String {
    match &c.target {
        Target::Path { path, .. } => display_path(path, home),
        Target::Paths(ps) => match ps.as_slice() {
            [] => String::new(),
            [one] => display_path(one, home),
            [first, rest @ ..] => format!("{} (+{} more)", display_path(first, home), rest.len()),
        },
        Target::Action { .. } if is_worktree_removal(c) => freed_paths(c)
            .first()
            .map(|p| display_path(p, home))
            .unwrap_or_default(),
        Target::Action { .. } => c.target.command_line().unwrap_or_default(),
    }
}

/// Safe first, then global, then blocked; volumes under pressure first; big first.
pub fn rank(items: &mut [Item], levels: &HashMap<u64, Level>) {
    items.sort_by_key(|i| {
        let lvl = i
            .device
            .and_then(|d| levels.get(&d).copied())
            .unwrap_or(Level::Ok);
        (
            i.status.rank(),
            std::cmp::Reverse(lvl),
            std::cmp::Reverse(i.candidate.size.bytes()),
        )
    });
}

pub fn levels(volumes: &[Volume]) -> HashMap<u64, Level> {
    volumes.iter().map(|v| (v.device, v.level)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::activity::Proc;
    use crate::engine::candidate::Size;

    fn cand(cat: Category, path: &str, tier: Tier) -> Candidate {
        Candidate::new(
            cat,
            "g",
            path,
            Target::dir(PathBuf::from(path)),
            Size::Bytes(10),
            tier,
        )
    }

    fn idle() -> Activity {
        Activity {
            now: std::time::SystemTime::now(),
            ..Activity::default()
        }
    }

    #[test]
    fn ids_are_stable_short_and_ignore_labels() {
        let a = cand(Category::Projects, "/p/target", Tier::Local);
        let mut b = a.clone();
        b.label = "other (uncommitted changes)".into();
        assert_eq!(id_of(&a), id_of(&b));
        assert_eq!(id_of(&a).len(), 8);
        assert!(id_of(&a).chars().all(|c| c.is_ascii_lowercase()));
        let wt = |force: bool| {
            let mut args = vec!["-C", "/r", "worktree", "remove"];
            if force {
                args.push("--force");
            }
            args.push("/r/wt");
            Candidate::new(
                Category::Worktrees,
                "g",
                "w",
                Target::action("git", &args, None, Freed::Paths(vec!["/r/wt".into()])),
                Size::Skipped,
                Tier::Local,
            )
        };
        assert_eq!(
            id_of(&wt(false)),
            id_of(&wt(true)),
            "status flips keep the id"
        );
        assert_ne!(
            id_of(&a),
            id_of(&cand(Category::Projects, "/p/target2", Tier::Local))
        );
    }

    #[test]
    fn hold_blocks_and_tier_maps() {
        let projects = vec![];
        let c = cand(Category::Projects, "/nowhere/p/target", Tier::Local);
        assert_eq!(classify(&c, &idle(), &projects), Status::Safe);
        let g = cand(Category::PackageCaches, "/nowhere/.npm", Tier::Global);
        assert_eq!(classify(&g, &idle(), &projects), Status::Global);
        let h = c.clone().with_hold("uncommitted changes");
        assert_eq!(
            classify(&h, &idle(), &projects),
            Status::Blocked("uncommitted changes".into())
        );
    }

    #[test]
    fn multi_path_items_say_how_many_paths_they_remove() {
        let home = Path::new("/h");
        let mk = |ps: &[&str]| {
            Candidate::new(
                Category::AgentData,
                "g",
                "x",
                Target::Paths(ps.iter().map(PathBuf::from).collect()),
                Size::Unknown,
                Tier::Local,
            )
        };
        assert_eq!(shown_path(&mk(&["/h/a"]), home), "~/a");
        assert_eq!(
            shown_path(&mk(&["/h/a", "/h/b", "/h/c"]), home),
            "~/a (+2 more)"
        );
    }

    #[test]
    fn docker_only_build_cache_for_agents() {
        let mk = |args: &[&str]| {
            Candidate::new(
                Category::Docker,
                "d",
                "x",
                Target::action("docker", args, None, Freed::Reported),
                Size::Unknown,
                Tier::Local,
            )
        };
        assert_eq!(
            classify(&mk(&["builder", "prune", "-f"]), &idle(), &[]),
            Status::Safe
        );
        assert!(matches!(
            classify(&mk(&["image", "prune", "-af"]), &idle(), &[]),
            Status::Blocked(_)
        ));
    }

    #[test]
    fn process_inside_or_build_in_project_blocks() {
        let mut act = idle();
        act.procs.push(Proc {
            pid: 7,
            comm: "cargo".into(),
            cwd: Some("/nowhere/p".into()),
            ..Proc::default()
        });
        let projects = vec![PathBuf::from("/nowhere/p")];
        let c = cand(Category::Projects, "/nowhere/p/target", Tier::Local);
        assert!(classify(&c, &act, &projects)
            .text()
            .contains("build running: cargo"));
        let other = cand(Category::Projects, "/nowhere/q/target", Tier::Local);
        assert_eq!(
            classify(&other, &act, &[PathBuf::from("/nowhere/q")]),
            Status::Safe
        );
    }

    #[test]
    fn global_needs_critical_and_no_build() {
        assert!(global_allowed(Level::Warn, false, &idle(), &[]).is_err());
        assert!(global_allowed(Level::Warn, true, &idle(), &[]).is_ok());
        assert!(global_allowed(Level::Critical, false, &idle(), &[]).is_ok());
        let mut act = idle();
        act.procs.push(Proc {
            pid: 1,
            comm: "gradle".into(),
            cwd: Some("/x".into()),
            ..Proc::default()
        });
        assert!(global_allowed(Level::Critical, false, &act, &[])
            .unwrap_err()
            .contains("gradle"));
        assert!(global_allowed(Level::Warn, true, &act, &[])
            .unwrap_err()
            .contains("gradle"));
    }

    #[test]
    fn rank_orders_safe_pressure_size() {
        let mk = |id: &str, st: Status, dev: u64, size: u64| {
            let mut c = cand(Category::Projects, &format!("/n/{id}"), Tier::Local);
            c.size = Size::Bytes(size);
            Item {
                id: id.into(),
                status: st,
                device: Some(dev),
                candidate: c,
            }
        };
        let mut items = vec![
            mk("blocked", Status::Blocked("x".into()), 1, 999),
            mk("ok-big", Status::Safe, 1, 500),
            mk("warn-small", Status::Safe, 2, 10),
            mk("global", Status::Global, 2, 999),
        ];
        let levels: HashMap<u64, Level> = [(1, Level::Ok), (2, Level::Warn)].into();
        rank(&mut items, &levels);
        let ids: Vec<&str> = items.iter().map(|i| i.id.as_str()).collect();
        assert_eq!(ids, vec!["warn-small", "ok-big", "global", "blocked"]);
    }
}
