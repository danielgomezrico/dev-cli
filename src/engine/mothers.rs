use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::engine::activity::{Activity, Proc};
use crate::engine::candidate::{Candidate, Category, ItemId, Outcome, Size, Target, Tier};
use crate::engine::safety::SafetyCtx;
pub use crate::engine::scan_types::test_support::{empty_fake_runner, FakeRunner};
use crate::wrappers::test_support::prop::*;

pub struct CandidateMother {
    category: Category,
    group: String,
    label: String,
    target: Target,
    size: Size,
    tier: Tier,
    hold: Option<String>,
}

impl CandidateMother {
    pub fn category(mut self, category: Category) -> Self {
        self.category = category;
        self
    }

    pub fn group(mut self, group: impl Into<String>) -> Self {
        self.group = group.into();
        self
    }

    pub fn label(mut self, label: impl Into<String>) -> Self {
        self.label = label.into();
        self
    }

    pub fn target(mut self, target: Target) -> Self {
        self.target = target;
        self
    }

    pub fn size(mut self, size: Size) -> Self {
        self.size = size;
        self
    }

    pub fn tier(mut self, tier: Tier) -> Self {
        self.tier = tier;
        self
    }

    pub fn hold(mut self, reason: impl Into<String>) -> Self {
        self.hold = Some(reason.into());
        self
    }

    pub fn build(self) -> Candidate {
        let mut c = Candidate::new(
            self.category,
            self.group,
            self.label,
            self.target,
            self.size,
            self.tier,
        );
        if let Some(h) = self.hold {
            c = c.with_hold(h);
        }
        c
    }
}

pub fn candidate_mother() -> CandidateMother {
    CandidateMother {
        category: Category::Projects,
        group: "g".to_string(),
        label: "item".to_string(),
        target: Target::dir(PathBuf::from("/tmp/item")),
        size: Size::Bytes(10),
        tier: Tier::Local,
        hold: None,
    }
}

pub struct SafetyCtxMother {
    ctx: SafetyCtx,
}

impl SafetyCtxMother {
    pub fn build(self) -> SafetyCtx {
        self.ctx
    }
}

pub fn safety_ctx_mother(home: &Path) -> SafetyCtxMother {
    SafetyCtxMother {
        ctx: SafetyCtx {
            home: home.to_path_buf(),
            ..Default::default()
        },
    }
}

pub struct ProcMother {
    proc_val: Proc,
}

impl ProcMother {
    pub fn cwd(mut self, cwd: impl Into<PathBuf>) -> Self {
        self.proc_val.cwd = Some(cwd.into());
        self
    }

    pub fn files(mut self, files: Vec<PathBuf>) -> Self {
        self.proc_val.files = files;
        self
    }

    pub fn build(self) -> Proc {
        self.proc_val
    }
}

pub fn proc_mother(pid: i32, comm: impl Into<String>) -> ProcMother {
    ProcMother {
        proc_val: Proc {
            pid,
            comm: comm.into(),
            ..Proc::default()
        },
    }
}

pub struct ActivityMother {
    act: Activity,
}

impl ActivityMother {
    pub fn build(self) -> Activity {
        self.act
    }
}

pub fn activity_mother() -> ActivityMother {
    ActivityMother {
        act: Activity {
            now: SystemTime::now(),
            ..Activity::default()
        },
    }
}

pub fn outcome_mother(item_idx: usize, bytes_freed: u64, error: Option<&str>) -> Outcome {
    Outcome {
        item: ItemId(item_idx),
        bytes_freed,
        error: error.map(str::to_string),
    }
}

pub fn arb_category() -> impl Strategy<Value = Category> {
    (0usize..Category::ALL.len()).prop_map(|i| Category::ALL[i])
}
