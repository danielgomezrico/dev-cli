use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::engine::candidate::{Candidate, Category, EntryKind, Freed, Size, Target, Tier};
use crate::engine::classify::{Item, Status};
use crate::wrappers::fs;
use crate::wrappers::json::{self, obj, JsonVal};

#[derive(Debug)]
pub struct SavedPlan {
    pub created: u64,
    pub roots: Vec<PathBuf>,
    pub projects: Vec<PathBuf>,
    pub items: Vec<Item>,
}

pub enum Loaded {
    Missing,
    Expired(u64),
    Ok(SavedPlan),
}

fn file(dir: &Path) -> PathBuf {
    dir.join("plan.json")
}

pub fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub fn save(dir: &Path, plan: &SavedPlan) -> Result<(), String> {
    let text = json::to_minified_string(&encode_plan(plan));
    fs::atomic_write(&file(dir), "json.tmp", &text)
}

pub fn load(dir: &Path, ttl: Duration) -> Loaded {
    let Ok(text) = fs::read_to_string(&file(dir)) else {
        return Loaded::Missing;
    };
    let Ok(raw) = json::parse_str(&text) else {
        return Loaded::Missing;
    };
    let Some(plan) = decode_plan(&raw) else {
        return Loaded::Missing;
    };
    let age = now_secs().saturating_sub(plan.created);
    if age > ttl.as_secs() {
        Loaded::Expired(age / 60)
    } else {
        Loaded::Ok(plan)
    }
}

fn encode_paths(paths: &[PathBuf]) -> JsonVal {
    JsonVal::Arr(
        paths
            .iter()
            .map(|p| JsonVal::from(p.to_string_lossy().into_owned()))
            .collect(),
    )
}

fn decode_paths(val: &JsonVal) -> Option<Vec<PathBuf>> {
    val.as_array()?
        .iter()
        .map(|v| v.as_str().map(PathBuf::from))
        .collect()
}

fn encode_target(t: &Target) -> JsonVal {
    match t {
        Target::Path { path, kind } => obj([
            ("t", JsonVal::from("path")),
            ("path", JsonVal::from(path.to_string_lossy().into_owned())),
            (
                "kind",
                JsonVal::from(match kind {
                    EntryKind::Dir => "dir",
                    EntryKind::File => "file",
                }),
            ),
        ]),
        Target::Paths(ps) => obj([("t", JsonVal::from("paths")), ("paths", encode_paths(ps))]),
        Target::Action {
            exe,
            args,
            cwd,
            freed,
        } => {
            let (fk, fp) = match freed {
                Freed::Paths(ps) => ("paths", encode_paths(ps)),
                Freed::Reported => ("reported", JsonVal::Null),
                Freed::ScanSize => ("scan_size", JsonVal::Null),
            };
            obj([
                ("t", JsonVal::from("action")),
                ("exe", JsonVal::from(exe.as_str())),
                ("args", JsonVal::from(args.clone())),
                (
                    "cwd",
                    JsonVal::from(cwd.as_ref().map(|p| p.to_string_lossy().into_owned())),
                ),
                ("freed_kind", JsonVal::from(fk)),
                ("freed_paths", fp),
            ])
        }
    }
}

fn decode_target(v: &JsonVal) -> Option<Target> {
    match v.get("t")?.as_str()? {
        "path" => {
            let path = PathBuf::from(v.get("path")?.as_str()?);
            let kind = match v.get("kind")?.as_str()? {
                "file" => EntryKind::File,
                _ => EntryKind::Dir,
            };
            Some(Target::Path { path, kind })
        }
        "paths" => Some(Target::Paths(decode_paths(v.get("paths")?)?)),
        "action" => {
            let exe = v.get("exe")?.as_str()?.to_string();
            let args: Vec<String> = v
                .get("args")?
                .as_array()?
                .iter()
                .map(|a| a.as_str().map(str::to_string))
                .collect::<Option<_>>()?;
            let cwd = v.get("cwd").and_then(JsonVal::as_str).map(PathBuf::from);
            let freed = match v.get("freed_kind")?.as_str()? {
                "paths" => Freed::Paths(decode_paths(v.get("freed_paths")?)?),
                "reported" => Freed::Reported,
                _ => Freed::ScanSize,
            };
            Some(Target::Action {
                exe,
                args,
                cwd,
                freed,
            })
        }
        _ => None,
    }
}

fn encode_item(item: &Item) -> JsonVal {
    let (sk, sr) = match &item.status {
        Status::Safe => ("safe", JsonVal::Null),
        Status::Global => ("global", JsonVal::Null),
        Status::Blocked(r) => ("blocked", JsonVal::from(r.as_str())),
    };
    let (szk, szb) = match item.candidate.size {
        Size::Bytes(b) => ("bytes", JsonVal::from(b)),
        Size::Unknown => ("unknown", JsonVal::Null),
        Size::Skipped => ("skipped", JsonVal::Null),
    };
    obj([
        ("id", JsonVal::from(item.id.as_str())),
        ("status_kind", JsonVal::from(sk)),
        ("status_reason", sr),
        ("device", JsonVal::from(item.device)),
        ("category", JsonVal::from(item.candidate.category.slug())),
        ("group", JsonVal::from(item.candidate.group.as_str())),
        ("label", JsonVal::from(item.candidate.label.as_str())),
        ("target", encode_target(&item.candidate.target)),
        ("size_kind", JsonVal::from(szk)),
        ("size_bytes", szb),
        (
            "tier",
            JsonVal::from(match item.candidate.tier {
                Tier::Local => "local",
                Tier::Global => "global",
            }),
        ),
        ("hold", JsonVal::from(item.candidate.hold.clone())),
    ])
}

fn decode_item(v: &JsonVal) -> Option<Item> {
    let status = match v.get("status_kind")?.as_str()? {
        "safe" => Status::Safe,
        "global" => Status::Global,
        "blocked" => Status::Blocked(v.get("status_reason")?.as_str()?.to_string()),
        _ => return None,
    };
    let size = match v.get("size_kind")?.as_str()? {
        "bytes" => Size::Bytes(v.get("size_bytes")?.as_u64()?),
        "unknown" => Size::Unknown,
        _ => Size::Skipped,
    };
    let tier = match v.get("tier")?.as_str()? {
        "global" => Tier::Global,
        _ => Tier::Local,
    };
    Some(Item {
        id: v.get("id")?.as_str()?.to_string(),
        status,
        device: v.get("device").and_then(JsonVal::as_u64),
        candidate: Candidate {
            category: Category::from_slug(v.get("category")?.as_str()?)?,
            group: v.get("group")?.as_str()?.to_string(),
            label: v.get("label")?.as_str()?.to_string(),
            target: decode_target(v.get("target")?)?,
            size,
            tier,
            hold: v.get("hold").and_then(JsonVal::as_str).map(str::to_string),
        },
    })
}

fn encode_plan(plan: &SavedPlan) -> JsonVal {
    obj([
        ("created", JsonVal::from(plan.created)),
        ("roots", encode_paths(&plan.roots)),
        ("projects", encode_paths(&plan.projects)),
        (
            "items",
            JsonVal::Arr(plan.items.iter().map(encode_item).collect()),
        ),
    ])
}

fn decode_plan(v: &JsonVal) -> Option<SavedPlan> {
    Some(SavedPlan {
        created: v.get("created")?.as_u64()?,
        roots: decode_paths(v.get("roots")?)?,
        projects: decode_paths(v.get("projects")?)?,
        items: v
            .get("items")?
            .as_array()?
            .iter()
            .map(decode_item)
            .collect::<Option<_>>()?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::mothers::candidate_mother;
    use crate::wrappers::test_support::TempSandbox;

    #[test]
    fn round_trip_and_ttl() {
        let d = TempSandbox::new();
        let item = Item {
            id: "abcd1234".into(),
            status: Status::Safe,
            device: Some(1),
            candidate: candidate_mother()
                .category(Category::Projects)
                .label("l")
                .target(Target::dir("/p/t".into()))
                .size(Size::Bytes(1))
                .build(),
        };
        save(
            d.path(),
            &SavedPlan {
                created: now_secs(),
                roots: vec![],
                projects: vec![],
                items: vec![item.clone()],
            },
        )
        .unwrap();
        match load(d.path(), Duration::from_secs(60)) {
            Loaded::Ok(p) => assert_eq!(p.items, vec![item]),
            _ => panic!("expected plan"),
        }
        save(
            d.path(),
            &SavedPlan {
                created: now_secs() - 3600,
                roots: vec![],
                projects: vec![],
                items: vec![],
            },
        )
        .unwrap();
        assert!(matches!(
            load(d.path(), Duration::from_secs(60)),
            Loaded::Expired(60)
        ));
        assert!(matches!(
            load(&d.path().join("none"), Duration::from_secs(60)),
            Loaded::Missing
        ));
    }
}
