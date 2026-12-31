use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::engine::agent_service::{
    disk_table, home_dir, load_config, path_exists, self_pid, watched_volumes, worst, CmdRunner,
};
use crate::engine::candidate::{display_path, Category, Size};
use crate::engine::classify::{self, Item, Status};
use crate::engine::disk::{Level, Volume};
use crate::engine::free_disk_space_service::{collect, ScanRequest};
use crate::engine::fs_size::compact_size;
use crate::engine::output::{self, Doc, JsonVal};
use crate::engine::plan_cache::{self as cache, SavedPlan};

const PATH_MAX: usize = 100;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Field {
    Id,
    Size,
    Path,
    Status,
    Category,
    Tier,
    Volume,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatusFilter {
    Safe,
    Global,
    Blocked,
}

#[derive(Debug, Clone)]
pub struct PlanArgs {
    pub paths: Vec<PathBuf>,
    pub only: Vec<Category>,
    pub skip: Vec<Category>,
    pub limit: Option<usize>,
    pub fields: Vec<Field>,
    pub status: Vec<StatusFilter>,
    pub full: bool,
    pub tmp_age: u64,
    pub warn: Option<u64>,
    pub critical: Option<u64>,
}

pub fn build(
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

pub fn run(a: &PlanArgs, runner: &(dyn CmdRunner + Sync)) -> i32 {
    if let Some(missing) = a.paths.iter().find(|p| !path_exists(p)) {
        return output::error(
            &format!("path does not exist: {}", missing.display()),
            vec!["dev agent plan [<existing dir>...]".into()],
            output::EXIT_USAGE,
        );
    }
    let cfg = match load_config(a.warn, a.critical) {
        Ok(c) => c,
        Err(code) => return code,
    };
    let home = home_dir();
    let (mut plan, warnings) = match build(&a.paths, &a.only, &a.skip, a.tmp_age, runner) {
        Ok(p) => p,
        Err(e) => return output::error(&e, vec![], output::EXIT_ERROR),
    };
    let vols = watched_volumes(&cfg, &plan.roots);
    let levels: HashMap<u64, Level> = classify::levels(&vols);
    classify::rank(&mut plan.items, &levels);
    if let Err(e) = cache::save(&crate::engine::trash::cache_dir(), &plan) {
        return output::error(&e, vec![], output::EXIT_ERROR);
    }
    render_plan_output(a, &cfg, &plan, &vols, warnings, &home);
    output::EXIT_OK
}

fn render_plan_output(
    a: &PlanArgs,
    cfg: &crate::engine::config::Config,
    plan: &SavedPlan,
    vols: &[Volume],
    warnings: Vec<String>,
    home: &Path,
) {
    let wanted: Vec<StatusFilter> = if a.status.is_empty() {
        vec![StatusFilter::Safe, StatusFilter::Global]
    } else {
        a.status.clone()
    };
    let fields: Vec<Field> = if a.fields.is_empty() {
        vec![Field::Id, Field::Size, Field::Path, Field::Status]
    } else {
        a.fields.clone()
    };
    let limit = a.limit.unwrap_or(cfg.get("plan.limit") as usize);
    let sum = |st: &str| -> u64 {
        plan.items
            .iter()
            .filter(|i| i.status.word() == st)
            .map(|i| i.candidate.size.bytes())
            .sum()
    };
    let blocked = plan
        .items
        .iter()
        .filter(|i| matches!(i.status, Status::Blocked(_)))
        .count();
    let matching: Vec<&Item> = plan
        .items
        .iter()
        .filter(|i| matches_status(&i.status, &wanted))
        .collect();
    let shown: Vec<&Item> = matching.iter().take(limit).copied().collect();
    let (rows, longest_cut) = build_rows(&shown, &fields, vols, home, a.full);
    let roots: Vec<String> = plan.roots.iter().map(|r| display_path(r, home)).collect();
    let mut doc = Doc::new()
        .set("roots", roots.clone())
        .set("disk", disk_table(vols, home))
        .set(
            "count",
            format!(
                "{} of {} {}",
                shown.len(),
                matching.len(),
                filter_text(&wanted)
            ),
        )
        .set("safe_total", compact_size(sum("safe")))
        .set("global_total", compact_size(sum("global")))
        .set("blocked", blocked);
    if shown.is_empty() {
        doc.put(
            "items",
            format!(
                "0 {} candidates under {} (blocked: {blocked})",
                filter_text(&wanted),
                roots.join(", ")
            ),
        );
    } else {
        doc.put("items", output::table(rows));
    }
    if !warnings.is_empty() {
        doc.put("warnings", warnings);
    }
    let help = build_help(
        a,
        &wanted,
        &shown,
        matching.len(),
        longest_cut,
        blocked,
        vols,
    );
    doc.help(help).print();
}

fn matches_status(s: &Status, wanted: &[StatusFilter]) -> bool {
    match s {
        Status::Safe => wanted.contains(&StatusFilter::Safe),
        Status::Global => wanted.contains(&StatusFilter::Global),
        Status::Blocked(_) => wanted.contains(&StatusFilter::Blocked),
    }
}

fn build_rows(
    shown: &[&Item],
    fields: &[Field],
    vols: &[Volume],
    home: &Path,
    full: bool,
) -> (Vec<Vec<(&'static str, JsonVal)>>, usize) {
    let mut longest_cut = 0usize;
    let vol_name: HashMap<u64, String> = vols
        .iter()
        .map(|v| (v.device, display_path(&v.mount, home)))
        .collect();
    let rows = shown
        .iter()
        .map(|i| {
            fields
                .iter()
                .map(|f| match f {
                    Field::Id => ("id", JsonVal::from(i.id.as_str())),
                    Field::Size => ("size", JsonVal::from(size_text(i.candidate.size))),
                    Field::Path => {
                        let p = classify::shown_path(&i.candidate, home);
                        let p_len = p.chars().count();
                        let (t, cut) = if full {
                            (p, false)
                        } else {
                            output::truncate_middle(&p, PATH_MAX)
                        };
                        if cut {
                            longest_cut = longest_cut.max(p_len);
                        }
                        ("path", JsonVal::from(t))
                    }
                    Field::Status => ("status", JsonVal::from(i.status.text())),
                    Field::Category => ("category", JsonVal::from(i.candidate.category.slug())),
                    Field::Tier => (
                        "tier",
                        JsonVal::from(format!("{:?}", i.candidate.tier).to_lowercase()),
                    ),
                    Field::Volume => (
                        "volume",
                        JsonVal::from(
                            i.device
                                .and_then(|d| vol_name.get(&d).cloned())
                                .unwrap_or_else(|| "?".into()),
                        ),
                    ),
                })
                .collect()
        })
        .collect();
    (rows, longest_cut)
}

fn build_help(
    a: &PlanArgs,
    wanted: &[StatusFilter],
    shown: &[&Item],
    matching_len: usize,
    longest_cut: usize,
    blocked: usize,
    vols: &[Volume],
) -> Vec<String> {
    let carry = carry_flags(a);
    let status = if a.status.is_empty() {
        String::new()
    } else {
        format!(" --status {}", filter_text(wanted).replace('/', ","))
    };
    let mut help = Vec::new();
    if shown
        .iter()
        .any(|i| i.status != Status::Global && !matches!(i.status, Status::Blocked(_)))
    {
        help.push(
            "Run `dev agent clean <id>...` to delete chosen ids (each is re-checked first)"
                .to_string(),
        );
        help.push(format!(
            "Run `dev agent clean --safe{}` to delete every safe item in this scope",
            safe_scope(a)
        ));
    }
    if matching_len > shown.len() {
        help.push(format!(
            "Run `dev agent plan{carry}{status} --limit {matching_len}` for all {matching_len}"
        ));
    }
    if longest_cut > 0 {
        help.push(format!(
            "Paths shortened to {PATH_MAX} chars (longest {longest_cut}); run `dev agent plan{carry}{status} --full` for complete paths"
        ));
    }
    if shown.iter().any(|i| i.status == Status::Global) && worst(vols) < Level::Critical {
        help.push(
            "global = shared caches: pass `--global` to `dev agent clean` when explicitly cleaning shared caches below critical disk level"
                .to_string(),
        );
    }
    if blocked > 0 && !wanted.contains(&StatusFilter::Blocked) {
        help.push(format!(
            "Run `dev agent plan{carry} --status blocked` to see why {blocked} items are kept"
        ));
    }
    help
}

fn size_text(s: Size) -> String {
    match s {
        Size::Bytes(b) => compact_size(b),
        Size::Unknown | Size::Skipped => "?".into(),
    }
}

fn filter_text(f: &[StatusFilter]) -> String {
    f.iter()
        .map(|s| match s {
            StatusFilter::Safe => "safe",
            StatusFilter::Global => "global",
            StatusFilter::Blocked => "blocked",
        })
        .collect::<Vec<_>>()
        .join("/")
}

fn carry_flags(a: &PlanArgs) -> String {
    let mut s = String::new();
    for p in &a.paths {
        s.push_str(&format!(" {}", p.display()));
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
    s
}

fn safe_scope(a: &PlanArgs) -> String {
    let mut s = String::new();
    for p in &a.paths {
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
    s
}

pub fn ttl(cfg: &crate::engine::config::Config) -> Duration {
    Duration::from_secs(cfg.get("plan.ttl_min") * 60)
}
