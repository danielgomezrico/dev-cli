use std::sync::Mutex;
use std::time::Duration;

use crate::wrappers::process::{RunResult, Runner};

pub struct FakeRunner {
    pub tools: Vec<&'static str>,
    pub responses: Vec<(&'static str, RunResult)>,
    pub arg_responses: Vec<(&'static str, &'static str, RunResult)>,
    pub calls: Mutex<Vec<Vec<String>>>,
    pub cwds: Mutex<Vec<Option<String>>>,
    pub timeouts: Mutex<Vec<Duration>>,
}

impl FakeRunner {
    pub fn new(tools: &[&'static str]) -> Self {
        Self {
            tools: tools.to_vec(),
            responses: Vec::new(),
            arg_responses: Vec::new(),
            calls: Mutex::new(Vec::new()),
            cwds: Mutex::new(Vec::new()),
            timeouts: Mutex::new(Vec::new()),
        }
    }

    pub fn respond(mut self, exe: &'static str, result: RunResult) -> Self {
        self.responses.push((exe, result));
        self
    }

    pub fn respond_if(
        mut self,
        exe: &'static str,
        needle: &'static str,
        result: RunResult,
    ) -> Self {
        self.arg_responses.push((exe, needle, result));
        self
    }

    pub fn calls(&self) -> Vec<Vec<String>> {
        self.calls.lock().unwrap().clone()
    }
}

impl Runner for FakeRunner {
    fn run(&self, executable: &str, args: &[&str], cwd: Option<&str>) -> RunResult {
        let mut call = vec![executable.to_string()];
        call.extend(args.iter().map(|a| (*a).to_string()));
        self.calls.lock().unwrap().push(call);
        self.cwds.lock().unwrap().push(cwd.map(str::to_string));
        if let Some((_, _, r)) = self
            .arg_responses
            .iter()
            .find(|(exe, needle, _)| *exe == executable && args.iter().any(|a| a.contains(needle)))
        {
            return r.clone();
        }
        self.responses
            .iter()
            .find(|(exe, _)| *exe == executable)
            .map(|(_, r)| r.clone())
            .unwrap_or_else(|| RunResult::failure(127, format!("{executable}: not scripted")))
    }

    fn run_timeout(
        &self,
        executable: &str,
        args: &[&str],
        cwd: Option<&str>,
        timeout: Duration,
    ) -> RunResult {
        self.timeouts.lock().unwrap().push(timeout);
        self.run(executable, args, cwd)
    }

    fn which(&self, executable: &str) -> Option<String> {
        self.tools
            .contains(&executable)
            .then(|| format!("/usr/bin/{executable}"))
    }
}

pub fn empty_fake_runner() -> FakeRunner {
    FakeRunner::new(&[])
}

pub struct CandidateMother {
    category: crate::engine::candidate::Category,
    group: String,
    label: String,
    target: crate::engine::candidate::Target,
    size: crate::engine::candidate::Size,
    tier: crate::engine::candidate::Tier,
    hold: Option<String>,
}

impl CandidateMother {
    pub fn category(mut self, category: crate::engine::candidate::Category) -> Self {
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

    pub fn target(mut self, target: crate::engine::candidate::Target) -> Self {
        self.target = target;
        self
    }

    pub fn size(mut self, size: crate::engine::candidate::Size) -> Self {
        self.size = size;
        self
    }

    pub fn tier(mut self, tier: crate::engine::candidate::Tier) -> Self {
        self.tier = tier;
        self
    }

    pub fn hold(mut self, reason: impl Into<String>) -> Self {
        self.hold = Some(reason.into());
        self
    }

    pub fn build(self) -> crate::engine::candidate::Candidate {
        let mut c = crate::engine::candidate::Candidate::new(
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
        category: crate::engine::candidate::Category::Projects,
        group: "g".to_string(),
        label: "item".to_string(),
        target: crate::engine::candidate::Target::dir(std::path::PathBuf::from("/tmp/item")),
        size: crate::engine::candidate::Size::Bytes(10),
        tier: crate::engine::candidate::Tier::Local,
        hold: None,
    }
}
