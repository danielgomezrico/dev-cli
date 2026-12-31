use std::path::Path;
use std::sync::Arc;

use crate::commands;
use crate::commands::agent::{
    clean::CleanArgs,
    plan::{Field, PlanArgs, StatusFilter},
    SkillArgs, StatusArgs,
};
use crate::commands::install::{Agent, InstallArgs};
use crate::commands::ui::LiveBackend;
use crate::engine::agent_service::ConfigReq;
use crate::engine::candidate::Category;
use crate::engine::free_disk_space_service::{FreeDiskSpaceOptions, FreeDiskSpaceRuntime};
use crate::engine::output::{EXIT_OK, EXIT_USAGE};
use crate::engine::ram::facts::Probes;
use crate::engine::router::route_from_argv;
use crate::engine::{run_log, trash};
use crate::wrappers::analytics::{Analytics, AnalyticsEvent, LoggerAnalyticsService};
use crate::wrappers::cli::{
    CliAction, CliAgent, CliCategory, CliConfigAction, CliField, CliHookKind, CliParseOutcome,
    CliStatusFilter,
};
use crate::wrappers::clock::{Clock, SystemClock};
use crate::wrappers::di::Injector;
use crate::wrappers::env;
use crate::wrappers::fs;
use crate::wrappers::monitoring::{LoggerMonitoringService, Monitoring};
use crate::wrappers::proc_table::{ProcTable, SystemProcTable};
use crate::wrappers::process::{ProcessRunner, Runner};
use crate::wrappers::stdio::{print_out, println_out};

pub struct RuntimeServices {
    pub runner: Arc<dyn Runner + Sync>,
    pub clock: Arc<dyn Clock>,
    pub proc_table: Arc<dyn ProcTable>,
    pub person: Arc<dyn commands::free::Person>,
    pub analytics: Analytics,
    pub monitoring: Monitoring,
}

impl RuntimeServices {
    pub(super) fn probes<'a>(&'a self, home: &'a Path) -> Probes<'a> {
        Probes {
            table: self.proc_table.as_ref(),
            runner: self.runner.as_ref(),
            clock: self.clock.as_ref(),
            home,
        }
    }
}

pub fn build_injector() -> Injector {
    if env::var("DEV_LOG_DEBUG").as_deref() == Some("1") {
        crate::logger::set_debug(true);
    }
    let inj = Injector::new();
    let runner: Arc<dyn Runner + Sync> = Arc::new(ProcessRunner::new());
    let clock: Arc<dyn Clock> = Arc::new(SystemClock::new());
    let analytics = Analytics::new(vec![Arc::new(LoggerAnalyticsService::new())]);
    let monitoring = Monitoring::new(vec![Arc::new(LoggerMonitoringService::new())]);
    inj.register(RuntimeServices {
        runner,
        clock,
        proc_table: Arc::new(SystemProcTable::new()),
        person: Arc::new(commands::free::AtTerminal),
        analytics,
        monitoring,
    });
    inj
}

fn map_category(c: CliCategory) -> Category {
    match c {
        CliCategory::Projects => Category::Projects,
        CliCategory::Extras => Category::Extras,
        CliCategory::Worktrees => Category::Worktrees,
        CliCategory::Temp => Category::Temp,
        CliCategory::Logs => Category::Logs,
        CliCategory::AgentData => Category::AgentData,
        CliCategory::Apps => Category::Apps,
        CliCategory::Xcode => Category::Xcode,
        CliCategory::Android => Category::Android,
        CliCategory::Emulators => Category::Emulators,
        CliCategory::PackageCaches => Category::PackageCaches,
        CliCategory::Docker => Category::Docker,
        CliCategory::Snapshots => Category::Snapshots,
    }
}

fn map_field(f: CliField) -> Field {
    match f {
        CliField::Id => Field::Id,
        CliField::Size => Field::Size,
        CliField::Path => Field::Path,
        CliField::Status => Field::Status,
        CliField::Category => Field::Category,
        CliField::Tier => Field::Tier,
        CliField::Volume => Field::Volume,
    }
}

fn map_status(s: CliStatusFilter) -> StatusFilter {
    match s {
        CliStatusFilter::Safe => StatusFilter::Safe,
        CliStatusFilter::Global => StatusFilter::Global,
        CliStatusFilter::Blocked => StatusFilter::Blocked,
    }
}

fn map_agent(a: CliAgent) -> Agent {
    match a {
        CliAgent::Claude => Agent::Claude,
        CliAgent::Codex => Agent::Codex,
        CliAgent::Opencode => Agent::Opencode,
        CliAgent::Gemini => Agent::Gemini,
        CliAgent::Cursor => Agent::Cursor,
        CliAgent::Aider => Agent::Aider,
        CliAgent::Copilot => Agent::Copilot,
    }
}

pub fn dispatch_argv(argv: &[String], injector: &Injector) -> i32 {
    let services = injector.resolve::<RuntimeServices>();
    match route_from_argv(argv) {
        CliParseOutcome::Version => {
            println_out(env::VERSION);
            EXIT_OK
        }
        CliParseOutcome::HelpPrinted(help_text) => {
            print_out(&help_text);
            EXIT_OK
        }
        CliParseOutcome::UsageError(doc) => {
            let free = argv
                .get(1)
                .is_some_and(|a| a == "free" || a.starts_with("free-"));
            recorded_if(free, argv, &services, || {
                println_out(&doc);
                EXIT_USAGE
            })
        }
        CliParseOutcome::Action(action) => {
            let free = match &action {
                CliAction::Free(_) | CliAction::Ram(_) | CliAction::Ui(_) => true,
                CliAction::FreeDiskSpace(req) => !req.log,
                _ => false,
            };
            recorded_if(free, argv, &services, || {
                services
                    .monitoring
                    .measure("cli_dispatch", || run_action(action, &services))
            })
        }
    }
}

fn recorded_if(
    wanted: bool,
    argv: &[String],
    services: &RuntimeServices,
    run: impl FnOnce() -> i32,
) -> i32 {
    if !wanted {
        return run();
    }
    run_log::recorded(&trash::cache_dir(), argv, services.clock.now_system(), run)
}

fn run_action(action: CliAction, services: &RuntimeServices) -> i32 {
    match action {
        CliAction::Free(req) => commands::free::run(
            &commands::free::FreeArgs {
                paths: req.paths,
                only: req.only.into_iter().map(map_category).collect(),
                skip: req.skip.into_iter().map(map_category).collect(),
                limit: req.limit,
                dry_run: req.dry_run,
            },
            &services.probes(&fs::home_dir()),
            services.person.as_ref(),
        ),
        CliAction::Ui(req) => commands::ui::run(LiveBackend {
            runner: Arc::clone(&services.runner),
            clock: Arc::clone(&services.clock),
            table: Arc::clone(&services.proc_table),
            home: fs::home_dir(),
            paths: req.paths,
            only: req.only.into_iter().map(map_category).collect(),
        }),
        CliAction::FreeDiskSpace(req) => run_free_disk_space_action(req, services),
        CliAction::Config(act) => {
            let mapped = match act {
                CliConfigAction::List => ConfigReq::List,
                CliConfigAction::Get { key } => ConfigReq::Get { key },
                CliConfigAction::Set { key, value } => ConfigReq::Set { key, value },
                CliConfigAction::Unset { key } => ConfigReq::Unset { key },
            };
            commands::config::run(&mapped)
        }
        CliAction::Install(req) => commands::install::run(&InstallArgs {
            agent: req.agent.into_iter().map(map_agent).collect(),
            yes: req.yes,
            dry_run: req.dry_run,
            uninstall: req.uninstall,
        }),
        CliAction::Ram(req) => super::ram::run(req, services),
        other => run_agent_action(other, services),
    }
}

fn run_free_disk_space_action(
    req: crate::wrappers::cli::CliFreeDiskSpaceReq,
    services: &RuntimeServices,
) -> i32 {
    let opts = FreeDiskSpaceOptions {
        paths: req.paths,
        dry_run: req.dry_run,
        yes: req.yes,
        all: req.all,
        only: req.only.into_iter().map(map_category).collect(),
        skip: req.skip.into_iter().map(map_category).collect(),
        tmp_age: req.tmp_age,
        verbose: req.verbose,
        log: req.log,
    };
    let rt = FreeDiskSpaceRuntime::new(services.runner.as_ref());
    let code = commands::free_disk_space::run(&opts, &rt);
    if code == 0 && !opts.dry_run && !opts.log {
        services
            .analytics
            .emit(AnalyticsEvent::FreeDiskSpaceCompleted {
                items_deleted: 0,
                bytes_freed: 0,
            });
    }
    code
}

fn run_agent_action(action: CliAction, services: &RuntimeServices) -> i32 {
    match action {
        CliAction::AgentStatus(req) => commands::agent::status(
            &StatusArgs {
                warn: req.warn,
                critical: req.critical,
            },
            req.identify,
        ),
        CliAction::AgentPlan(req) => commands::agent::plan::run(
            &PlanArgs {
                paths: req.paths,
                only: req.only.into_iter().map(map_category).collect(),
                skip: req.skip.into_iter().map(map_category).collect(),
                limit: req.limit,
                fields: req.fields.into_iter().map(map_field).collect(),
                status: req.status.into_iter().map(map_status).collect(),
                full: req.full,
                tmp_age: req.tmp_age,
                warn: req.warn,
                critical: req.critical,
            },
            services.runner.as_ref(),
        ),
        CliAction::AgentClean(req) => commands::agent::clean::run(
            &CleanArgs {
                ids: req.ids,
                safe: req.safe,
                path: req.path,
                only: req.only.into_iter().map(map_category).collect(),
                skip: req.skip.into_iter().map(map_category).collect(),
                global: req.global,
                dry_run: req.dry_run,
            },
            services.runner.as_ref(),
        ),
        CliAction::AgentSkill(req) => commands::agent::skill(&SkillArgs { check: req.check }),
        CliAction::AgentHook(CliHookKind::SessionStart) => {
            commands::agent::hook::run_session_start(&services.proc_table.memory())
        }
        CliAction::AgentHook(CliHookKind::Enospc) => commands::agent::hook::run_enospc(),
        _ => EXIT_USAGE,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::logger::scrub_secrets;
    use crate::wrappers::clock::FakeClock;
    use crate::wrappers::monitoring::MonitoringService;
    use crate::wrappers::proc_table::FakeProcTable;
    use crate::wrappers::process::FakeRunner;
    use crate::wrappers::stdio::with_captured_io;
    use crate::wrappers::test_support::prop::*;
    use std::sync::Mutex;

    struct RecordingMon {
        ops: Mutex<Vec<String>>,
    }

    impl MonitoringService for RecordingMon {
        fn report_error(&self, _scope: &str, _message: &str) {}

        fn record_operation(&self, operation: &str, _duration_ms: u64) {
            self.ops.lock().unwrap().push(operation.to_string());
        }
    }

    fn subject() -> (Injector, Arc<RecordingMon>) {
        let mon_sink = Arc::new(RecordingMon {
            ops: Mutex::new(Vec::new()),
        });
        let base = build_injector();
        let scoped = base.override_with(RuntimeServices {
            runner: Arc::new(FakeRunner::new()),
            clock: Arc::new(FakeClock::new(1_700_000_000)),
            proc_table: Arc::new(FakeProcTable::new(Vec::new(), 1)),
            person: Arc::new(commands::free::AtTerminal),
            analytics: Analytics::default(),
            monitoring: Monitoring::new(vec![mon_sink.clone()]),
        });
        (scoped, mon_sink)
    }

    fn arb_cli_category() -> impl Strategy<Value = CliCategory> {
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
        ])
    }

    fn arb_cli_field() -> impl Strategy<Value = CliField> {
        prop_sample::select(vec![
            CliField::Id,
            CliField::Size,
            CliField::Path,
            CliField::Status,
            CliField::Category,
            CliField::Tier,
            CliField::Volume,
        ])
    }

    fn arb_cli_status_filter() -> impl Strategy<Value = CliStatusFilter> {
        prop_sample::select(vec![
            CliStatusFilter::Safe,
            CliStatusFilter::Global,
            CliStatusFilter::Blocked,
        ])
    }

    fn arb_cli_agent() -> impl Strategy<Value = CliAgent> {
        prop_sample::select(vec![
            CliAgent::Claude,
            CliAgent::Codex,
            CliAgent::Opencode,
            CliAgent::Gemini,
            CliAgent::Cursor,
            CliAgent::Aider,
            CliAgent::Copilot,
        ])
    }

    #[test]
    fn logger_scrubs_embedded_vault_refs_and_container_dispatches_version_and_errors() {
        assert_eq!(
            scrub_secrets("CFG=op://proj-cli-dev/item/val {\"api_token\":\"shh\"} ok=1"),
            "CFG=op://[REDACTED] {\"api_token\":[REDACTED] ok=1"
        );
        let (inj, mon) = subject();
        let (code, out, _) =
            with_captured_io("", || dispatch_argv(&["dev".into(), "-V".into()], &inj));
        assert_eq!(code, EXIT_OK);
        assert_eq!(out.trim(), env::VERSION);
        assert!(mon.ops.lock().unwrap().is_empty());
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(16))]

        #[test]
        fn scrub_secrets_redacts_every_secret_key_and_op_uri_and_is_idempotent(
            prefix in "[a-z]{1,6}",
            kw_idx in 0usize..4,
            mixed_case in any::<bool>(),
            use_colon in any::<bool>(),
            secret_suffix in "[A-Za-z0-9/_-]{6,18}",
            vault_item in "[a-z0-9_-]{3,12}/[a-z0-9_-]{3,12}",
            safe_key in "(count|limit|mode|path|items)",
            safe_val in "[a-z0-9/._-]{1,10}",
        ) {
            let secret_val = format!("sec_{secret_suffix}");
            prop_assume!(!secret_val.contains("REDACTED"));
            prop_assume!(!vault_item.contains("REDACTED"));
            prop_assume!(!safe_val.contains(&vault_item));
            let kw = ["key", "token", "secret", "password"][kw_idx];
            let kw_cased = if mixed_case {
                kw.to_ascii_uppercase()
            } else {
                kw.to_string()
            };
            let sep = if use_colon { ':' } else { '=' };
            let raw = format!(
                "{prefix}_{kw_cased}{sep}{secret_val} REF=op://proj-cli-dev/{vault_item} (op://proj-cli-dev/{vault_item}) https://example.com/{safe_val} {safe_key}={safe_val}"
            );
            let scrubbed = scrub_secrets(&raw);
            prop_assert!(!scrubbed.contains(&secret_val), "{scrubbed}");
            prop_assert!(!scrubbed.contains(&vault_item), "{scrubbed}");
            prop_assert!(
                scrubbed.contains(&format!("https://example.com/{safe_val}")),
                "{scrubbed}"
            );
            prop_assert!(scrubbed.contains(&format!("{safe_key}={safe_val}")), "{scrubbed}");
            prop_assert_eq!(scrub_secrets(&scrubbed), scrubbed);
        }

        #[test]
        fn cli_enum_mappers_preserve_distinctness_and_invalid_argv_exits_usage(
            c1 in arb_cli_category(),
            c2 in arb_cli_category(),
            f1 in arb_cli_field(),
            f2 in arb_cli_field(),
            s1 in arb_cli_status_filter(),
            s2 in arb_cli_status_filter(),
            a1 in arb_cli_agent(),
            a2 in arb_cli_agent(),
            bad_flag in "[a-z]{4,10}",
        ) {
            prop_assert_eq!(map_category(c1) == map_category(c2), c1 == c2);
            prop_assert_eq!(map_field(f1) == map_field(f2), f1 == f2);
            prop_assert_eq!(map_status(s1) == map_status(s2), s1 == s2);
            prop_assert_eq!(map_agent(a1) == map_agent(a2), a1 == a2);

            let (inj, mon) = subject();
            let argv = vec!["dev".to_string(), format!("--unknown-{bad_flag}")];
            let (code, out, _) = with_captured_io("", || dispatch_argv(&argv, &inj));
            prop_assert_eq!(code, EXIT_USAGE);
            prop_assert!(out.contains("error:"));
            prop_assert!(mon.ops.lock().unwrap().is_empty());
        }
    }
}
