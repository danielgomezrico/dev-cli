use std::sync::Arc;

use crate::commands;
use crate::commands::agent::{
    clean::CleanArgs,
    plan::{Field, PlanArgs, StatusFilter},
    SkillArgs, StatusArgs,
};
use crate::commands::install::{Agent, InstallArgs};
use crate::engine::agent_service::ConfigReq;
use crate::engine::candidate::Category;
use crate::engine::output::{EXIT_OK, EXIT_USAGE};
use crate::engine::purge_service::{PurgeOptions, PurgeRuntime};
use crate::engine::router::route_from_argv;
use crate::wrappers::analytics::{Analytics, AnalyticsEvent, LoggerAnalyticsService};
use crate::wrappers::cli::{
    CliAction, CliAgent, CliCategory, CliConfigAction, CliField, CliHookKind, CliParseOutcome,
    CliStatusFilter,
};
use crate::wrappers::clock::{Clock, SystemClock};
use crate::wrappers::di::Injector;
use crate::wrappers::env;
use crate::wrappers::monitoring::{LoggerMonitoringService, Monitoring};
use crate::wrappers::process::{ProcessRunner, Runner};
use crate::wrappers::stdio::{print_out, println_out};

pub struct RuntimeServices {
    pub runner: Arc<dyn Runner + Sync>,
    pub clock: Arc<dyn Clock>,
    pub analytics: Analytics,
    pub monitoring: Monitoring,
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
            println_out(&doc);
            EXIT_USAGE
        }
        CliParseOutcome::Action(action) => services
            .monitoring
            .measure("cli_dispatch", || run_action(action, &services)),
    }
}

fn run_action(action: CliAction, services: &RuntimeServices) -> i32 {
    match action {
        CliAction::Purge(req) => run_purge_action(req, services),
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
        other => run_agent_action(other, services),
    }
}

fn run_purge_action(req: crate::wrappers::cli::CliPurgeReq, services: &RuntimeServices) -> i32 {
    let opts = PurgeOptions {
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
    let rt = PurgeRuntime::new(services.runner.as_ref());
    let code = commands::purge::run(&opts, &rt);
    if code == 0 && !opts.dry_run && !opts.log {
        services.analytics.emit(AnalyticsEvent::PurgeCompleted {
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
            commands::agent::hook::run_session_start()
        }
        CliAction::AgentHook(CliHookKind::Enospc) => commands::agent::hook::run_enospc(),
        _ => EXIT_USAGE,
    }
}
