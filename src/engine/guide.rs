pub const DESCRIPTION: &str =
    "Finds what eats a developer's disk and memory and frees it safely; agents use `dev free`, `dev agent` and `dev free-ram-space` without touching work in progress";

pub fn home_hints() -> Vec<String> {
    vec![
        "Run `dev free` to free safe memory now and list the disk items that need a yes from the user".into(),
        "Run `dev agent plan` to list what can be cleaned safely".into(),
        "Run `dev agent clean <id>...` or `dev agent clean --safe` to free space".into(),
        "Run `dev free-ram-space` when memory is low, then `dev free-ram-space clean --safe`"
            .into(),
        "Run `dev config` to see or change the warning thresholds".into(),
    ]
}

pub fn instructions(dev: &str) -> Vec<String> {
    vec![
        "## Disk space and memory (dev)".to_string(),
        format!("- Short of memory and disk: `{dev} free` frees safe memory and lists safe disk items. It deletes from the disk only after a person says yes on its screen; for you it prints the command to run after your user agrees."),
        format!("- Disk low, `No space left on device`/ENOSPC, or before big builds: run `{dev} agent plan`, then `{dev} agent clean <id>...` (or `{dev} agent clean --safe`)."),
        "- Never `rm -rf` build dirs, caches or worktrees by hand: dev skips anything in use, uncommitted, recent or part of another session.".to_string(),
        format!("- Memory low, processes killed or leftovers of a finished task: run `{dev} free-ram-space`, then `{dev} free-ram-space clean --safe`. Free an `ask` item only when the user agrees; never `kill` or `pkill` by name."),
        format!("- Thresholds: `{dev} config`."),
    ]
}

pub fn skill_md() -> String {
    let mut s = String::new();
    s.push_str("---\nname: dev\ndescription: >\n");
    s.push_str("  Use when the disk is low or full, a command fails with \"No space left on device\" / ENOSPC,\n");
    s.push_str("  or before a large build: lists and deletes build artifacts, caches, stale worktrees and\n");
    s.push_str("  emulators without touching work in progress. Also use when memory is low, a process was\n");
    s.push_str("  killed for memory, or orphaned node, python, mcp or headless browser processes, idle agent\n");
    s.push_str("  sessions or unused MCP servers must be found and stopped.\n---\n\n");
    s.push_str("# dev — free disk space and memory safely\n\n");
    s.push_str(DESCRIPTION);
    s.push_str(".\n\n## Install\n\n```sh\ncargo install --git https://github.com/danielgomezrico/mdev-cli   # puts `dev` on PATH\n```\n\n");
    s.push_str("Run `dev install --agent claude,codex,opencode --yes` to add the session hook as well.\n\n## Use\n\n");
    for h in home_hints() {
        s.push_str(&format!("- {h}\n"));
    }
    s.push_str("\n```sh\ndev free                         # frees safe memory; disk items wait for a yes\n");
    s.push_str("dev free --dry-run               # the same list, frees nothing\n");
    s.push_str(
        "dev free ~/app --only projects   # disk part limited to a folder and categories\n\n",
    );
    s.push_str("dev agent status                 # free space per volume: ok / warn / critical\n");
    s.push_str("dev agent plan                   # TOON list: id,size,path,status (safe | global | blocked: why)\n");
    s.push_str("dev agent plan --status blocked  # why things are kept\n");
    s.push_str(
        "dev agent clean <id> <id>        # delete chosen ids (re-checked first; gone = no-op)\n",
    );
    s.push_str("dev agent clean --safe           # fresh scan, delete every safe item\n");
    s.push_str("dev agent clean --safe --global  # also clean shared global caches when asked\n");
    s.push_str("dev config set disk.warn_free 30GB\n\n");
    s.push_str("dev free-ram-space                      # TOON list: id,mb,kind,name,status (safe | ask | blocked),why\n");
    s.push_str("dev free-ram-space clean --safe         # leftovers, sessions idle for hours, idle daemons and models\n");
    s.push_str("dev free-ram-space clean <id>           # one item; prints how to resume a closed session\n");
    s.push_str(
        "dev free-ram-space mcp list             # MCP servers with their copies and memory\n",
    );
    s.push_str(
        "dev free-ram-space mcp disable <name>   # undo: mcp enable <name> [--project <path>]\n",
    );
    s.push_str("dev free-ram-space startup list         # what starts at login\n");
    s.push_str(
        "dev free-ram-space history              # what filled memory before\n```\n\n## Rules\n\n",
    );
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
        assert!(instructions("/x/dev")[2].contains("`/x/dev agent plan`"));
    }

    #[test]
    fn committed_skill_is_fresh() {
        let committed = include_str!("../../skills/dev/SKILL.md");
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

    crate::wrappers::test_support::prop::proptest! {
        #[test]
        fn instructions_embed_requested_binary_name(bin in "[a-z/._-]{1,24}") {
            let lines = instructions(&bin);
            let needle = format!("{bin} agent plan");
            crate::wrappers::test_support::prop::prop_assert!(
                lines.iter().any(|l| l.contains(&needle))
            );
        }
    }
}
