#[path = "support/tui_robot.rs"]
mod tui_robot;

use tui_robot::{SeededArtifacts, TuiRobot};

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
