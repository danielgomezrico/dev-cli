//! The last `dev agent plan`, so `dev agent clean <id>` acts on exactly
//! what the agent saw (re-checked before anything is deleted).

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use super::classify::Item;

#[derive(Debug, Serialize, Deserialize)]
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
    std::fs::create_dir_all(dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    let text = serde_json::to_string(plan).map_err(|e| e.to_string())?;
    let tmp = dir.join("plan.json.tmp");
    std::fs::write(&tmp, text).map_err(|e| format!("cannot write {}: {e}", tmp.display()))?;
    std::fs::rename(&tmp, file(dir)).map_err(|e| format!("cannot write plan: {e}"))
}

pub fn load(dir: &Path, ttl: Duration) -> Loaded {
    let Ok(text) = std::fs::read_to_string(file(dir)) else {
        return Loaded::Missing;
    };
    let Ok(plan) = serde_json::from_str::<SavedPlan>(&text) else {
        return Loaded::Missing;
    };
    let age = now_secs().saturating_sub(plan.created);
    if age > ttl.as_secs() {
        Loaded::Expired(age / 60)
    } else {
        Loaded::Ok(plan)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::agent::classify::Status;
    use crate::commands::purge::candidate::{Candidate, Category, Size, Target, Tier};

    #[test]
    fn round_trip_and_ttl() {
        let d = tempfile::TempDir::new().unwrap();
        let item = Item {
            id: "abcd1234".into(),
            status: Status::Safe,
            device: Some(1),
            candidate: Candidate::new(
                Category::Projects,
                "g",
                "l",
                Target::dir("/p/t".into()),
                Size::Bytes(1),
                Tier::Local,
            ),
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
