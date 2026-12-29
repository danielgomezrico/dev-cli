//! `dev agent plan` — scan, classify, rank, save, print a short TOON list.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::time::Duration;

use clap::{Args, ValueEnum};
use serde_json::{json, Value};

use super::cache::{self, SavedPlan};
use super::classify::{self, Item, Status};
use crate::activity::Activity;
use crate::commands::purge::candidate::{display_path, Category, Size};
use crate::commands::purge::{collect, ScanRequest};
use crate::fs_size::compact_size;
use crate::output::{self, Doc};
use crate::runner::Runner;

const PATH_MAX: usize = 100;

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum Field {
    Id,
    Size,
    Path,
    Status,
    Category,
    Tier,
    Volume,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum StatusFilter {
    Safe,
    Global,
    Blocked,
}

#[derive(Args, Debug)]
pub struct PlanArgs {
    /// Where to look for project artifacts and worktrees (default: current dir)
    pub paths: Vec<PathBuf>,
    /// Only these categories (comma separated)
    #[arg(long, value_enum, value_delimiter = ',', conflicts_with = "skip")]
    pub only: Vec<Category>,
    /// Skip these categories (comma separated)
    #[arg(long, value_enum, value_delimiter = ',')]
    pub skip: Vec<Category>,
    /// Rows to show [default: config plan.limit = 50]
    #[arg(long)]
    pub limit: Option<usize>,
    /// Columns [default: id,size,path,status]
    #[arg(long, value_enum, value_delimiter = ',')]
    pub fields: Vec<Field>,
    /// Which statuses to list [default: safe,global]
    #[arg(long, value_enum, value_delimiter = ',')]
    pub status: Vec<StatusFilter>,
    /// Do not shorten long paths
    #[arg(long)]
    pub full: bool,
    /// Temp entries and AI agent / editor leftovers younger than this many
    /// days are left alone
    #[arg(long, default_value_t = 3)]
    pub tmp_age: u64,
    /// One-off override of disk.warn_free (e.g. 50GB)
    #[arg(long, value_parser = super::parse_size_arg)]
    pub warn: Option<u64>,
    /// One-off override of disk.critical_free (e.g. 10GB)
    #[arg(long, value_parser = super::parse_size_arg)]
    pub critical: Option<u64>,
}

/// Fresh scan + live activity → ranked items (unsaved).
pub fn build(
    paths: &[PathBuf],
    only: &[Category],
    skip: &[Category],
    tmp_age: u64,
    runner: &(dyn Runner + Sync),
) -> Result<(SavedPlan, Vec<String>), String> {
    let home = dirs::home_dir().unwrap_or_default();
    let collected = collect(
        &ScanRequest {
            paths,
            only,
            skip,
            tmp_age_days: tmp_age,
        },
        runner,
    );
    let act = Activity::capture(runner, &home, std::process::id() as i32);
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

pub fn run(a: &PlanArgs, runner: &(dyn Runner + Sync)) -> i32 {
    if let Some(missing) = a.paths.iter().find(|p| !p.exists()) {
        return output::error(
            &format!("path does not exist: {}", missing.display()),
            vec!["dev agent plan [<existing dir>...]".into()],
            output::EXIT_USAGE,
        );
    }
    let cfg = match super::load_config(a.warn, a.critical) {
        Ok(c) => c,
        Err(code) => return code,
    };
    let home = dirs::home_dir().unwrap_or_default();
    let (mut plan, warnings) = match build(&a.paths, &a.only, &a.skip, a.tmp_age, runner) {
        Ok(p) => p,
        Err(e) => return output::error(&e, vec![], output::EXIT_ERROR),
    };
    let vols = super::watched_volumes(&cfg, &plan.roots);
    let levels: HashMap<u64, crate::disk::Level> = classify::levels(&vols);
    classify::rank(&mut plan.items, &levels);
    if let Err(e) = cache::save(&crate::trash::cache_dir(), &plan) {
        return output::error(&e, vec![], output::EXIT_ERROR);
    }

    let wanted: Vec<StatusFilter> = if a.status.is_empty() {
        vec![StatusFilter::Safe, StatusFilter::Global]
    } else {
        a.status.clone()
    };
    let keep = |s: &Status| match s {
        Status::Safe => wanted.contains(&StatusFilter::Safe),
        Status::Global => wanted.contains(&StatusFilter::Global),
        Status::Blocked(_) => wanted.contains(&StatusFilter::Blocked),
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
    let matching: Vec<&Item> = plan.items.iter().filter(|i| keep(&i.status)).collect();
    let shown: Vec<&Item> = matching.iter().take(limit).copied().collect();
    let mut longest_cut = 0usize;
    let vol_name: HashMap<u64, String> = vols
        .iter()
        .map(|v| (v.device, display_path(&v.mount, &home)))
        .collect();

    let rows: Vec<Vec<(&str, Value)>> = shown
        .iter()
        .map(|i| {
            fields
                .iter()
                .map(|f| match f {
                    Field::Id => ("id", json!(i.id)),
                    Field::Size => ("size", json!(size_text(i.candidate.size))),
                    Field::Path => {
                        let p = classify::shown_path(&i.candidate, &home);
                        let p_len = p.chars().count();
                        let (t, cut) = if a.full {
                            (p, false)
                        } else {
                            output::truncate_middle(&p, PATH_MAX)
                        };
                        if cut {
                            longest_cut = longest_cut.max(p_len);
                        }
                        ("path", json!(t))
                    }
                    Field::Status => ("status", json!(i.status.text())),
                    Field::Category => ("category", json!(i.candidate.category.slug())),
                    Field::Tier => (
                        "tier",
                        json!(format!("{:?}", i.candidate.tier).to_lowercase()),
                    ),
                    Field::Volume => (
                        "volume",
                        json!(i
                            .device
                            .and_then(|d| vol_name.get(&d).cloned())
                            .unwrap_or_else(|| "?".into())),
                    ),
                })
                .collect()
        })
        .collect();

    let roots: Vec<String> = plan.roots.iter().map(|r| display_path(r, &home)).collect();
    let carry = carry_flags(a);
    let status = if a.status.is_empty() {
        String::new()
    } else {
        format!(" --status {}", filter_text(&wanted).replace('/', ","))
    };
    let mut doc = Doc::new()
        .set("roots", json!(roots))
        .set("disk", super::disk_table(&vols, &home))
        .set(
            "count",
            json!(format!(
                "{} of {} {}",
                shown.len(),
                matching.len(),
                filter_text(&wanted)
            )),
        )
        .set("safe_total", json!(compact_size(sum("safe"))))
        .set("global_total", json!(compact_size(sum("global"))))
        .set("blocked", json!(blocked));
    if shown.is_empty() {
        doc.put(
            "items",
            json!(format!(
                "0 {} candidates under {} (blocked: {blocked})",
                filter_text(&wanted),
                roots.join(", ")
            )),
        );
    } else {
        doc.put("items", output::table(rows));
    }
    if !warnings.is_empty() {
        doc.put("warnings", json!(warnings));
    }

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
    if matching.len() > shown.len() {
        help.push(format!(
            "Run `dev agent plan{carry}{status} --limit {}` for all {}",
            matching.len(),
            matching.len()
        ));
    }
    if longest_cut > 0 {
        help.push(format!(
            "Paths shortened to {PATH_MAX} chars (longest {longest_cut}); run `dev agent plan{carry}{status} --full` for complete paths"
        ));
    }
    if shown.iter().any(|i| i.status == Status::Global)
        && super::worst(&vols) < crate::disk::Level::Critical
    {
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
    doc = doc.help(help);
    doc.print();
    output::EXIT_OK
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

/// Flags that scope the scan, repeated in every hint.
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

/// Scope of `dev agent clean --safe` matching this plan.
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

pub fn ttl(cfg: &crate::config::Config) -> Duration {
    Duration::from_secs(cfg.get("plan.ttl_min") * 60)
}
