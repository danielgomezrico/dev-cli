use crate::wrappers::cli::{
    parse_argv, CliAction, CliAgent, CliCategory, CliConfigAction, CliField, CliHookKind,
    CliParseOutcome, CliStatusFilter,
};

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
        CliAction::Free(req) => append_free_argv(&mut out, req),
        CliAction::Ui(req) => {
            out.push("ui".into());
            out.extend(req.paths.iter().map(|p| p.to_string_lossy().into_owned()));
            push_csv(&mut out, "--only", &req.only, category_slug);
        }
        CliAction::FreeDiskSpace(req) => append_free_disk_space_argv(&mut out, req),
        CliAction::Config(cfg) => append_config_argv(&mut out, cfg),
        CliAction::Install(req) => append_install_argv(&mut out, req),
        other => append_agent_argv(&mut out, other),
    }
    out
}

fn category_slug(c: CliCategory) -> &'static str {
    match c {
        CliCategory::Projects => "projects",
        CliCategory::Extras => "extras",
        CliCategory::Worktrees => "worktrees",
        CliCategory::Temp => "temp",
        CliCategory::Logs => "logs",
        CliCategory::AgentData => "agent-data",
        CliCategory::Apps => "apps",
        CliCategory::Xcode => "xcode",
        CliCategory::Android => "android",
        CliCategory::Emulators => "emulators",
        CliCategory::PackageCaches => "package-caches",
        CliCategory::Docker => "docker",
        CliCategory::Snapshots => "snapshots",
    }
}

fn field_slug(f: CliField) -> &'static str {
    match f {
        CliField::Id => "id",
        CliField::Size => "size",
        CliField::Path => "path",
        CliField::Status => "status",
        CliField::Category => "category",
        CliField::Tier => "tier",
        CliField::Volume => "volume",
    }
}

fn status_slug(s: CliStatusFilter) -> &'static str {
    match s {
        CliStatusFilter::Safe => "safe",
        CliStatusFilter::Global => "global",
        CliStatusFilter::Blocked => "blocked",
    }
}

fn agent_slug(a: CliAgent) -> &'static str {
    match a {
        CliAgent::Claude => "claude",
        CliAgent::Codex => "codex",
        CliAgent::Opencode => "opencode",
        CliAgent::Gemini => "gemini",
        CliAgent::Cursor => "cursor",
        CliAgent::Aider => "aider",
        CliAgent::Copilot => "copilot",
    }
}

fn push_csv<T: Copy>(out: &mut Vec<String>, flag: &str, vals: &[T], fmt: fn(T) -> &'static str) {
    if !vals.is_empty() {
        let joined = vals.iter().copied().map(fmt).collect::<Vec<_>>().join(",");
        out.extend([flag.to_string(), joined]);
    }
}

fn append_free_argv(out: &mut Vec<String>, req: &crate::wrappers::cli::CliFreeReq) {
    out.push("free".into());
    if req.dry_run {
        out.push("--dry-run".into());
    }
    push_csv(out, "--only", &req.only, category_slug);
    push_csv(out, "--skip", &req.skip, category_slug);
    if req.limit != 20 {
        out.extend(["--limit".into(), req.limit.to_string()]);
    }
    out.extend(req.paths.iter().map(|p| p.to_string_lossy().to_string()));
}

fn append_free_disk_space_argv(
    out: &mut Vec<String>,
    req: &crate::wrappers::cli::CliFreeDiskSpaceReq,
) {
    out.push("free-disk-space".into());
    if req.log {
        out.push("--log".into());
    } else {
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
    }
    push_csv(out, "--only", &req.only, category_slug);
    push_csv(out, "--skip", &req.skip, category_slug);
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
    push_csv(out, "--agent", &req.agent, agent_slug);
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
            push_csv(out, "--only", &req.only, category_slug);
            push_csv(out, "--skip", &req.skip, category_slug);
            if let Some(lim) = req.limit {
                out.extend(["--limit".into(), lim.to_string()]);
            }
            push_csv(out, "--fields", &req.fields, field_slug);
            push_csv(out, "--status", &req.status, status_slug);
            if req.full {
                out.push("--full".into());
            }
            if req.tmp_age != 3 {
                out.extend(["--tmp-age".into(), req.tmp_age.to_string()]);
            }
            if let Some(w) = req.warn {
                out.extend(["--warn".into(), format!("{w}B")]);
            }
            if let Some(c) = req.critical {
                out.extend(["--critical".into(), format!("{c}B")]);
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
                push_csv(out, "--only", &req.only, category_slug);
                push_csv(out, "--skip", &req.skip, category_slug);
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
        CliCleanReq, CliFreeDiskSpaceReq, CliFreeReq, CliInstallReq, CliPlanReq, CliSkillReq,
        CliStatusReq,
    };
    use crate::wrappers::cli_types::CliUiReq;
    use crate::wrappers::test_support::prop::*;
    use std::path::PathBuf;

    fn subject() -> Router<TuiScreen> {
        Router::new(TuiScreen::Browse)
    }

    fn subject_at(initial: TuiScreen) -> Router<TuiScreen> {
        Router::new(initial)
    }

    fn arb_tui_screen() -> impl Strategy<Value = TuiScreen> {
        prop_oneof![
            Just(TuiScreen::Browse),
            "[a-z0-9_-]{0,12}".prop_map(|query| TuiScreen::FilterInput { query }),
            (0usize..5_000, any::<u64>()).prop_map(|(selected_items, selected_bytes)| {
                TuiScreen::ConfirmDelete(ConfirmParams {
                    selected_items,
                    selected_bytes,
                })
            }),
        ]
    }

    fn arb_categories() -> impl Strategy<Value = Vec<CliCategory>> {
        collection::vec(
            prop_sample::select(vec![
                CliCategory::Projects,
                CliCategory::Extras,
                CliCategory::Worktrees,
                CliCategory::Temp,
                CliCategory::Logs,
                CliCategory::AgentData,
                CliCategory::Apps,
                CliCategory::Xcode,
                CliCategory::Android,
                CliCategory::Emulators,
                CliCategory::PackageCaches,
                CliCategory::Docker,
                CliCategory::Snapshots,
            ]),
            0..4,
        )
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
        #![proptest_config(ProptestConfig::with_cases(32))]

        #[test]
        fn router_stack_operations_match_non_empty_history_model(
            initial in arb_tui_screen(),
            ops in collection::vec((0u8..3, arb_tui_screen()), 0..40),
        ) {
            let mut router = subject_at(initial.clone());
            let mut model = vec![initial];
            for (kind, screen) in ops {
                match kind {
                    0 => {
                        router.go(screen.clone());
                        model.push(screen);
                    }
                    1 => {
                        router.replace(screen.clone());
                        *model.last_mut().unwrap() = screen;
                    }
                    _ => {
                        let popped = router.back();
                        let expected_popped = if model.len() > 1 {
                            model.pop();
                            true
                        } else {
                            false
                        };
                        prop_assert_eq!(popped, expected_popped);
                    }
                }
                prop_assert_eq!(router.current(), model.last().unwrap());
            }
        }

        #[test]
        fn cli_action_address_round_trips_to_same_route(
            variant in 0usize..10,
            flag in any::<bool>(),
            use_only in any::<bool>(),
            cats in arb_categories(),
            num in 1u64..u64::MAX,
            key in "[a-z]{3,8}",
            val in "[a-z0-9]{1,8}",
        ) {
            let (only, skip) = if use_only {
                (cats, Vec::new())
            } else {
                (Vec::new(), cats)
            };
            let action = match variant {
                0 => CliAction::FreeDiskSpace(CliFreeDiskSpaceReq {
                    paths: vec![PathBuf::from(format!("/tmp/{key}"))],
                    dry_run: flag,
                    yes: !flag,
                    only,
                    skip,
                    tmp_age: num,
                    ..CliFreeDiskSpaceReq::default()
                }),
                1 => CliAction::AgentStatus(CliStatusReq {
                    warn: flag.then_some(num),
                    critical: (!flag).then_some(num),
                    identify: false,
                }),
                2 => CliAction::AgentPlan(CliPlanReq {
                    paths: vec![PathBuf::from(format!("/tmp/{key}"))],
                    only,
                    skip,
                    limit: Some((num % 500) as usize),
                    fields: vec![CliField::Id, CliField::Size, CliField::Path],
                    status: vec![CliStatusFilter::Safe, CliStatusFilter::Blocked],
                    full: flag,
                    tmp_age: num,
                    warn: flag.then_some(num),
                    critical: (!flag).then_some(num),
                }),
                3 => CliAction::AgentClean(if flag {
                    CliCleanReq {
                        ids: Vec::new(),
                        safe: true,
                        path: vec![PathBuf::from(format!("/tmp/{key}"))],
                        only,
                        skip,
                        global: flag,
                        dry_run: !flag,
                    }
                } else {
                    CliCleanReq {
                        ids: vec![key.clone()],
                        safe: false,
                        path: Vec::new(),
                        only: Vec::new(),
                        skip: Vec::new(),
                        global: flag,
                        dry_run: !flag,
                    }
                }),
                4 => CliAction::AgentSkill(CliSkillReq {
                    check: flag.then(|| PathBuf::from(format!("/tmp/{key}.md"))),
                }),
                5 => CliAction::AgentHook(if flag {
                    CliHookKind::SessionStart
                } else {
                    CliHookKind::Enospc
                }),
                7 => CliAction::Free(CliFreeReq {
                    paths: vec![PathBuf::from(format!("/tmp/{key}"))],
                    only,
                    skip,
                    limit: (num % 500) as usize,
                    dry_run: flag,
                }),
                8 => CliAction::Ui(CliUiReq {
                    paths: vec![PathBuf::from(format!("/tmp/{key}"))],
                    only,
                }),
                6 => CliAction::Config(CliConfigAction::Set { key, value: val }),
                _ => CliAction::Install(CliInstallReq {
                    agent: vec![CliAgent::Claude, CliAgent::Codex, CliAgent::Gemini],
                    yes: flag,
                    dry_run: !flag,
                    uninstall: flag,
                }),
            };
            let argv = action_to_argv(&action);
            prop_assert_eq!(route_from_argv(&argv), CliParseOutcome::Action(action));
        }
    }
}
