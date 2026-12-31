use crate::wrappers::proc_table::ProcInfo;

const AGENTS: &[&str] = &[
    "claude", "codex", "gemini", "opencode", "grok", "agy", "pi", "aider", "copilot",
];

const PROTECTED: &[&str] = &[
    "herdr",
    "herdr-core",
    "hc",
    "tmux",
    "screen",
    "zellij",
    "sshd",
    "ssh-agent",
    "tailscaled",
    "adb",
    "lightpanda",
    "netsimd",
    "terminal",
    "iterm2",
    "ghostty",
    "kitty",
    "alacritty",
    "dev",
];

const PROTECTED_PREFIXES: &[&str] = &["qemu-system", "wezterm"];

const RUNTIMES: &[&str] = &[
    "node",
    "bun",
    "deno",
    "python",
    "uv",
    "uvx",
    "npm",
    "npx",
    "pnpm",
    "yarn",
    "esbuild",
    "vitest",
    "next-server",
    "workerd",
    "tsserver",
    "chrome-headless-shell",
    "google chrome for testing",
    "chromium",
    "dart",
    "dartvm",
    "dartaotruntime",
    "flutter_tester",
];

const SESSION_HELPERS: &[&str] = &[
    "caffeinate",
    "hook-sender",
    "core.fsmonitor",
    "language-server",
    "tsserver",
    "rust-analyzer",
    "gopls",
];

fn base(path: &str) -> String {
    path.rsplit('/').next().unwrap_or(path).to_ascii_lowercase()
}

fn versionless(name: &str) -> &str {
    name.strip_prefix("python")
        .filter(|rest| rest.chars().all(|c| c.is_ascii_digit() || c == '.'))
        .map_or(name, |_| "python")
}

fn program_names(p: &ProcInfo) -> impl Iterator<Item = String> + '_ {
    let first = p.args.split_whitespace().next().unwrap_or(&p.name);
    [base(&p.exe), base(first), base(&p.name)]
        .into_iter()
        .filter(|n| !n.is_empty())
}

pub fn program(p: &ProcInfo) -> String {
    program_names(p).next().unwrap_or_default()
}

pub fn command(p: &ProcInfo) -> &str {
    if p.args.is_empty() {
        &p.name
    } else {
        &p.args
    }
}

pub fn agent(p: &ProcInfo) -> Option<&'static str> {
    if p.exe.starts_with("/Applications/") || p.args.contains("native-host") {
        return None;
    }
    let script = p.args.split_whitespace().nth(1).map(base);
    let is_runtime = is_runtime(p);
    AGENTS.iter().copied().find(|name| {
        program_names(p).any(|n| n == *name)
            || (*name == "claude" && p.exe.contains("/claude/versions/"))
            || (is_runtime && script.as_deref() == Some(*name))
    })
}

pub fn is_runtime(p: &ProcInfo) -> bool {
    program_names(p).any(|n| RUNTIMES.contains(&versionless(&n))) || is_mcp(p)
}

pub fn is_mcp(p: &ProcInfo) -> bool {
    let text = command(p).to_ascii_lowercase();
    text.split_whitespace().take(6).any(|word| {
        let name = base(word);
        let name = name.trim_matches(|c: char| !c.is_ascii_alphanumeric());
        name == "mcp"
            || name.starts_with("mcp-")
            || name.starts_with("mcp_")
            || name.contains("-mcp")
            || name.contains("_mcp")
            || name.contains("sequential-thinking")
    })
}

pub fn is_agent_shell(p: &ProcInfo) -> bool {
    p.args.contains("/shell-snapshots/")
}

pub fn is_session_helper(p: &ProcInfo) -> bool {
    !is_agent_shell(p) && (is_mcp(p) || SESSION_HELPERS.iter().any(|h| command(p).contains(h)))
}

pub fn is_build_daemon(p: &ProcInfo) -> bool {
    ["GradleDaemon", "KotlinCompileDaemon"]
        .iter()
        .any(|d| p.args.contains(d))
}

pub fn protected(p: &ProcInfo, extra: &[String]) -> Option<String> {
    if let Some(name) = agent(p) {
        return Some(name.to_string());
    }
    program_names(p)
        .find(|n| {
            PROTECTED.contains(&n.as_str()) || PROTECTED_PREFIXES.iter().any(|x| n.starts_with(x))
        })
        .or_else(|| {
            let text = format!("{} {}", p.exe, command(p)).to_ascii_lowercase();
            extra
                .iter()
                .find(|x| !x.is_empty() && text.contains(&x.to_ascii_lowercase()))
                .cloned()
        })
}

pub fn label(p: &ProcInfo) -> String {
    if is_agent_shell(p) {
        return "shell of an agent".to_string();
    }
    let program = program(p);
    let words: Vec<&str> = command(p).split_whitespace().skip(1).take(12).collect();
    match telling_word(&words) {
        Some(word) if !program.contains(' ') => format!("{program} {}", short_path(word)),
        _ => program,
    }
}

fn telling_word<'a>(words: &[&'a str]) -> Option<&'a str> {
    let script = |w: &&&str| {
        !w.starts_with('-')
            && [".js", ".mjs", ".cjs", ".ts", ".py"]
                .iter()
                .any(|end| w.ends_with(end))
    };
    let module = words.iter().position(|w| *w == "-m").map(|at| at + 1);
    words
        .iter()
        .find(|w| !w.starts_with('-') && w.contains("mcp"))
        .or_else(|| words.iter().find(script))
        .or_else(|| words.get(module?))
        .or_else(|| words.first().filter(|w| !w.starts_with('-')))
        .copied()
}

fn short_path(word: &str) -> String {
    let parts: Vec<&str> = word.split('/').filter(|s| !s.is_empty()).collect();
    let tail = &parts[parts.len().saturating_sub(2)..];
    tail.join("/").chars().take(48).collect()
}

pub fn bundle(p: &ProcInfo) -> Option<(&str, &str)> {
    if !(p.exe.starts_with("/Applications/")
        || p.exe.starts_with("/System/Applications/")
        || p.exe.contains("/Applications/") && p.exe.starts_with("/Users/"))
    {
        return None;
    }
    let end = p.exe.find(".app/")?;
    let path = &p.exe[..end + 4];
    let name = p.exe[..end].rsplit('/').next()?;
    Some((path, name))
}
