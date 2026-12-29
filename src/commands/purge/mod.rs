use crate::engine::purge_service::{run_purge, PurgeOptions, PurgeRuntime};

pub fn run(args: &PurgeOptions, rt: &PurgeRuntime<'_>) -> i32 {
    run_purge(args, rt)
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;
    use std::path::{Path, PathBuf};
    use std::time::Duration;

    use crate::engine::candidate::{Candidate, Category, ItemId, Size, Target, Tier};
    use crate::engine::deletion_log::{self, log_entry, Status};
    use crate::engine::executor::Outcome;
    use crate::engine::models::ProjectType;
    use crate::engine::purge_service::{
        collect_projects, elapsed_text, enabled, scan_roots, show_log,
    };
    use crate::engine::tree::{covered_by_parent, SelectionTree};

    fn rel_paths(projects: &[(ProjectType, PathBuf)], base: &Path) -> Vec<String> {
        projects
            .iter()
            .map(|(_, p)| {
                p.strip_prefix(base)
                    .unwrap_or(p)
                    .to_string_lossy()
                    .replace('\\', "/")
            })
            .collect()
    }

    fn touch(path: &Path, contents: &str) {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).unwrap();
        }
        std::fs::write(path, contents).unwrap();
    }

    #[test]
    fn only_and_skip_filters_and_elapsed_text() {
        assert!(enabled(Category::Temp, &[], &[]));
        assert!(!enabled(Category::Temp, &[], &[Category::Temp]));
        assert!(enabled(Category::Temp, &[Category::Temp], &[]));
        assert!(!enabled(Category::Logs, &[Category::Temp], &[]));
        assert_eq!(elapsed_text(Duration::from_millis(250)), "250 ms");
        assert_eq!(elapsed_text(Duration::from_millis(13_600)), "13.6 s");
        assert_eq!(elapsed_text(Duration::from_secs(125)), "2m 05s");
    }

    #[test]
    fn collect_projects_and_scan_roots_preserve_nested_rules() {
        let tmp = tempfile::TempDir::new().unwrap();
        touch(
            &tmp.path().join("a/Cargo.toml"),
            "[package]\nname = \"a\"\n",
        );
        touch(&tmp.path().join("b/c/go.mod"), "module x\n");
        let mut seen: Vec<PathBuf> = Vec::new();
        let got = collect_projects(tmp.path(), &mut |d| seen.push(d.to_path_buf()));
        assert_eq!(got.len(), 2);
        assert!(seen.contains(&tmp.path().to_path_buf()));

        let base = std::fs::canonicalize(tmp.path()).unwrap();
        for d in ["x/sub", "xb"] {
            std::fs::create_dir_all(base.join(d)).unwrap();
        }
        let roots = scan_roots(&[
            tmp.path().join("x/sub"),
            tmp.path().join("xb"),
            tmp.path().join("x"),
        ]);
        assert_eq!(roots, vec![base.join("x"), base.join("xb")]);
    }

    #[test]
    fn collect_projects_defers_home_container_and_keeps_workspace_root() {
        let tmp = tempfile::TempDir::new().unwrap();
        touch(&tmp.path().join("package.json"), "{}");
        touch(
            &tmp.path().join("projects/app/Cargo.toml"),
            "[package]\nname = \"dev\"\n",
        );
        touch(&tmp.path().join("Library/Zed/package.json"), "{}");
        let got = collect_projects(tmp.path(), &mut |_| {});
        assert_eq!(
            rel_paths(&got, tmp.path()),
            vec!["projects/app".to_string()]
        );

        let ws = tempfile::TempDir::new().unwrap();
        touch(&ws.path().join(".git/HEAD"), "");
        touch(&ws.path().join("pubspec.yaml"), "name: plugin\n");
        touch(&ws.path().join("example/pubspec.yaml"), "name: example\n");
        let got_ws = collect_projects(ws.path(), &mut |_| {});
        assert_eq!(rel_paths(&got_ws, ws.path()), vec!["", "example"]);
    }

    #[test]
    fn log_entry_and_show_log_handle_outcomes() {
        let tree = SelectionTree::build(vec![
            Candidate::new(
                Category::Projects,
                "g",
                "parent",
                Target::dir(PathBuf::from("/a")),
                Size::Bytes(10),
                Tier::Local,
            ),
            Candidate::new(
                Category::Projects,
                "g",
                "child",
                Target::dir(PathBuf::from("/a/b")),
                Size::Bytes(4),
                Tier::Local,
            ),
        ]);
        let items = tree.selected_items();
        let covered: HashSet<ItemId> = covered_by_parent(&tree, &items).into_iter().collect();
        let o = |i: usize, bytes: u64, err: Option<&str>| Outcome {
            item: ItemId(i),
            bytes_freed: bytes,
            error: err.map(String::from),
        };
        assert_eq!(
            log_entry(&tree, &o(0, 10, None), &covered).status,
            Status::Deleted
        );
        assert_eq!(
            log_entry(&tree, &o(1, 0, None), &covered).status,
            Status::Covered
        );
        assert_eq!(
            log_entry(&tree, &o(0, 0, Some("refused: home")), &covered).status,
            Status::Refused
        );
        assert_eq!(
            log_entry(&tree, &o(1, 0, Some("EBUSY")), &covered).status,
            Status::Failed
        );

        let tmp = tempfile::TempDir::new().unwrap();
        assert_eq!(show_log(tmp.path()), 0);
        let log = deletion_log::open_in(tmp.path(), "purge");
        log.finish();
        assert_eq!(show_log(tmp.path()), 0);
    }
}
