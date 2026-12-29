//! The one source of agent guidance: home view hints, the installed
//! instructions block and SKILL.md are all built from these lines.

pub const DESCRIPTION: &str =
    "Finds what eats a developer's disk and deletes it safely; agents free space with `dev agent` without touching work in progress";

/// Next steps shown by the home view and `dev agent status`.
pub fn home_hints() -> Vec<String> {
    vec![
        "Run `dev agent plan` to list what can be cleaned safely".into(),
        "Run `dev agent clean <id>...` or `dev agent clean --safe` to free space".into(),
        "Run `dev config` to see or change the warning thresholds".into(),
    ]
}

/// Lines inserted into agent instruction files (≤6 lines). `dev` is the
/// command as the hooks run it (bare name or absolute path).
pub fn instructions(dev: &str) -> Vec<String> {
    vec![
        "## Disk space (dev)".to_string(),
        format!("- Disk low, `No space left on device`/ENOSPC, or before big builds: run `{dev} agent plan`, then `{dev} agent clean <id>...` (or `{dev} agent clean --safe`)."),
        "- Never `rm -rf` build dirs, caches or worktrees by hand: dev skips anything in use, uncommitted, recent or part of another session.".to_string(),
        format!("- Thresholds: `{dev} config`."),
    ]
}

/// SKILL.md: static (no live state), trigger-shaped description.
pub fn skill_md() -> String {
    let mut s = String::new();
    s.push_str("---\nname: dev\ndescription: >\n");
    s.push_str("  Use when the disk is low or full, a command fails with \"No space left on device\" / ENOSPC,\n");
    s.push_str("  or before a large build: lists and deletes build artifacts, caches, stale worktrees and\n");
    s.push_str("  emulators without touching work in progress.\n---\n\n");
    s.push_str("# dev — free disk space safely\n\n");
    s.push_str(DESCRIPTION);
    s.push_str(".\n\n## Install\n\n```sh\ncargo install --git https://github.com/danielgomezrico/mdev-cli   # puts `dev` on PATH\n```\n\n");
    s.push_str("Run `dev install --agent claude,codex,opencode --yes` to add the session hook as well.\n\n## Use\n\n");
    for h in home_hints() {
        s.push_str(&format!("- {h}\n"));
    }
    s.push_str(
        "\n```sh\ndev agent status                 # free space per volume: ok / warn / critical\n",
    );
    s.push_str("dev agent plan                   # TOON list: id,size,path,status (safe | global | blocked: why)\n");
    s.push_str("dev agent plan --status blocked  # why things are kept\n");
    s.push_str(
        "dev agent clean <id> <id>        # delete chosen ids (re-checked first; gone = no-op)\n",
    );
    s.push_str("dev agent clean --safe           # fresh scan, delete every safe item\n");
    s.push_str("dev agent clean --safe --global  # also clean shared global caches when asked\n");
    s.push_str("dev config set disk.warn_free 30GB\n```\n\n## Rules\n\n");
    for l in instructions("dev").iter().skip(1) {
        s.push_str(l);
        s.push('\n');
    }
    s.push_str("- `global` items are shared caches (Gradle, Cargo, npm…): agents may delete them only at critical disk level (or with `--global` when asked) with no build running.\n");
    s.push_str("- Exit codes: 0 done or no-op, 1 nothing could be done, 2 usage error. Errors print `error:` and `help:` on stdout.\n");
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn instructions_are_tiny() {
        assert!(instructions("dev").len() <= 6);
        assert!(instructions("/x/dev")[1].contains("`/x/dev agent plan`"));
    }

    #[test]
    fn committed_skill_is_fresh() {
        let committed = include_str!("../../../skills/dev/SKILL.md");
        assert_eq!(
            committed,
            skill_md(),
            "run `cargo run -- agent skill > skills/dev/SKILL.md`"
        );
    }

    #[test]
    fn skill_has_trigger_frontmatter_and_no_live_state() {
        let s = skill_md();
        assert!(s.starts_with("---\nname: dev\ndescription: >\n  Use when"));
        assert!(!s.contains("GB free"));
    }
}
