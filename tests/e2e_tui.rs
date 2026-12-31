#[path = "support/tui_robot.rs"]
mod tui_robot;
#[path = "support/ui_robot.rs"]
mod ui_robot;

use dev::wrappers::tui::{Flow, Key};
use tui_robot::{SeededArtifacts, TuiRobot};
use ui_robot::UiRobot;

fn subject() -> (TuiRobot, SeededArtifacts) {
    TuiRobot::from_seeded_projects()
}

#[test]
fn browse_filter_toggle_confirm_and_delete_selected_artifact() {
    let (mut robot, artifacts) = subject();
    let initial = robot.screen();
    assert!(initial.contains("Projects"), "{initial}");
    assert!(initial.contains("will delete 2 items"), "{initial}");

    robot.open_filter();
    robot.type_text("dist");
    assert!(!robot.press_enter());
    assert!(robot.screen().contains("filter: dist"));
    robot.open_filter();
    robot.press_escape();

    robot.move_down();
    robot.expand();
    robot.move_down();
    robot.toggle_current();
    let partial = robot.screen();
    assert!(partial.contains("will delete 1 item"), "{partial}");

    assert!(!robot.press_enter());
    let modal = robot.screen();
    assert!(modal.contains("confirm delete"), "{modal}");
    let deleted_count = robot.confirm_and_delete();
    assert_eq!(deleted_count, 1);
    assert!(!robot.path_exists(&artifacts.dist));
    assert!(robot.path_exists(&artifacts.node_modules));
    robot.assert_mode_backend_calls();
}

#[test]
fn empty_selection_blocks_confirmation_and_escape_returns_to_browse() {
    let (mut robot, artifacts) = subject();
    robot.select_none();
    assert!(robot.screen().contains("nothing selected"));

    assert!(!robot.press_enter());
    let modal = robot.screen();
    assert!(modal.contains("Nothing selected."), "{modal}");
    assert!(!robot.press_enter());

    robot.press_escape();
    let browse = robot.screen();
    assert!(!browse.contains("Nothing selected."), "{browse}");
    assert!(robot.path_exists(&artifacts.node_modules));
    assert!(robot.path_exists(&artifacts.dist));
}

#[test]
fn dev_ui_deletes_only_the_checked_artifact_and_scans_again() {
    let mut robot = UiRobot::with_leftovers();
    let first = robot.screen();
    assert!(first.contains("1 Disk"), "{first}");
    assert!(first.contains("will delete 2 items"), "{first}");
    assert!(
        first.contains("disk ") && first.contains(" free"),
        "{first}"
    );
    for key in [Key::Down, Key::Right, Key::Down] {
        robot.press(key);
    }
    robot.press(Key::Space);
    assert!(robot.screen().contains("will delete 1 item "));

    robot.press(Key::Enter);
    assert!(robot.screen().contains("confirm delete"));
    robot.press(Key::Esc);
    assert!(robot.artifact_exists("node_modules") && robot.artifact_exists("dist"));

    robot.press(Key::Enter);
    robot.press_and_settle(Key::Char('y'));
    let done = robot.screen();
    assert!(done.contains("1 done"), "{done}");
    assert!(done.contains("Deletion log"), "{done}");
    let left = [
        robot.artifact_exists("node_modules"),
        robot.artifact_exists("dist"),
    ];
    assert_eq!(left.iter().filter(|e| **e).count(), 1);

    robot.press_and_settle(Key::Char('r'));
    let again = robot.screen();
    assert!(again.contains("of 1 "), "{again}");
    assert!(
        robot.report().contains("Disk: 1 done"),
        "{}",
        robot.report()
    );
    assert_eq!(robot.press(Key::Quit), Flow::Abort);
}

#[test]
fn dev_ui_frees_the_leftover_and_never_the_protected_process() {
    let mut robot = UiRobot::with_leftovers();
    robot.press_and_settle(Key::Char('2'));
    let first = robot.screen();
    assert!(first.contains("[-] node tmp/host-task.js"), "{first}");
    assert!(first.contains("will free 1 item "), "{first}");
    robot.press(Key::SelectAll);
    assert!(robot.screen().contains("will free 1 item "));

    robot.press(Key::Enter);
    let modal = robot.screen();
    assert!(modal.contains("confirm: end these programs"), "{modal}");
    robot.press_and_settle(Key::Char('y'));
    assert!(!robot.leftover_runs(), "{}", robot.screen());
    assert!(robot.protected_runs(), "{}", robot.screen());
    assert!(
        robot.report().contains("Memory: 1 done"),
        "{}",
        robot.report()
    );
}

#[test]
fn dev_ui_switches_an_mcp_server_off_and_on_again() {
    let mut robot = UiRobot::with_leftovers();
    robot.press_and_settle(Key::BackTab);
    robot.filter("codex");
    robot.press(Key::Home);
    robot.press(Key::Down);
    robot.press(Key::Space);
    let modal = robot.screen();
    assert!(modal.contains("Turn docs off?"), "{modal}");
    robot.press_and_settle(Key::Enter);
    assert!(robot.codex_config().contains("enabled = false"));

    robot.press_and_settle(Key::Enter);
    let off = robot.screen();
    assert!(off.contains("[ ] docs"), "{off}");
    robot.filter("codex");
    robot.press(Key::Home);
    robot.press(Key::Down);
    robot.press(Key::Space);
    robot.press_and_settle(Key::Char('y'));
    assert!(robot.codex_config().contains("enabled = true"));
}

#[test]
fn dev_ui_waits_for_a_running_delete_before_it_leaves() {
    let mut robot = UiRobot::with_leftovers();
    robot.press(Key::Enter);
    assert_eq!(robot.press(Key::Char('y')), Flow::Continue);
    let flow = robot.press(Key::Quit);
    if flow == Flow::Continue {
        assert!(robot.screen().contains("leaving"), "{}", robot.screen());
        assert_eq!(robot.settle(), Flow::Abort);
    }
    assert!(!robot.artifact_exists("node_modules") && !robot.artifact_exists("dist"));
}

#[test]
fn dev_ui_keeps_its_keys_readable_on_a_small_terminal() {
    let mut robot = UiRobot::with_leftovers();
    for tab in ['1', '2', '3'] {
        robot.press_and_settle(Key::Char(tab));
        let small = robot.small_screen();
        assert!(small.contains("? help"), "{small}");
        assert!(small.contains("q quit"), "{small}");
    }
    robot.press(Key::Char('?'));
    assert!(robot.small_screen().contains("before you say yes"));
}
