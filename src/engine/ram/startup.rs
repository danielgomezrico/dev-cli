use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::time::Duration;

use super::sources;
use super::tree::ProcTree;
use crate::wrappers::fs;
use crate::wrappers::process::Runner;

const LAUNCHCTL: &str = "/bin/launchctl";
const PROBE: Duration = Duration::from_secs(5);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Owner {
    User,
    System,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StartupItem {
    pub name: String,
    pub owner: Owner,
    pub on: bool,
    pub bytes: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Switched {
    Changed,
    Already,
    NeedsSudo(String),
    Unknown,
    Failed(String),
}

fn domain(owner: Owner, uid: u32) -> String {
    match owner {
        Owner::User => format!("gui/{uid}"),
        Owner::System => "system".to_string(),
    }
}

fn label_in(plist: &str) -> Option<&str> {
    let (_, after) = plist.split_once("<key>Label</key>")?;
    let (_, value) = after.split_once("<string>")?;
    let label = value.split_once("</string>")?.0.trim();
    (!label.is_empty()).then_some(label)
}

fn labels(dir: &Path) -> Vec<String> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "plist"))
        .filter_map(|p| {
            let stem = p.file_stem()?.to_str()?.to_string();
            let text = fs::read_to_string(&p).unwrap_or_default();
            Some(label_in(&text).map_or(stem, str::to_string))
        })
        .collect()
}

pub fn parse_disabled(out: &str) -> HashSet<String> {
    out.lines()
        .filter_map(|line| {
            let (name, state) = line.trim().split_once("\" => ")?;
            matches!(state.trim(), "disabled" | "true")
                .then(|| name.trim_start_matches('"').to_string())
        })
        .collect()
}

fn disabled(runner: &dyn Runner, owner: Owner, uid: u32) -> HashSet<String> {
    let target = domain(owner, uid);
    let out = runner.run_timeout(LAUNCHCTL, &["print-disabled", &target], None, PROBE);
    parse_disabled(&out.stdout)
}

pub fn list(
    runner: &dyn Runner,
    root: &Path,
    home: &Path,
    uid: u32,
    tree: &ProcTree,
) -> Vec<StartupItem> {
    let running = runner.run_timeout(LAUNCHCTL, &["list"], None, PROBE);
    let pids: HashMap<String, i32> = sources::parse_launchd(&running.stdout)
        .into_iter()
        .map(|(pid, label)| (label, pid))
        .collect();
    let mut out = Vec::new();
    for (owner, dirs) in [
        (
            Owner::User,
            vec![
                home.join("Library/LaunchAgents"),
                root.join("Library/LaunchAgents"),
            ],
        ),
        (Owner::System, vec![root.join("Library/LaunchDaemons")]),
    ] {
        let off = disabled(runner, owner, uid);
        let mut names: Vec<String> = dirs.iter().flat_map(|d| labels(d)).collect();
        names.sort();
        names.dedup();
        out.extend(names.into_iter().map(|name| {
            StartupItem {
                on: !off.contains(&name),
                bytes: pids
                    .get(&name)
                    .filter(|_| owner == Owner::User)
                    .map(|pid| tree.bytes(&tree.subtree(*pid))),
                owner,
                name,
            }
        }));
    }
    out.sort_by(|a, b| (b.on, b.bytes, &a.name).cmp(&(a.on, a.bytes, &b.name)));
    out
}

pub fn sudo_command(item: &StartupItem, uid: u32) -> String {
    let verb = if item.on { "disable" } else { "enable" };
    format!(
        "sudo launchctl {verb} {}/{}",
        domain(item.owner, uid),
        item.name
    )
}

pub fn switch(
    runner: &dyn Runner,
    items: &[StartupItem],
    uid: u32,
    name: &str,
    on: bool,
) -> Switched {
    let verb = if on { "enable" } else { "disable" };
    let Some(item) = items.iter().find(|i| i.name == name) else {
        return Switched::Unknown;
    };
    if item.on == on {
        return Switched::Already;
    }
    let target = format!("{}/{name}", domain(item.owner, uid));
    if item.owner == Owner::System {
        return Switched::NeedsSudo(sudo_command(item, uid));
    }
    let out = runner.run_timeout(LAUNCHCTL, &[verb, &target], None, PROBE);
    if out.is_success() {
        Switched::Changed
    } else {
        Switched::Failed(out.stderr)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wrappers::process::{FakeRunner, RunResult};

    fn subject() -> FakeRunner {
        let runner = FakeRunner::new();
        let ok = |out: &str| RunResult::new(0, out.into(), String::new());
        runner.on_run(
            "/bin/launchctl print-disabled gui/501",
            ok("disabled services = {\n\t\"com.off\" => disabled\n\t\"com.on\" => enabled\n}"),
        );
        runner.on_run("/bin/launchctl disable gui/501/com.on", ok(""));
        runner.on_run("/bin/launchctl enable gui/501/com.off", ok(""));
        runner
    }

    fn item(name: &str, owner: Owner, on: bool) -> StartupItem {
        StartupItem {
            name: name.into(),
            owner,
            on,
            bytes: None,
        }
    }

    #[test]
    fn disabled_labels_are_read_from_launchctl() {
        let off = disabled(&subject(), Owner::User, 501);
        assert_eq!(off, HashSet::from(["com.off".to_string()]));
    }

    #[test]
    fn user_item_switches_off_and_on_and_system_item_only_prints_the_sudo_command() {
        let runner = subject();
        let items = [
            item("com.on", Owner::User, true),
            item("com.off", Owner::User, false),
            item("com.root", Owner::System, true),
        ];
        let run = |name: &str, on: bool| switch(&runner, &items, 501, name, on);
        assert_eq!(run("com.on", false), Switched::Changed);
        assert_eq!(run("com.off", true), Switched::Changed);
        assert_eq!(run("com.on", true), Switched::Already);
        assert_eq!(run("com.nope", false), Switched::Unknown);
        assert_eq!(
            run("com.root", false),
            Switched::NeedsSudo("sudo launchctl disable system/com.root".into())
        );
        assert_eq!(runner.recorded_calls().len(), 2);
    }

    #[test]
    fn label_comes_from_the_plist_text() {
        let text = "<dict><key>Label</key>\n<string>com.real</string></dict>";
        assert_eq!(label_in(text), Some("com.real"));
        assert_eq!(label_in("bplist00"), None);
    }
}
