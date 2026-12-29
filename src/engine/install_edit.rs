use crate::wrappers::json::{self, obj, JsonVal};

pub const BEGIN: &str = "<!-- dev:begin";
pub const END: &str = "<!-- dev:end -->";
pub const VERSION: u32 = 1;

pub fn upsert_block(text: &str, lines: &[&str]) -> String {
    let block = format!("{BEGIN} v{VERSION} -->\n{}\n{END}", lines.join("\n"));
    if let Some((start, end)) = find_block(text) {
        return format!("{}{}{}", &text[..start], block, &text[end..]);
    }
    if text.is_empty() {
        return format!("{block}\n");
    }
    let sep = if text.ends_with("\n\n") {
        ""
    } else if text.ends_with('\n') {
        "\n"
    } else {
        "\n\n"
    };
    format!("{text}{sep}{block}\n")
}

pub fn remove_block(text: &str) -> String {
    let Some((start, mut end)) = find_block(text) else {
        return text.to_string();
    };
    if text[end..].starts_with('\n') {
        end += 1;
    }
    let mut head = text[..start].to_string();
    if head.ends_with("\n\n") {
        head.pop();
    }
    format!("{head}{}", &text[end..])
}

fn find_block(text: &str) -> Option<(usize, usize)> {
    let start = text.find(BEGIN)?;
    let end = text[start..].find(END)? + start + END.len();
    Some((start, end))
}

pub fn is_ours(cmd: &str) -> bool {
    let Some((exe, _)) = cmd.rsplit_once(" agent hook ") else {
        return false;
    };
    let exe = exe.trim().trim_matches(|c| c == '"' || c == '\'');
    exe.rsplit('/').next() == Some("dev")
}

pub fn ensure_hook(root: &mut JsonVal, event: &str, matcher: &str, cmd: &str, kind: &str) -> bool {
    if !root.is_object() {
        *root = JsonVal::empty_obj();
    }
    let hooks = root.entry_or_insert("hooks", JsonVal::empty_obj());
    if !hooks.is_object() {
        *hooks = JsonVal::empty_obj();
    }
    let list = hooks.entry_or_insert(event, JsonVal::empty_arr());
    if !list.is_array() {
        *list = JsonVal::empty_arr();
    }
    let suffix = format!(" agent hook {kind}");
    let mut found = false;
    let mut changed = false;
    for group in list.as_array_mut().unwrap() {
        let Some(inner) = group.get_mut("hooks").and_then(JsonVal::as_array_mut) else {
            continue;
        };
        for h in inner.iter_mut() {
            let Some(c) = h.get("command").and_then(JsonVal::as_str) else {
                continue;
            };
            if is_ours(c) && c.ends_with(&suffix) {
                if found {
                    continue;
                }
                found = true;
                if c != cmd {
                    h.set_field("command", cmd);
                    changed = true;
                }
            }
        }
    }
    if !found {
        list.as_array_mut().unwrap().push(obj([
            ("matcher", JsonVal::from(matcher)),
            (
                "hooks",
                JsonVal::Arr(vec![obj([
                    ("type", JsonVal::from("command")),
                    ("command", JsonVal::from(cmd)),
                    ("timeout", JsonVal::from(10_u64)),
                ])]),
            ),
        ]));
        changed = true;
    }
    changed
}

pub fn remove_hooks(root: &mut JsonVal) -> bool {
    let Some(hooks_entries) = root.get_mut("hooks").and_then(JsonVal::as_object_mut) else {
        return false;
    };
    let mut changed = false;
    for (_, list) in hooks_entries.iter_mut() {
        let Some(groups) = list.as_array_mut() else {
            continue;
        };
        for g in groups.iter_mut() {
            if let Some(inner) = g.get_mut("hooks").and_then(JsonVal::as_array_mut) {
                let before = inner.len();
                inner.retain(|h| {
                    !h.get("command")
                        .and_then(JsonVal::as_str)
                        .is_some_and(is_ours)
                });
                changed |= inner.len() != before;
            }
        }
        groups.retain(|g| {
            g.get("hooks")
                .and_then(JsonVal::as_array)
                .is_none_or(|a| !a.is_empty())
        });
    }
    hooks_entries.retain(|(_, v)| !v.as_array().is_some_and(|a| a.is_empty()));
    let all_empty = hooks_entries.is_empty();
    if all_empty {
        root.remove_field("hooks");
    }
    changed
}

pub fn parse_json(text: &str) -> Result<JsonVal, String> {
    if text.trim().is_empty() {
        return Ok(JsonVal::empty_obj());
    }
    json::parse_str(text)
}

pub fn to_json(v: &JsonVal) -> String {
    let mut s = json::to_pretty_string(v);
    s.push('\n');
    s
}

pub fn opencode_plugin(cmd: &str) -> String {
    let exe = cmd.trim_end_matches(" agent hook session-start");
    format!(
        r###"// dev managed opencode plugin (dev install). Remove with `dev install --uninstall --agent opencode`.
import {{ spawn }} from "node:child_process";

const exe = {exe:?};
const header = "## dev: disk status";

function run(cwd) {{
  return new Promise((resolve) => {{
    const child = spawn(exe, ["agent", "hook", "session-start"], {{
      cwd: typeof cwd === "string" && cwd.length > 0 ? cwd : process.cwd(),
      stdio: ["ignore", "pipe", "ignore"],
    }});
    let out = "";
    const timer = setTimeout(() => {{ child.kill("SIGTERM"); resolve(""); }}, 10000);
    child.stdout?.setEncoding("utf-8");
    child.stdout?.on("data", (c) => {{ out += c; }});
    child.on("error", () => {{ clearTimeout(timer); resolve(""); }});
    child.on("close", () => {{ clearTimeout(timer); resolve(out.trim()); }});
  }});
}}

export const DevDiskPlugin = async ({{ directory }}) => {{
  const cache = new Map();
  return {{
    "experimental.chat.system.transform": async (input, output) => {{
      const id = input.sessionID ?? "__global__";
      let line = cache.get(id);
      if (line === undefined) {{
        line = await run(directory);
        cache.set(id, line);
      }}
      if (line.length > 0) output.system.push(header + "\n" + line);
    }},
  }};
}};
"###
    )
}

pub fn short_diff(before: &str, after: &str) -> Vec<String> {
    let a: Vec<&str> = before.lines().collect();
    let b: Vec<&str> = after.lines().collect();
    let head = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let tail = a[head..]
        .iter()
        .rev()
        .zip(b[head..].iter().rev())
        .take_while(|(x, y)| x == y)
        .count();
    let mut out: Vec<String> = a[head..a.len() - tail]
        .iter()
        .map(|l| format!("- {l}"))
        .collect();
    out.extend(b[head..b.len() - tail].iter().map(|l| format!("+ {l}")));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const L: &[&str] = &["## Disk", "- run dev"];

    #[test]
    fn block_insert_replace_remove() {
        let orig = "# Mine\n@import other.md\n";
        let one = upsert_block(orig, L);
        assert!(one.starts_with("# Mine\n@import other.md\n\n<!-- dev:begin v1 -->\n## Disk"));
        assert_eq!(upsert_block(&one, L), one, "idempotent");
        let old = one.replace("v1 -->\n## Disk\n- run dev", "v0 -->\nold text");
        assert_eq!(upsert_block(&old, L), one, "upgrades older block in place");
        assert_eq!(remove_block(&one), orig);
        assert_eq!(remove_block(orig), orig);
        assert_eq!(
            upsert_block("", L),
            "<!-- dev:begin v1 -->\n## Disk\n- run dev\n<!-- dev:end -->\n"
        );
    }

    #[test]
    fn block_keeps_text_after_it() {
        let t = "a\n\n<!-- dev:begin v1 -->\nx\n<!-- dev:end -->\nafter\n";
        let u = upsert_block(t, L);
        assert!(u.ends_with("<!-- dev:end -->\nafter\n"));
        assert_eq!(remove_block(t), "a\nafter\n");
    }

    #[test]
    fn recognizes_only_dev_hook_commands() {
        assert!(is_ours("dev agent hook session-start"));
        assert!(is_ours("/Users/me/.cargo/bin/dev agent hook enospc"));
        assert!(is_ours("'/a b/dev' agent hook enospc"));
        assert!(!is_ours("npm-axi"));
        assert!(!is_ours("mydev agent hook session-start"));
    }

    #[test]
    fn ensure_hook_adds_repairs_and_noops() {
        let mut v = parse_json(
            r#"{"model": "x", "hooks": {"SessionStart": [{"matcher": "", "hooks": [{"type": "command", "command": "npm-axi"}]}]}}"#,
        )
        .unwrap();
        assert!(ensure_hook(
            &mut v,
            "SessionStart",
            "",
            "dev agent hook session-start",
            "session-start"
        ));
        assert!(!ensure_hook(
            &mut v,
            "SessionStart",
            "",
            "dev agent hook session-start",
            "session-start"
        ));
        assert!(ensure_hook(
            &mut v,
            "SessionStart",
            "",
            "/new/dev agent hook session-start",
            "session-start"
        ));
        let groups = v
            .get("hooks")
            .unwrap()
            .get("SessionStart")
            .unwrap()
            .as_array()
            .unwrap();
        assert_eq!(groups.len(), 2);
        assert_eq!(
            groups[1].get("hooks").unwrap().as_array().unwrap()[0]
                .get("command")
                .and_then(JsonVal::as_str),
            Some("/new/dev agent hook session-start")
        );
        assert_eq!(
            groups[0].get("hooks").unwrap().as_array().unwrap()[0]
                .get("command")
                .and_then(JsonVal::as_str),
            Some("npm-axi")
        );
        let keys: Vec<&str> = v
            .as_object()
            .unwrap()
            .iter()
            .map(|(k, _)| k.as_str())
            .collect();
        assert_eq!(keys, vec!["model", "hooks"], "key order kept");
    }

    #[test]
    fn remove_hooks_keeps_foreign_ones() {
        let mut v = JsonVal::empty_obj();
        ensure_hook(
            &mut v,
            "SessionStart",
            "",
            "dev agent hook session-start",
            "session-start",
        );
        ensure_hook(
            &mut v,
            "PostToolUse",
            "Bash",
            "dev agent hook enospc",
            "enospc",
        );
        assert!(remove_hooks(&mut v));
        assert_eq!(v, JsonVal::empty_obj());
        let mut w = parse_json(
            r#"{"hooks": {"SessionStart": [{"matcher": "", "hooks": [{"type": "command", "command": "npm-axi"}]}]}}"#,
        )
        .unwrap();
        let before = w.clone();
        assert!(!remove_hooks(&mut w));
        assert_eq!(w, before);
    }

    #[test]
    fn plugin_calls_the_binary_once_per_session() {
        let js = opencode_plugin("/x/dev agent hook session-start");
        assert!(js.contains("const exe = \"/x/dev\";"));
        assert!(js.contains("experimental.chat.system.transform"));
        assert!(js.contains("cache.get(id)"));
    }

    #[test]
    fn short_diff_shows_changes_only() {
        assert_eq!(short_diff("a\nb\nc\n", "a\nX\nc\n"), vec!["- b", "+ X"]);
    }

    crate::wrappers::test_support::prop::proptest! {
        #[test]
        fn upsert_block_is_idempotent_and_removable(prefix in "[a-zA-Z0-9 #\\n]{0,60}") {
            let once = upsert_block(&prefix, L);
            let twice = upsert_block(&once, L);
            crate::wrappers::test_support::prop::prop_assert_eq!(&once, &twice);
            crate::wrappers::test_support::prop::prop_assert!(!remove_block(&once).contains("<!-- dev:begin"));
        }
    }
}
