#[path = "support/cli_robot.rs"]
mod cli_robot;

use cli_robot::CliRobot;

fn subject() -> CliRobot {
    CliRobot::new()
}

#[test]
fn agent_plan_and_clean_removes_safe_artifacts_and_linked_worktree_in_both_modes() {
    let robot = subject();
    let nm = robot.seed_project_artifact("web-app", "package.json", "node_modules", 4096);
    let wt = robot.seed_linked_worktree("api-repo", "stale-feature");
    assert!(robot.path_exists(&nm));
    assert!(robot.path_exists(&wt));

    let plan = robot.agent_plan_workspace("projects,worktrees");
    assert_eq!(plan.code, 0, "plan failed: {} {}", plan.stdout, plan.stderr);
    assert!(plan.stdout.contains("node_modules"), "{}", plan.stdout);
    assert!(plan.stdout.contains("stale-feature"), "{}", plan.stdout);

    let clean = robot.agent_clean_safe_workspace("projects,worktrees");
    assert_eq!(
        clean.code, 0,
        "clean failed: {} {}",
        clean.stdout, clean.stderr
    );
    assert!(clean.stdout.contains("deleted"), "{}", clean.stdout);
    assert!(!robot.path_exists(&nm));
    assert!(!robot.path_exists(&wt));
    robot.assert_mode_backend_calls();

    let log = robot.free_disk_space_log();
    assert_eq!(log.code, 0);
    assert!(log.stdout.contains("node_modules"), "{}", log.stdout);
}

#[test]
fn config_set_get_and_unset_round_trip_in_isolated_home() {
    let robot = subject();
    let set = robot.config_set("plan.limit", "25");
    assert_eq!(set.code, 0, "{}", set.stdout);

    let get = robot.config_get("plan.limit");
    assert_eq!(get.code, 0, "{}", get.stdout);
    assert!(get.stdout.contains("25"), "{}", get.stdout);
    assert!(get.stdout.contains("file"), "{}", get.stdout);

    let unset = robot.config_unset("plan.limit");
    assert_eq!(unset.code, 0, "{}", unset.stdout);
    let restored = robot.config_get("plan.limit");
    assert!(restored.stdout.contains("50"), "{}", restored.stdout);
    assert!(restored.stdout.contains("default"), "{}", restored.stdout);
}

#[test]
fn two_concurrent_robots_run_in_parallel_without_state_collision() {
    std::thread::scope(|scope| {
        let left = scope.spawn(|| {
            let robot = subject();
            let art = robot.seed_project_artifact("alpha", "package.json", "node_modules", 2048);
            assert_eq!(robot.config_set("plan.limit", "11").code, 0);
            assert_eq!(robot.agent_plan_workspace("projects").code, 0);
            assert_eq!(robot.agent_clean_safe_workspace("projects").code, 0);
            assert!(!robot.path_exists(&art));
            assert!(robot.config_get("plan.limit").stdout.contains("11"));
        });
        let right = scope.spawn(|| {
            let robot = subject();
            let art = robot.seed_project_artifact("beta", "Cargo.toml", "target", 4096);
            assert_eq!(robot.config_set("plan.limit", "37").code, 0);
            assert_eq!(robot.agent_plan_workspace("projects").code, 0);
            assert_eq!(robot.agent_clean_safe_workspace("projects").code, 0);
            assert!(!robot.path_exists(&art));
            assert!(robot.config_get("plan.limit").stdout.contains("37"));
        });
        left.join().expect("left thread");
        right.join().expect("right thread");
    });
}

#[test]
fn free_ram_space_ends_a_leftover_by_id_and_keeps_what_is_protected() {
    let robot = CliRobot::hours_from_now(2);
    let orphan = robot.start_orphan();
    let list = robot.free_ram(&["--limit", "500"]);
    assert_eq!(list.code, 0, "{}", list.stdout);
    let id = robot.ram_id_of_orphan(&list);

    let preview = robot.free_ram(&["clean", &id, "--dry-run"]);
    assert_eq!(preview.code, 0, "{}", preview.stdout);
    assert!(robot.is_running(orphan));

    let clean = robot.free_ram(&["clean", &id]);
    assert_eq!(clean.code, 0, "{}", clean.stdout);
    assert!(clean.stdout.contains("freed"), "{}", clean.stdout);
    assert!(!robot.is_running(orphan));

    let again = robot.free_ram(&["clean", &id]);
    assert_eq!(again.code, 0, "{}", again.stdout);
    assert!(again.stdout.contains("already gone"), "{}", again.stdout);

    let blocked = robot.free_ram(&["--status", "blocked", "--limit", "500"]);
    assert!(!blocked.stdout.contains(&id), "{}", blocked.stdout);
    let nothing = robot.free_ram(&["clean"]);
    assert_eq!(nothing.code, 2, "{}", nothing.stdout);
}

#[test]
fn free_ram_space_switches_an_mcp_server_off_and_on_in_an_isolated_home() {
    let robot = subject();
    let original = "[mcp_servers.docs]\ncommand = \"docs-mcp\"\nenabled = true\n";
    let file = robot.seed_home_file(".codex/config.toml", original);
    let off = robot.free_ram(&["mcp", "disable", "docs", "--tool", "codex"]);
    assert_eq!(off.code, 0, "{}", off.stdout);
    let list = robot.free_ram(&["mcp", "list"]);
    assert!(list.stdout.contains("codex,docs,off"), "{}", list.stdout);
    let on = robot.free_ram(&["mcp", "enable", "docs", "--tool", "codex"]);
    assert_eq!(on.code, 0, "{}", on.stdout);
    assert_eq!(robot.read(&file), original);
    let unknown = robot.free_ram(&["mcp", "disable", "nope"]);
    assert_eq!(unknown.code, 1, "{}", unknown.stdout);
}

#[test]
fn dev_ui_without_a_terminal_names_the_commands_that_need_none() {
    let out = subject().ui_without_a_terminal();
    assert_eq!(out.code, 2, "{}", out.stdout);
    assert!(
        out.stdout.contains("dev ui needs a terminal"),
        "{}",
        out.stdout
    );
    assert!(out.stdout.contains("dev agent plan"), "{}", out.stdout);
}

#[test]
fn free_command_deletes_only_the_disk_items_that_a_person_confirms() {
    let robot = CliRobot::alone_hours_from_now(2);
    let orphan = robot.start_orphan();
    let big = robot.seed_project_artifact("big", "package.json", "node_modules", 65_536);
    let small = robot.seed_project_artifact("small", "package.json", "node_modules", 4096);

    let (done, screens) = robot.free_all_but_the_first_item();
    assert_eq!(done.code, 0, "{}", done.stdout);
    assert!(screens.contains("memory freed"), "{screens}");
    assert!(screens.contains("node_modules"), "{screens}");
    assert!(done.stdout.contains(robot.orphan_file()), "{}", done.stdout);
    assert!(done.stdout.contains("small/node_modules,freed"));
    assert!(done.stdout.contains("disk_kept: \"1 item, "));
    assert!(!robot.is_running(orphan), "{}", done.stdout);
    assert!(!robot.path_exists(&small) && robot.path_exists(&big));
    let recorded = robot.recorded_runs();
    assert!(recorded[0].output.ends_with(&done.stdout));

    let declined = robot.free_and_quit_the_screen();
    assert_eq!(declined.code, 0, "{}", declined.stdout);
    assert!(declined.stdout.contains("0 items freed"));
    let broken = robot.free_and_lose_the_screen();
    assert_eq!(broken.code, 1, "{}", broken.stdout);
    assert!(broken.stdout.contains("nothing was deleted from the disk"));
    assert!(robot.path_exists(&big));
}

#[test]
fn free_command_with_nobody_to_ask_frees_memory_and_only_lists_the_disk() {
    let robot = CliRobot::alone_hours_from_now(2);
    let orphan = robot.start_orphan();
    let modules = robot.seed_project_artifact("web-app", "package.json", "node_modules", 4096);

    let preview = robot.free_workspace(&["--dry-run"]);
    assert_eq!(preview.code, 0, "{}", preview.stdout);
    assert!(robot.is_running(orphan), "{}", preview.stdout);

    let done = robot.free_workspace(&[]);
    assert_eq!(done.code, 0, "{}", done.stdout);
    assert!(!robot.is_running(orphan), "{}", done.stdout);
    assert!(done.stdout.contains("node_modules,needs a yes"));
    assert!(done.stdout.contains("Ask the user"), "{}", done.stdout);
    assert!(robot.path_exists(&modules), "{}", done.stdout);

    let after_a_yes = robot.delete_listed_item(&done, "node_modules");
    assert_eq!(after_a_yes.code, 0, "{}", after_a_yes.stdout);
    assert!(!robot.path_exists(&modules), "{}", after_a_yes.stdout);
}

#[test]
fn free_command_with_a_wrong_folder_or_config_frees_nothing() {
    let robot = CliRobot::alone_hours_from_now(2);
    let orphan = robot.start_orphan();
    let missing = robot.free(&["/no/such/folder"]);
    assert_eq!(missing.code, 2, "{}", missing.stdout);
    robot.seed_home_file(".config/dev/config.toml", "[disk]\nwarn_free = \"lots\"\n");
    let broken = robot.free_workspace(&[]);
    assert_eq!(broken.code, 1, "{}", broken.stdout);
    assert_eq!(broken.stdout.matches("error").count(), 1);
    assert!(robot.is_running(orphan));
    robot.end_orphan(orphan);
}

#[test]
fn free_runs_keep_their_output_for_later_study() {
    let robot = subject();
    let artifact = robot.seed_project_artifact("web", "package.json", "node_modules", 4096);
    let only = ["--only", "projects"];
    let preview = robot.free_disk_space(&[&only[..], &["--dry-run"]].concat());
    let deleted = robot.free_disk_space(&[&only[..], &["--yes"]].concat());
    assert!(!robot.path_exists(&artifact));
    let list = robot.free_ram(&["--limit", "500"]);
    let mistake = robot.free_ram(&["--no-such-flag"]);
    robot.free_disk_space_log();
    robot.config_get("warn_pct");

    let runs = robot.recorded_runs();
    assert_eq!(runs.len(), 4);
    assert!(runs[0].command.ends_with("--only projects --dry-run"));
    assert_eq!(runs[0].output, preview.stdout);
    assert!(!deleted.stdout.contains("[x]"), "{}", deleted.stdout);
    assert!(runs[1].output.contains("[x]"), "{}", runs[1].output);
    assert!(runs[1].output.contains("Total freed"), "{}", runs[1].output);
    assert_eq!(runs[2].command, "free-ram-space --limit 500");
    assert_eq!(runs[2].output, list.stdout);
    assert_eq!(runs[3].exit, 2);
    assert_eq!(runs[3].output, mistake.stdout);
}
