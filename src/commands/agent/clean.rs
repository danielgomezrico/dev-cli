use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::engine::agent_clean::{delete_one, log_clean_entry, remove_worktree};
pub use crate::engine::agent_clean::{recheck, CleanRow, Ctx, Verdict};
use crate::engine::agent_service::{
    disk_table, home_dir, load_config, path_exists, self_pid, watched_volumes, CmdRunner,
};
use crate::engine::candidate::{Category, Size};
use crate::engine::classify::{self, Item, Status};
use crate::engine::deletion_log::{self, DeletionLog};
use crate::engine::disk::Level;
use crate::engine::fs_size::{compact_size, dir_size, SizeMode};
use crate::engine::output::{self, Doc, JsonVal};
use crate::engine::plan_cache::{self as cache, Loaded};
use crate::engine::safety::SafetyCtx;
use crate::engine::scan;

#[derive(Debug, Clone, Default)]
pub struct CleanArgs {
    pub ids: Vec<String>,
    pub safe: bool,
    pub path: Vec<PathBuf>,
    pub only: Vec<Category>,
    pub skip: Vec<Category>,
    pub global: bool,
    pub dry_run: bool,
}

struct CleanRunEnv<'a> {
    cfg: &'a crate::engine::config::Config,
    cache_dir: &'a Path,
    roots: &'a [PathBuf],
    projects: &'a [PathBuf],
    runner: &'a (dyn CmdRunner + Sync),
    log: &'a Option<DeletionLog>,
}

pub fn run(a: &CleanArgs, runner: &(dyn CmdRunner + Sync)) -> i32 {
    if let Err(code) = validate_clean_args(a) {
        return code;
    }
    let cfg = match load_config(None, None) {
        Ok(c) => c,
        Err(code) => return code,
    };
    let cache_dir = crate::engine::trash::cache_dir();
    let _lock = match acquire_clean_lock(&cache_dir, a) {
        Ok(l) => l,
        Err(code) => return code,
    };
    crate::engine::trash::sweep(&cache_dir);
    let log = (!a.dry_run).then(|| deletion_log::open_in(&cache_dir, "agent-clean"));

    let mut rows: Vec<CleanRow> = Vec::new();
    let selected = match select_items_to_clean(a, &cfg, &cache_dir, runner, &mut rows) {
        Ok(found) => found,
        Err(code) => return code,
    };
    let env = CleanRunEnv {
        cfg: &cfg,
        cache_dir: &cache_dir,
        roots: &selected.roots,
        projects: &selected.projects,
        runner,
        log: &log,
    };
    execute_chosen_items(a, &env, selected.chosen, &mut rows);
    let log_path = log.as_ref().map(|l| l.path().to_path_buf());
    let log_error = log.and_then(DeletionLog::finish);
    finish_clean_report(a, &cfg, &selected.roots, rows, log_path, log_error)
}

fn validate_clean_args(a: &CleanArgs) -> Result<(), i32> {
    if a.ids.is_empty() && !a.safe {
        return Err(output::error(
            "nothing to clean: give ids or --safe",
            vec![
                "Run `dev agent plan` to get ids".into(),
                "Run `dev agent clean --safe` to delete every safe item".into(),
            ],
            output::EXIT_USAGE,
        ));
    }
    if let Some(missing) = a.path.iter().find(|p| !path_exists(p)) {
        return Err(output::error(
            &format!("path does not exist: {}", missing.display()),
            vec!["dev agent clean --safe --path <existing dir>".into()],
            output::EXIT_USAGE,
        ));
    }
    Ok(())
}

fn acquire_clean_lock(
    cache_dir: &Path,
    a: &CleanArgs,
) -> Result<crate::engine::trash::CleanLock, i32> {
    match crate::engine::trash::lock(cache_dir) {
        Ok(Some(l)) => Ok(l),
        Ok(None) => Err(output::error(
            "another dev free-disk-space / dev agent clean is deleting right now",
            vec![format!("Re-run `{}` when it finishes", rerun(a))],
            output::EXIT_ERROR,
        )),
        Err(e) => Err(output::error(
            &format!("cannot take the clean lock: {e}"),
            vec![],
            output::EXIT_ERROR,
        )),
    }
}

struct SelectedClean {
    roots: Vec<PathBuf>,
    projects: Vec<PathBuf>,
    chosen: Vec<Item>,
}

fn select_items_to_clean(
    a: &CleanArgs,
    cfg: &crate::engine::config::Config,
    cache_dir: &Path,
    runner: &(dyn CmdRunner + Sync),
    rows: &mut Vec<CleanRow>,
) -> Result<SelectedClean, i32> {
    if a.safe {
        return match super::plan::build(&a.path, &a.only, &a.skip, 3, runner) {
            Ok((p, _)) => {
                let selected = p
                    .items
                    .into_iter()
                    .filter(|i| {
                        i.status == Status::Safe || (a.global && i.status == Status::Global)
                    })
                    .collect();
                Ok(SelectedClean {
                    roots: p.roots,
                    projects: p.projects,
                    chosen: selected,
                })
            }
            Err(e) => Err(output::error(&e, vec![], output::EXIT_ERROR)),
        };
    }
    match cache::load(cache_dir, super::plan::ttl(cfg)) {
        Loaded::Missing => Err(output::error(
            "no saved plan",
            vec!["Run `dev agent plan` first".into()],
            output::EXIT_ERROR,
        )),
        Loaded::Expired(min) => Err(output::error(
            &format!(
                "the saved plan is {min} min old (plan.ttl_min = {})",
                cfg.get("plan.ttl_min")
            ),
            vec!["Run `dev agent plan` again to get current ids".into()],
            output::EXIT_ERROR,
        )),
        Loaded::Ok(p) => {
            let mut by_id: HashMap<String, Item> =
                p.items.into_iter().map(|i| (i.id.clone(), i)).collect();
            let mut chosen: Vec<Item> = Vec::new();
            for id in &a.ids {
                let id = id.trim();
                match by_id.remove(id) {
                    Some(i) => chosen.push(i),
                    None if chosen.iter().any(|c| c.id == id) => {}
                    None => rows.push(CleanRow::new(id, "unknown id", 0)),
                }
            }
            Ok(SelectedClean {
                roots: p.roots,
                projects: p.projects,
                chosen,
            })
        }
    }
}

fn execute_chosen_items(
    a: &CleanArgs,
    env: &CleanRunEnv<'_>,
    chosen: Vec<Item>,
    rows: &mut Vec<CleanRow>,
) {
    let home = home_dir();
    let cur_pid = self_pid();
    let mut act = crate::engine::activity::capture_live(env.runner, &home, cur_pid);
    let vols = watched_volumes(env.cfg, env.roots);
    let levels = classify::levels(&vols);
    let safety = SafetyCtx {
        home,
        scan_roots: env.roots.to_vec(),
        project_roots: env.projects.to_vec(),
        tmp_roots: scan::tmp_roots(),
        app_roots: scan::default_app_roots(),
    };
    let ctx = Ctx {
        projects: env.projects,
        safety: &safety,
        runner: env.runner,
        active: Duration::from_secs(env.cfg.get("worktree.active_hours") * 3600),
        allow_global: a.global,
    };
    for (n, mut item) in chosen.into_iter().enumerate() {
        let level = item
            .device
            .and_then(|d| levels.get(&d).copied())
            .unwrap_or(Level::Ok);
        if n > 0 && !a.dry_run {
            act.refresh_procs(env.runner, cur_pid);
        }
        let verdict = recheck(&item, &act, level, &ctx);
        if matches!(verdict, Verdict::Go { .. }) && item.candidate.size == Size::Skipped {
            let bytes = classify::freed_paths(&item.candidate)
                .iter()
                .map(|p| dir_size(p, SizeMode::Disk))
                .sum();
            item.candidate.size = Size::Bytes(bytes);
        }
        let row = match verdict {
            Verdict::NoOp(why) => CleanRow::new(&item.id, format!("no-op: {why}"), 0),
            Verdict::Refused(why) => CleanRow::new(&item.id, format!("refused: {why}"), 0),
            Verdict::Go { .. } if a.dry_run => {
                CleanRow::new(&item.id, "would delete", item.candidate.size.bytes())
            }
            Verdict::Go { branch } if classify::is_worktree_removal(&item.candidate) => {
                let (r, f) = remove_worktree(&item, branch.as_deref(), env.runner, env.cache_dir);
                CleanRow::new(&item.id, r, f)
            }
            Verdict::Go { .. } => delete_one(&item, env.runner, &safety, env.cache_dir),
        };
        if let (Some(l), Some(entry)) = (env.log, log_clean_entry(&item, &row)) {
            l.record(&entry);
        }
        rows.push(row);
    }
}

fn finish_clean_report(
    a: &CleanArgs,
    cfg: &crate::engine::config::Config,
    roots: &[PathBuf],
    mut rows: Vec<CleanRow>,
    log_path: Option<PathBuf>,
    log_error: Option<String>,
) -> i32 {
    let order: HashMap<&str, usize> = a
        .ids
        .iter()
        .enumerate()
        .map(|(i, id)| (id.trim(), i))
        .collect();
    rows.sort_by_key(|r| order.get(r.id.as_str()).copied().unwrap_or(usize::MAX));
    let freed: u64 = rows.iter().map(|r| r.freed).sum();
    let done = rows
        .iter()
        .filter(|r| r.result == "deleted" || r.result == "would delete")
        .count();
    let noops = rows
        .iter()
        .filter(|r| r.result.starts_with("no-op"))
        .count();

    let home = home_dir();
    let vols_after = watched_volumes(cfg, roots);
    let mut doc = Doc::new();
    if rows.is_empty() {
        doc.put("cleaned", "0 items: nothing safe to delete right now");
    } else {
        doc.put(
            "cleaned",
            output::table(
                rows.iter()
                    .map(|r| {
                        vec![
                            ("id", JsonVal::from(r.id.as_str())),
                            ("result", JsonVal::from(r.result.as_str())),
                            ("freed", JsonVal::from(compact_size(r.freed))),
                        ]
                    })
                    .collect(),
            ),
        );
    }
    doc.put(
        if a.dry_run { "would_free" } else { "freed" },
        compact_size(freed),
    );
    doc.put("disk", disk_table(&vols_after, &home));
    if let Some(p) = &log_path {
        doc.put("log", p.display().to_string());
    }
    doc.help(build_clean_help(a, &rows, done, log_error))
        .print();
    if done > 0 || rows.is_empty() || noops == rows.len() {
        output::EXIT_OK
    } else {
        output::EXIT_ERROR
    }
}

fn build_clean_help(
    a: &CleanArgs,
    rows: &[CleanRow],
    done: usize,
    log_error: Option<String>,
) -> Vec<String> {
    let mut help = Vec::new();
    if let Some(e) = log_error {
        help.push(format!("The deletion log could not be written: {e}"));
    }
    if rows.iter().any(|r| r.result.starts_with("refused")) {
        help.push(
            "Refused items stay untouched; run `dev agent plan --status blocked` to see what is kept"
                .to_string(),
        );
    }
    if rows.iter().any(|r| r.result == "unknown id") {
        help.push("Run `dev agent plan` to get current ids".to_string());
    }
    if a.dry_run && done > 0 {
        help.push(format!(
            "Run `{}` to delete",
            rerun(a).replace(" --dry-run", "")
        ));
    }
    help
}

fn rerun(a: &CleanArgs) -> String {
    let mut s = "dev agent clean".to_string();
    if a.safe {
        s.push_str(" --safe");
        for p in &a.path {
            s.push_str(&format!(" --path {}", p.display()));
        }
        if !a.only.is_empty() {
            s.push_str(&format!(
                " --only {}",
                a.only
                    .iter()
                    .map(|c| c.slug())
                    .collect::<Vec<_>>()
                    .join(",")
            ));
        }
        if !a.skip.is_empty() {
            s.push_str(&format!(
                " --skip {}",
                a.skip
                    .iter()
                    .map(|c| c.slug())
                    .collect::<Vec<_>>()
                    .join(",")
            ));
        }
    } else {
        s.push(' ');
        s.push_str(&a.ids.join(" "));
    }
    if a.global {
        s.push_str(" --global");
    }
    if a.dry_run {
        s.push_str(" --dry-run");
    }
    s
}
