use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::engine::activity::FRESH;
use crate::engine::agent_clean::{
    delete_one, log_clean_entry, recheck, remove_worktree, CleanRow, Ctx, Verdict,
};
use crate::engine::agent_service::{
    home_dir, load_config, path_exists, self_pid, watched_volumes, CmdRunner,
};
use crate::engine::candidate::{Category, Size};
use crate::engine::classify::{self, Item, Status};
use crate::engine::config::Config;
use crate::engine::deletion_log::{self, DeletionLog};
use crate::engine::disk::{Level, Volume};
use crate::engine::free_disk_space_service::{collect, ScanRequest};
use crate::engine::fs_size::{dir_size, SizeMode};
use crate::engine::output::Failure;
use crate::engine::plan_cache::{self as cache, Loaded, SavedPlan};
use crate::engine::safety::SafetyCtx;
use crate::engine::scan;
use crate::engine::size_fmt::Tally;
use crate::engine::trash;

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

pub struct Cleaned {
    pub rows: Vec<CleanRow>,
    pub volumes: Vec<Volume>,
    pub shared: Tally,
    pub log: Option<PathBuf>,
    pub log_error: Option<String>,
}

pub struct Chosen {
    pub plan: SavedPlan,
    pub shared: Tally,
}

struct CleanRunEnv<'a> {
    cfg: &'a Config,
    cache_dir: &'a Path,
    roots: &'a [PathBuf],
    projects: &'a [PathBuf],
    runner: &'a (dyn CmdRunner + Sync),
    log: &'a Option<DeletionLog>,
    on_row: &'a dyn Fn(&CleanRow),
}

pub fn clean(a: &CleanArgs, runner: &(dyn CmdRunner + Sync)) -> Result<Cleaned, Failure> {
    validate_clean_args(a)?;
    let cfg = load_config(None, None)?;
    let cache_dir = trash::cache_dir();
    let _lock = acquire_clean_lock(&cache_dir, a)?;
    trash::sweep(&cache_dir);
    let mut rows: Vec<CleanRow> = Vec::new();
    let chosen = if a.safe {
        scan_safe(a, runner)?
    } else {
        saved_items(a, &cfg, &cache_dir, &mut rows)?
    };
    Ok(run_locked(a, &cfg, chosen, rows, runner, &|_| {}))
}

pub fn delete(
    a: &CleanArgs,
    chosen: Chosen,
    runner: &(dyn CmdRunner + Sync),
    on_row: &dyn Fn(&CleanRow),
) -> Result<Cleaned, Failure> {
    let cfg = load_config(None, None)?;
    let cache_dir = trash::cache_dir();
    let _lock = acquire_clean_lock(&cache_dir, a)?;
    trash::sweep(&cache_dir);
    Ok(run_locked(a, &cfg, chosen, Vec::new(), runner, on_row))
}

pub fn leave(chosen: &Chosen) -> Result<Cleaned, Failure> {
    let cfg = load_config(None, None)?;
    Ok(Cleaned {
        rows: Vec::new(),
        volumes: watched_volumes(&cfg, &chosen.plan.roots),
        shared: chosen.shared,
        log: None,
        log_error: None,
    })
}

fn run_locked(
    a: &CleanArgs,
    cfg: &Config,
    chosen: Chosen,
    mut rows: Vec<CleanRow>,
    runner: &(dyn CmdRunner + Sync),
    on_row: &dyn Fn(&CleanRow),
) -> Cleaned {
    let cache_dir = trash::cache_dir();
    let log = (!a.dry_run).then(|| deletion_log::open_in(&cache_dir, "agent-clean"));
    let env = CleanRunEnv {
        cfg,
        cache_dir: &cache_dir,
        roots: &chosen.plan.roots,
        projects: &chosen.plan.projects,
        runner,
        log: &log,
        on_row,
    };
    execute_chosen_items(a, &env, chosen.plan.items, &mut rows);
    Cleaned {
        rows,
        volumes: watched_volumes(cfg, &chosen.plan.roots),
        shared: chosen.shared,
        log: log.as_ref().map(|l| l.path().to_path_buf()),
        log_error: log.and_then(DeletionLog::finish),
    }
}

fn validate_clean_args(a: &CleanArgs) -> Result<(), Failure> {
    if a.ids.is_empty() && !a.safe {
        return Err(Failure::usage(
            "nothing to clean: give ids or --safe",
            vec![
                "Run `dev agent plan` to get ids".into(),
                "Run `dev agent clean --safe` to delete every safe item".into(),
            ],
        ));
    }
    if let Some(missing) = a.path.iter().find(|p| !path_exists(p)) {
        return Err(Failure::usage(
            format!("path does not exist: {}", missing.display()),
            vec!["dev agent clean --safe --path <existing dir>".into()],
        ));
    }
    Ok(())
}

fn acquire_clean_lock(cache_dir: &Path, a: &CleanArgs) -> Result<trash::CleanLock, Failure> {
    match trash::lock(cache_dir) {
        Ok(Some(l)) => Ok(l),
        Ok(None) => Err(Failure::error(
            "another dev free-disk-space / dev agent clean is deleting right now",
            vec![format!("Re-run `{}` when it finishes", rerun(a))],
        )),
        Err(e) => Err(Failure::error(
            format!("cannot take the clean lock: {e}"),
            vec![],
        )),
    }
}

pub fn scan_safe(a: &CleanArgs, runner: &(dyn CmdRunner + Sync)) -> Result<Chosen, Failure> {
    let (mut plan, _) =
        build_plan(&a.path, &a.only, &a.skip, 3, runner).map_err(|e| Failure::error(e, vec![]))?;
    let shared = Tally::of(
        plan.items
            .iter()
            .filter(|i| !a.global && i.status == Status::Global)
            .map(|i| i.candidate.size.bytes()),
    );
    plan.items
        .retain(|i| i.status == Status::Safe || (a.global && i.status == Status::Global));
    Ok(Chosen { plan, shared })
}

fn saved_items(
    a: &CleanArgs,
    cfg: &Config,
    cache_dir: &Path,
    rows: &mut Vec<CleanRow>,
) -> Result<Chosen, Failure> {
    match cache::load(cache_dir, ttl(cfg)) {
        Loaded::Missing => Err(Failure::error(
            "no saved plan",
            vec!["Run `dev agent plan` first".into()],
        )),
        Loaded::Expired(min) => Err(Failure::error(
            format!(
                "the saved plan is {min} min old (plan.ttl_min = {})",
                cfg.get("plan.ttl_min")
            ),
            vec!["Run `dev agent plan` again to get current ids".into()],
        )),
        Loaded::Ok(mut plan) => {
            let mut by_id: HashMap<String, Item> =
                plan.items.into_iter().map(|i| (i.id.clone(), i)).collect();
            plan.items = Vec::new();
            for id in &a.ids {
                let id = id.trim();
                match by_id.remove(id) {
                    Some(i) => plan.items.push(i),
                    None if plan.items.iter().any(|c| c.id == id) => {}
                    None => rows.push(CleanRow::new(id, "unknown id", 0)),
                }
            }
            Ok(Chosen {
                plan,
                shared: Tally::default(),
            })
        }
    }
}

pub fn build_plan(
    paths: &[PathBuf],
    only: &[Category],
    skip: &[Category],
    tmp_age: u64,
    runner: &(dyn CmdRunner + Sync),
) -> Result<(SavedPlan, Vec<String>), String> {
    let home = home_dir();
    let collected = collect(
        &ScanRequest {
            paths,
            only,
            skip,
            tmp_age_days: tmp_age,
        },
        runner,
    );
    let act = crate::engine::activity::capture_live(runner, &home, self_pid());
    let mut seen: HashSet<String> = HashSet::new();
    let mut items = Vec::with_capacity(collected.candidates.len());
    for c in collected.candidates {
        let id = classify::id_of(&c);
        if !seen.insert(id.clone()) {
            return Err(format!("id collision on {id}; report this bug"));
        }
        let status = classify::classify(&c, &act, &collected.projects);
        let device = classify::device_of(&c, &home);
        items.push(Item {
            id,
            status,
            device,
            candidate: c,
        });
    }
    Ok((
        SavedPlan {
            created: cache::now_secs(),
            roots: collected.roots,
            projects: collected.projects,
            items,
        },
        collected.warnings,
    ))
}

pub fn ttl(cfg: &Config) -> Duration {
    Duration::from_secs(cfg.get("plan.ttl_min") * 60)
}

fn execute_chosen_items(
    a: &CleanArgs,
    env: &CleanRunEnv<'_>,
    chosen: Vec<Item>,
    rows: &mut Vec<CleanRow>,
) {
    let cur_pid = self_pid();
    let mut act = crate::engine::activity::capture_live(env.runner, &home_dir(), cur_pid);
    let vols = watched_volumes(env.cfg, env.roots);
    let levels = classify::levels(&vols);
    let safety = SafetyCtx {
        home: home_dir(),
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
    for mut item in chosen {
        let level = item
            .device
            .and_then(|d| levels.get(&d).copied())
            .unwrap_or(Level::Ok);
        if !a.dry_run {
            act.refresh_procs_after(FRESH, env.runner, cur_pid);
        }
        let verdict = recheck(&item, &act, level, &ctx);
        if matches!(verdict, Verdict::Go { .. }) && item.candidate.size == Size::Skipped {
            let bytes = classify::freed_paths(&item.candidate)
                .iter()
                .map(|p| dir_size(p, SizeMode::Disk))
                .sum();
            item.candidate.size = Size::Bytes(bytes);
        }
        let mut row = match verdict {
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
        row.what = classify::shown_path(&item.candidate, &safety.home);
        if let (Some(l), Some(entry)) = (env.log, log_clean_entry(&item, &row)) {
            l.record(&entry);
        }
        (env.on_row)(&row);
        rows.push(row);
    }
}

pub fn rerun(a: &CleanArgs) -> String {
    let mut s = "dev agent clean".to_string();
    if a.safe {
        s.push_str(" --safe");
        for p in &a.path {
            s.push_str(&format!(" --path {}", p.display()));
        }
        s.push_str(&category_flags(&a.only, &a.skip));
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

pub fn category_flags(only: &[Category], skip: &[Category]) -> String {
    [("--only", only), ("--skip", skip)]
        .into_iter()
        .filter(|(_, chosen)| !chosen.is_empty())
        .map(|(flag, chosen)| {
            let names: Vec<&str> = chosen.iter().map(|c| c.slug()).collect();
            format!(" {flag} {}", names.join(","))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::mothers::arb_category;
    use crate::engine::router::{action_to_argv, route_from_argv};
    use crate::wrappers::cli::CliParseOutcome;
    use crate::wrappers::test_support::prop::*;

    fn subject(args: &CleanArgs) -> (String, String) {
        let printed = rerun(args);
        let argv: Vec<String> = printed.split(' ').map(str::to_string).collect();
        let parsed = match route_from_argv(&argv) {
            CliParseOutcome::Action(action) => action_to_argv(&action).join(" "),
            other => format!("{other:?}"),
        };
        (printed, parsed)
    }

    fn args(scope: (Vec<Category>, Vec<Category>)) -> CleanArgs {
        CleanArgs {
            only: scope.0,
            skip: scope.1,
            ..CleanArgs::default()
        }
    }

    #[test]
    fn retry_hint_for_chosen_ids_is_a_valid_command() {
        let mut chosen = args((vec![], vec![]));
        chosen.ids = vec!["kpqwhmzt".into(), "abcdefgh".into()];
        chosen.dry_run = true;
        let (printed, parsed) = subject(&chosen);
        assert_eq!(printed, "dev agent clean kpqwhmzt abcdefgh --dry-run");
        assert_eq!(parsed, printed);
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(32))]

        #[test]
        fn retry_hint_for_safe_items_keeps_the_whole_scope(
            dir in "/[a-z]{1,8}",
            cats in collection::vec(arb_category(), 0..4),
            use_only in any::<bool>(),
            global in any::<bool>(),
            dry_run in any::<bool>(),
        ) {
            let mut safe = args(if use_only { (cats, vec![]) } else { (vec![], cats) });
            safe.safe = true;
            safe.path = vec![dir.into()];
            safe.global = global;
            safe.dry_run = dry_run;
            let (printed, parsed) = subject(&safe);
            prop_assert_eq!(parsed, printed);
        }
    }
}
