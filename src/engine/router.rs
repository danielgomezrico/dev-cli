use crate::wrappers::cli::{parse_argv, CliAction, CliConfigAction, CliHookKind, CliParseOutcome};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfirmParams {
    pub selected_items: usize,
    pub selected_bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum TuiScreen {
    #[default]
    Browse,
    FilterInput {
        query: String,
    },
    ConfirmDelete(ConfirmParams),
}

#[derive(Debug, Clone)]
pub struct Router<P> {
    stack: Vec<P>,
}

impl<P: Clone> Router<P> {
    pub fn new(initial: P) -> Self {
        Self {
            stack: vec![initial],
        }
    }

    pub fn current(&self) -> &P {
        self.stack.last().expect("non-empty router stack")
    }

    pub fn current_mut(&mut self) -> &mut P {
        self.stack.last_mut().expect("non-empty router stack")
    }

    pub fn go(&mut self, page: P) {
        self.stack.push(page);
    }

    pub fn replace(&mut self, page: P) {
        if let Some(top) = self.stack.last_mut() {
            *top = page;
        }
    }

    pub fn back(&mut self) -> bool {
        if self.stack.len() > 1 {
            self.stack.pop();
            true
        } else {
            false
        }
    }
}

pub fn route_from_argv(argv: &[String]) -> CliParseOutcome {
    parse_argv(argv)
}

pub fn action_to_argv(action: &CliAction) -> Vec<String> {
    let mut out = vec!["dev".to_string()];
    match action {
        CliAction::Purge(req) => append_purge_argv(&mut out, req),
        CliAction::Config(cfg) => append_config_argv(&mut out, cfg),
        CliAction::Install(req) => append_install_argv(&mut out, req),
        other => append_agent_argv(&mut out, other),
    }
    out
}

fn append_purge_argv(out: &mut Vec<String>, req: &crate::wrappers::cli::CliPurgeReq) {
    out.push("purge".into());
    if req.log {
        out.push("--log".into());
        return;
    }
    for (on, flag) in [
        (req.dry_run, "--dry-run"),
        (req.yes, "--yes"),
        (req.all, "--all"),
        (req.verbose, "--verbose"),
    ] {
        if on {
            out.push(flag.into());
        }
    }
    if req.tmp_age != 3 {
        out.extend(["--tmp-age".into(), req.tmp_age.to_string()]);
    }
    out.extend(req.paths.iter().map(|p| p.to_string_lossy().to_string()));
}

fn append_config_argv(out: &mut Vec<String>, cfg: &CliConfigAction) {
    out.push("config".into());
    match cfg {
        CliConfigAction::List => out.push("list".into()),
        CliConfigAction::Get { key } => out.extend(["get".into(), key.clone()]),
        CliConfigAction::Set { key, value } => {
            out.extend(["set".into(), key.clone(), value.clone()])
        }
        CliConfigAction::Unset { key } => out.extend(["unset".into(), key.clone()]),
    }
}

fn append_install_argv(out: &mut Vec<String>, req: &crate::wrappers::cli::CliInstallReq) {
    out.push("install".into());
    for (on, flag) in [
        (req.yes, "--yes"),
        (req.dry_run, "--dry-run"),
        (req.uninstall, "--uninstall"),
    ] {
        if on {
            out.push(flag.into());
        }
    }
}

fn append_agent_argv(out: &mut Vec<String>, action: &CliAction) {
    match action {
        CliAction::AgentStatus(req) if !req.identify => {
            out.extend(["agent".into(), "status".into()]);
            if let Some(w) = req.warn {
                out.extend(["--warn".into(), format!("{w}B")]);
            }
            if let Some(c) = req.critical {
                out.extend(["--critical".into(), format!("{c}B")]);
            }
        }
        CliAction::AgentPlan(req) => {
            out.extend(["agent".into(), "plan".into()]);
            if let Some(lim) = req.limit {
                out.extend(["--limit".into(), lim.to_string()]);
            }
            if req.full {
                out.push("--full".into());
            }
            if req.tmp_age != 3 {
                out.extend(["--tmp-age".into(), req.tmp_age.to_string()]);
            }
            out.extend(req.paths.iter().map(|p| p.to_string_lossy().to_string()));
        }
        CliAction::AgentClean(req) => {
            out.extend(["agent".into(), "clean".into()]);
            if req.safe {
                out.push("--safe".into());
                for p in &req.path {
                    out.extend(["--path".into(), p.to_string_lossy().to_string()]);
                }
            } else {
                out.extend(req.ids.iter().cloned());
            }
            if req.global {
                out.push("--global".into());
            }
            if req.dry_run {
                out.push("--dry-run".into());
            }
        }
        CliAction::AgentSkill(req) => {
            out.extend(["agent".into(), "skill".into()]);
            if let Some(p) = &req.check {
                out.extend(["--check".into(), p.to_string_lossy().to_string()]);
            }
        }
        CliAction::AgentHook(kind) => {
            let k = match kind {
                CliHookKind::SessionStart => "session-start",
                CliHookKind::Enospc => "enospc",
            };
            out.extend(["agent".into(), "hook".into(), k.into()]);
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wrappers::cli::{
        CliCleanReq, CliInstallReq, CliPlanReq, CliPurgeReq, CliSkillReq, CliStatusReq,
    };
    use crate::wrappers::test_support::prop::*;

    fn subject() -> Router<TuiScreen> {
        Router::new(TuiScreen::Browse)
    }

    #[test]
    fn screen_router_navigates_replaces_and_goes_back() {
        let mut r = subject();
        assert_eq!(*r.current(), TuiScreen::Browse);
        r.go(TuiScreen::FilterInput {
            query: "npm".into(),
        });
        r.replace(TuiScreen::ConfirmDelete(ConfirmParams {
            selected_items: 3,
            selected_bytes: 4096,
        }));
        assert!(matches!(r.current(), TuiScreen::ConfirmDelete(_)));
        assert!(r.back());
        assert_eq!(*r.current(), TuiScreen::Browse);
        assert!(!r.back());
    }

    proptest! {
        #[test]
        fn cli_action_address_round_trips_to_same_route(
            variant in 0usize..8,
            flag in any::<bool>(),
            num in 1u64..100,
            key in "[a-z]{3,8}",
            val in "[a-z0-9]{1,8}",
        ) {
            let action = match variant {
                0 => CliAction::Purge(CliPurgeReq {
                    dry_run: flag,
                    yes: !flag,
                    tmp_age: num,
                    ..CliPurgeReq::default()
                }),
                1 => CliAction::AgentStatus(CliStatusReq {
                    warn: flag.then_some(num * 1024),
                    critical: None,
                    identify: false,
                }),
                2 => CliAction::AgentPlan(CliPlanReq {
                    paths: Vec::new(),
                    only: Vec::new(),
                    skip: Vec::new(),
                    limit: Some(num as usize),
                    fields: Vec::new(),
                    status: Vec::new(),
                    full: flag,
                    tmp_age: 3,
                    warn: None,
                    critical: None,
                }),
                3 => CliAction::AgentClean(CliCleanReq {
                    ids: vec![key.clone()],
                    safe: false,
                    path: Vec::new(),
                    only: Vec::new(),
                    skip: Vec::new(),
                    global: flag,
                    dry_run: !flag,
                }),
                4 => CliAction::AgentSkill(CliSkillReq { check: None }),
                5 => CliAction::AgentHook(if flag { CliHookKind::SessionStart } else { CliHookKind::Enospc }),
                6 => CliAction::Config(CliConfigAction::Set { key, value: val }),
                _ => CliAction::Install(CliInstallReq {
                    agent: Vec::new(),
                    yes: flag,
                    dry_run: !flag,
                    uninstall: false,
                }),
            };
            let argv = action_to_argv(&action);
            prop_assert_eq!(route_from_argv(&argv), CliParseOutcome::Action(action));
        }
    }
}
