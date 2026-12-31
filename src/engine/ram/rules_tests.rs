use std::time::SystemTime;

use super::clean;
use super::facts::{Facts, Probes};
use super::item::{Action, Kind, RamItem, Status};
use super::mothers::{FactsMother, ProcMother, HOUR, NOW_S};
use super::rules::classify;
use super::sources::{self, LoadedModel, Sockets};
use crate::wrappers::clock::FakeClock;
use crate::wrappers::proc_table::{FakeProcTable, ProcInfo, Signal};
use crate::wrappers::process::{FakeRunner, RunResult};
use crate::wrappers::test_support::prop::*;
use crate::wrappers::test_support::TempSandbox;

const SELF: i32 = 900;

fn subject(facts: &Facts) -> Vec<RamItem> {
    classify(facts)
}

fn only(facts: &Facts) -> RamItem {
    let mut items = subject(facts);
    assert_eq!(items.len(), 1, "{items:?}");
    items.remove(0)
}

fn facts(procs: Vec<ProcInfo>) -> Facts {
    FactsMother::of(procs, SELF)
}

#[test]
fn leftovers_of_agents_are_safe_with_their_whole_tree() {
    for args in [
        "node server.js",
        "/usr/bin/python3.12 -m worker",
        "esbuild --service=0.21",
        "next-server",
        "vitest run",
        "workerd serve",
        "mcp-server-darwin-arm64 --stdio",
        "/x/chrome-headless-shell --headless",
        "/sdk/flutter_tester --run",
        "/bin/zsh -c source /h/.claude/shell-snapshots/s.sh",
    ] {
        let f = facts(vec![
            ProcMother::old(10, 1, args),
            ProcMother::old(11, 10, "sleep-helper"),
        ]);
        let item = only(&f);
        assert_eq!(
            (item.kind, item.status),
            (Kind::Orphan, Status::Safe),
            "{args}"
        );
        assert_eq!(item.procs.len(), 2);
        assert_eq!(item.bytes, 20 << 20);
    }
}

#[test]
fn process_with_a_parent_or_from_launchd_or_of_another_user_is_not_a_leftover() {
    let mut f = facts(vec![
        ProcMother::old(10, 5, "node a.js"),
        ProcMother::old(5, 1, "/bin/zsh"),
        ProcMother::old(20, 1, "node service.js"),
        ProcInfo {
            uid: 0,
            ..ProcMother::old(30, 1, "node root.js")
        },
    ]);
    f.launchd.insert(20, "com.me.service".into());
    assert!(subject(&f).is_empty());
}

#[test]
fn young_leftover_is_blocked_and_one_in_use_only_asks() {
    let young = facts(vec![ProcMother::aged(10, 1, "node a.js", HOUR - 1)]);
    assert_eq!(only(&young).status, Status::Blocked);

    let mut busy = facts(vec![ProcMother::old(10, 1, "node a.js")]);
    busy.busy.insert(10);
    assert_eq!(only(&busy).status, Status::Ask);

    let mut serving = facts(vec![ProcMother::old(10, 1, "node a.js")]);
    let port = Sockets {
        listening: vec!["3000".into()],
        connected: false,
    };
    serving.sockets = Some([(10, port)].into());
    let item = only(&serving);
    assert_eq!(item.status, Status::Ask);
    assert!(item.why.contains("3000"));

    let mut unknown = facts(vec![ProcMother::old(10, 1, "node a.js")]);
    unknown.sockets = None;
    assert_eq!(only(&unknown).status, Status::Ask);
}

#[test]
fn leftover_that_holds_a_protected_process_is_blocked() {
    for inner in [
        "/opt/adb server",
        "claude --resume x",
        "tmux",
        "qemu-system-aarch64",
        "lightpanda",
    ] {
        let f = facts(vec![
            ProcMother::old(10, 1, "node a.js"),
            ProcMother::old(11, 10, inner),
        ]);
        let orphan = subject(&f)
            .into_iter()
            .find(|i| i.procs.iter().any(|p| p.pid == 10));
        assert!(
            orphan.is_none_or(|i| i.status == Status::Blocked),
            "{inner}"
        );
    }
    let mut named = facts(vec![ProcMother::old(10, 1, "node my-watcher.js")]);
    named.limits.protect = vec!["My-Watcher".into()];
    assert!(subject(&named).is_empty());
}

fn session(children: &[&str], status: &str, idle_s: u64) -> Facts {
    let claude = ProcMother::old(10, 5, "claude");
    let record = FactsMother::session(&claude, status, idle_s);
    let mut procs = vec![ProcMother::old(5, 1, "/bin/zsh"), claude];
    for (i, args) in children.iter().enumerate() {
        procs.push(ProcMother::old(20 + i as i32, 10, args));
    }
    let mut f = facts(procs);
    f.sessions.push(record);
    f
}

#[test]
fn session_idle_for_hours_is_safe_and_says_how_to_resume() {
    let item = only(&session(&["npm exec docs-mcp"], "idle", 5 * HOUR));
    assert_eq!((item.kind, item.status), (Kind::Session, Status::Safe));
    assert_eq!(item.procs.len(), 2);
    assert_eq!(
        item.session.map(|s| s.resume_command()).as_deref(),
        Some("cd '/work/shop' && claude --resume abc-123")
    );
}

#[test]
fn busy_or_waiting_session_or_one_that_runs_a_tool_is_blocked_with_its_servers() {
    for (children, status) in [
        (vec!["npm exec docs-mcp"], "busy"),
        (vec!["npm exec docs-mcp"], "waiting"),
        (vec!["npm exec docs-mcp", "/bin/zsh -c make"], "idle"),
        (
            vec!["/bin/zsh -c source /h/.claude/shell-snapshots/a.sh && docs-mcp"],
            "idle",
        ),
    ] {
        let item = only(&session(&children, status, 9 * HOUR));
        assert_eq!(item.status, Status::Blocked, "{children:?} {status}");
    }
}

#[test]
fn servers_of_a_shortly_idle_session_only_ask() {
    let items = subject(&session(&["npm exec docs-mcp"], "idle", HOUR));
    let of = |kind: Kind| items.iter().find(|i| i.kind == kind).unwrap();
    assert_eq!(of(Kind::Session).status, Status::Blocked);
    assert_eq!(of(Kind::Mcp).status, Status::Ask);
    assert_eq!(of(Kind::Mcp).procs.len(), 1);
}

#[test]
fn herdr_state_wins_over_the_session_record() {
    let mut f = session(&[], "idle", 9 * HOUR);
    f.terminals.push(FactsMother::terminal(5, "working", 0));
    assert_eq!(only(&f).status, Status::Blocked);
    f.terminals = vec![FactsMother::terminal(5, "idle", 9 * HOUR)];
    let item = only(&f);
    assert_eq!(item.status, Status::Safe);
    assert_eq!(
        item.action,
        Action::CloseTerminal {
            address: "t5".into()
        }
    );
}

#[test]
fn reused_pid_or_unknown_idleness_is_never_safe() {
    let mut reused = session(&[], "idle", 9 * HOUR);
    reused.sessions[0].started_s = Some(NOW_S - 9);
    assert_eq!(only(&reused).status, Status::Blocked);
    let mut unknown = session(&[], "idle", 9 * HOUR);
    unknown.sessions[0].since_ms = None;
    assert_eq!(only(&unknown).status, Status::Blocked);
}

#[test]
fn build_daemon_and_model_are_safe_only_when_nobody_uses_them() {
    let daemon = "java org.gradle.launcher.daemon.bootstrap.GradleDaemon 8";
    let mut f = facts(vec![ProcMother::old(10, 1, daemon)]);
    assert_eq!(only(&f).status, Status::Safe);
    let used = Sockets {
        listening: Vec::new(),
        connected: true,
    };
    f.sockets = Some([(10, used)].into());
    assert_eq!(only(&f).status, Status::Blocked);

    for (busy, status) in [(false, Status::Safe), (true, Status::Blocked)] {
        let mut f = facts(vec![ProcMother::old(10, 1, "llama-server --port 5005")]);
        f.models.push(LoadedModel {
            name: "coder".into(),
            port: 5005,
            busy,
        });
        assert_eq!(only(&f).status, status);
    }
}

#[test]
fn apps_and_services_only_ask_and_small_ones_are_left_out() {
    let mut f = facts(vec![
        ProcMother::app(10, "Notes"),
        ProcInfo {
            bytes: 1,
            ..ProcMother::app(11, "Tiny")
        },
        ProcMother::old(20, 1, "node gateway.js"),
    ]);
    f.launchd.insert(20, "com.me.gateway".into());
    f.login_items.insert("com.me.gateway".into());
    f.limits.app_min = 1 << 20;
    let items = subject(&f);
    assert!(items.iter().all(|i| i.status == Status::Ask));
    let mut names: Vec<_> = items.iter().map(|i| i.name.as_str()).collect();
    names.sort_unstable();
    assert_eq!(names, ["Notes", "com.me.gateway"]);
}

#[test]
fn app_or_daemon_that_hosts_an_agent_is_blocked() {
    let hosted = facts(vec![
        ProcMother::app(10, "Editor"),
        ProcMother::old(11, 10, "/bin/zsh"),
        ProcMother::old(12, 11, "aider"),
    ]);
    let app = subject(&hosted)
        .into_iter()
        .find(|i| i.kind == Kind::App)
        .expect("app");
    assert_eq!(
        (app.status, app.why.as_str()),
        (Status::Blocked, "runs aider")
    );

    let above = facts(vec![
        ProcMother::old(10, 1, "java GradleDaemon"),
        ProcMother::old(SELF, 10, "dev"),
    ]);
    assert_eq!(only(&above).why, "you run inside it");
}

#[test]
fn helper_of_another_app_does_not_block_the_browser_that_started_it() {
    let f = facts(vec![
        ProcMother::app(10, "Browser"),
        ProcInfo {
            ppid: 10,
            ..ProcMother::app(11, "Vault")
        },
        ProcMother::app(20, "Vault"),
    ]);
    let items = subject(&f);
    assert_eq!(items.len(), 2);
    for item in &items {
        assert_eq!(
            (item.status, item.procs.len()),
            (Status::Ask, 1),
            "{item:?}"
        );
    }
}

struct World {
    table: FakeProcTable,
    runner: FakeRunner,
    clock: FakeClock,
    home: TempSandbox,
}

impl World {
    fn new(procs: Vec<ProcInfo>) -> Self {
        Self {
            table: FakeProcTable::new(procs, SELF),
            runner: FakeRunner::new(),
            clock: FakeClock::new(NOW_S),
            home: TempSandbox::new(),
        }
    }

    fn probes(&self) -> Probes<'_> {
        Probes {
            table: &self.table,
            runner: &self.runner,
            clock: &self.clock,
            home: self.home.path(),
        }
    }

    fn items(&self) -> Vec<RamItem> {
        self.runner.on_run(
            "/usr/sbin/lsof",
            RunResult::new(1, String::new(), String::new()),
        );
        classify(&Facts::gather(&self.probes(), FactsMother::limits()))
    }
}

#[test]
fn clean_ends_the_tree_forces_the_stubborn_and_logs_it() {
    let world = World::new(vec![
        ProcMother::old(10, 1, "node a.js"),
        ProcMother::old(11, 10, "helper"),
        ProcMother::old(50, 1, "/bin/zsh"),
    ]);
    world.table.ignore_term(11);
    let items = world.items();
    let rows = clean::free(&world.probes(), &items);
    assert!(rows.iter().all(|r| r.freed), "{rows:?}");
    assert!(!world.table.is_alive(10) && !world.table.is_alive(11));
    assert!(world.table.is_alive(50));
    assert_eq!(
        world.table.signals(),
        [(11, Signal::Term), (10, Signal::Term), (11, Signal::Kill)]
    );
    let log = clean::write_log(world.home.path(), SystemTime::UNIX_EPOCH, &rows).unwrap();
    assert!(crate::wrappers::fs::read_to_string(&log)
        .unwrap()
        .contains("node a.js"));
}

#[test]
fn clean_never_signals_a_reused_pid() {
    let world = World::new(vec![ProcMother::old(10, 1, "node a.js")]);
    let items = world.items();
    world.table.put(ProcMother::aged(10, 1, "vim", 1));
    clean::free(&world.probes(), &items);
    assert!(world.table.signals().is_empty());
}

#[test]
fn app_that_stays_open_and_service_that_will_not_stop_are_never_forced() {
    let world = World::new(vec![
        ProcMother::app(10, "Notes"),
        ProcMother::old(20, 1, "node gateway.js"),
    ]);
    let mut f = facts(world_procs(&world));
    f.launchd.insert(20, "com.me.gateway".into());
    f.login_items.insert("com.me.gateway".into());
    f.limits.app_min = 1;
    let items = subject(&f);
    assert_eq!(items.len(), 2);
    let rows = clean::free(&world.probes(), &items);
    assert!(rows.iter().all(|r| !r.freed && r.bytes == 0));
    assert!(world.table.signals().is_empty());
}

fn world_procs(world: &World) -> Vec<ProcInfo> {
    use crate::wrappers::proc_table::ProcTable;
    world.table.list()
}

#[test]
fn recorded_tool_outputs_are_understood() {
    let sockets = sources::parse_sockets(
        "p10\nf3\nn127.0.0.1:3000\nTST=LISTEN\nf4\nn[::1]:3000\nTST=LISTEN\np11\nf5\nn1.1.1.1:5->2.2.2.2:443\nTST=ESTABLISHED",
    );
    assert_eq!(sockets[&10].listening, ["3000"]);
    assert!(sockets[&11].connected);
    let jobs = sources::parse_launchd("PID\tStatus\tLabel\n-\t0\tcom.off\n42\t0\tcom.on");
    assert_eq!(jobs, [(42, "com.on".to_string())].into());
    let s = sources::parse_claude_session(
        r#"{"pid":7,"procStart":"Thu Dec  1 08:09:10 2026","status":"idle","kind":"interactive","sessionId":"s","cwd":"/w","statusUpdatedAt":5}"#,
    )
    .unwrap();
    assert_eq!(s.started_s, Some(1_796_112_550));
    let models = r#"{"data":[{"id":"m","status":{"value":"loaded","args":["--port","5005"]}},{"id":"n","status":{"value":"unloaded"}}]}"#;
    assert_eq!(
        sources::parse_loaded_models(models),
        [("m".to_string(), 5005)]
    );
    assert!(sources::slots_are_idle(r#"[{"is_processing":false}]"#));
    assert!(!sources::slots_are_idle(r#"[{"is_processing":true}]"#));
    assert!(!sources::slots_are_idle("oops"));
}

fn arb_procs() -> impl Strategy<Value = Vec<ProcInfo>> {
    const ARGS: [&str; 12] = [
        "node a.js",
        "python3 x.py",
        "claude",
        "codex",
        "/opt/adb server",
        "tmux",
        "qemu-system-x86",
        "herdr-core",
        "/bin/zsh",
        "npm exec docs-mcp",
        "java GradleDaemon",
        "chrome-headless-shell",
    ];
    collection::vec(
        (0..ARGS.len(), 0usize..40, 0u64..200_000, any::<bool>()),
        1..40,
    )
    .prop_map(|rows| {
        rows.into_iter()
            .enumerate()
            .map(|(i, (args, parent, age, own))| {
                let pid = 100 + i as i32;
                let ppid = if parent < i { 100 + parent as i32 } else { 1 };
                ProcInfo {
                    uid: if own { FakeProcTable::UID } else { 0 },
                    ..ProcMother::aged(pid, ppid, ARGS[args], age)
                }
            })
            .collect()
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    #[test]
    fn nothing_protected_is_ever_offered(procs in arb_procs(), me in 0usize..40) {
        let me = procs[me % procs.len()].pid;
        let f = FactsMother::of(procs.clone(), me);
        for item in subject(&f).iter().filter(|i| i.status != Status::Blocked) {
            for r in &item.procs {
                let p = f.tree.get(r.pid).unwrap();
                prop_assert!(!f.tree.is_caller(r.pid), "caller in {item:?}");
                prop_assert!(p.uid == FakeProcTable::UID, "other user in {item:?}");
                prop_assert!(
                    super::names::protected(p, &[]).is_none(),
                    "{} in {item:?}", p.args
                );
            }
        }
    }

    #[test]
    fn each_process_is_in_one_item_and_ids_are_unique(procs in arb_procs()) {
        let items = subject(&FactsMother::of(procs, SELF));
        let mut pids: Vec<i32> = items.iter().flat_map(|i| i.procs.iter().map(|p| p.pid)).collect();
        let mut ids: Vec<&str> = items.iter().map(|i| i.id.as_str()).collect();
        let (all_pids, all_ids) = (pids.len(), ids.len());
        pids.sort_unstable();
        pids.dedup();
        ids.sort_unstable();
        ids.dedup();
        prop_assert_eq!((pids.len(), ids.len()), (all_pids, all_ids));
    }
}
