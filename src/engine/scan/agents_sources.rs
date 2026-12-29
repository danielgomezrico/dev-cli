use std::path::{Path, PathBuf};

use crate::engine::candidate::Tier;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unit {
    Children,
    CacheChildren,
    ClaudeTranscripts,
    CodexRollouts,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Base {
    Home,
    AppSupport,
    UserCache,
}

#[derive(Debug, Clone)]
pub struct Source {
    pub app: &'static str,
    pub base: Base,
    pub rel: String,
    pub unit: Unit,
    pub tier: Tier,
    pub busy: Option<&'static str>,
    pub claude: bool,
}

pub const CLAUDE: &str = "Claude Code";
pub const CLAUDE_DESKTOP: &str = "Claude Desktop";
const CLAUDE_DESKTOP_PROCESS: &str = "[C]laude\\.app|/[c]laude-desktop";
const CODEX_PROCESS: &str = "(^|/)[c]odex( |$)";

const EDITORS: &[(&str, &str, &str)] = &[
    ("VS Code", "Code", "[V]isual Studio Code|/[c]ode( |$)"),
    ("Cursor", "Cursor", "[C]ursor\\.app|/[c]ursor( |$)"),
    ("Windsurf", "Windsurf", "[W]indsurf"),
    ("Antigravity", "Antigravity", "[A]ntigravity"),
];

fn src(app: &'static str, base: Base, rel: &str, unit: Unit, tier: Tier, claude: bool) -> Source {
    Source {
        app,
        base,
        rel: rel.to_string(),
        unit,
        tier,
        busy: None,
        claude,
    }
}

fn busy_src(
    app: &'static str,
    base: Base,
    rel: &str,
    unit: Unit,
    tier: Tier,
    proc_pat: &'static str,
) -> Source {
    Source {
        app,
        base,
        rel: rel.to_string(),
        unit,
        tier,
        busy: Some(proc_pat),
        claude: false,
    }
}

pub fn sources() -> Vec<Source> {
    let mut out = claude_code_sources();
    out.extend(claude_desktop_sources());
    out.extend(cli_agent_sources());
    out.extend(editor_sources());
    out
}

fn claude_code_sources() -> Vec<Source> {
    use Base::Home;
    use Tier::{Global, Local};
    use Unit::{Children, ClaudeTranscripts};
    let mut out = vec![
        src(
            CLAUDE,
            Home,
            ".claude/projects",
            ClaudeTranscripts,
            Global,
            true,
        ),
        src(CLAUDE, Home, ".claude/file-history", Children, Global, true),
    ];
    for rel in [
        ".claude/shell-snapshots",
        ".claude/session-env",
        ".claude/todos",
        ".claude/tasks",
        ".claude/debug",
        ".claude/paste-cache",
        ".claude/telemetry",
        ".claude/statsig",
    ] {
        out.push(src(CLAUDE, Home, rel, Children, Local, true));
    }
    out
}

fn claude_desktop_sources() -> Vec<Source> {
    use Base::{AppSupport, UserCache};
    use Tier::{Global, Local};
    use Unit::{CacheChildren, Children};
    let mut out = vec![
        busy_src(
            CLAUDE_DESKTOP,
            AppSupport,
            "Claude/vm_bundles",
            CacheChildren,
            Global,
            CLAUDE_DESKTOP_PROCESS,
        ),
        src(
            CLAUDE_DESKTOP,
            AppSupport,
            "Claude/local-agent-mode-sessions",
            Children,
            Global,
            false,
        ),
    ];
    for cache_rel in [
        "Claude/Cache.noindex",
        "Claude/Cache",
        "Claude/Code Cache",
        "Claude/GPUCache",
        "Claude/DawnGraphiteCache",
        "Claude/DawnWebGPUCache",
    ] {
        out.push(busy_src(
            CLAUDE_DESKTOP,
            AppSupport,
            cache_rel,
            CacheChildren,
            Local,
            CLAUDE_DESKTOP_PROCESS,
        ));
    }
    out.push(src(
        CLAUDE_DESKTOP,
        AppSupport,
        "Claude/logs",
        Children,
        Local,
        false,
    ));
    out.push(src(
        CLAUDE_DESKTOP,
        AppSupport,
        "Claude/Crashpad/completed",
        Children,
        Local,
        false,
    ));
    out.push(busy_src(
        CLAUDE_DESKTOP,
        UserCache,
        "com.anthropic.claudefordesktop",
        CacheChildren,
        Local,
        CLAUDE_DESKTOP_PROCESS,
    ));
    out
}

fn cli_agent_sources() -> Vec<Source> {
    use Base::Home;
    use Tier::{Global, Local};
    use Unit::{CacheChildren, Children, CodexRollouts};
    let mut out = vec![
        src(
            "Codex",
            Home,
            ".codex/sessions",
            CodexRollouts,
            Global,
            false,
        ),
        src(
            "Codex",
            Home,
            ".codex/archived_sessions",
            Children,
            Global,
            false,
        ),
        busy_src(
            "Codex",
            Home,
            ".cache/codex-runtimes",
            CacheChildren,
            Global,
            CODEX_PROCESS,
        ),
    ];
    for (app, rel, tier) in [
        ("Codex", ".codex/log", Local),
        ("Codex", ".codex/shell_snapshots", Local),
        ("Codex", ".codex/tmp", Local),
        ("Codex", ".codex/.tmp", Local),
        ("Grok", ".grok/sessions", Global),
        ("Grok", ".grok/downloads", Global),
        ("Grok", ".grok/logs", Local),
        ("Grok", ".grok/tmp", Local),
        ("Grok", ".grok/.tmp", Local),
        ("Gemini CLI", ".gemini/tmp", Local),
        ("Gemini CLI", ".gemini/chats", Global),
        ("Antigravity", ".gemini/antigravity/brain", Global),
        ("Antigravity", ".gemini/antigravity/conversations", Global),
        (
            "Antigravity",
            ".gemini/antigravity/browser_recordings",
            Local,
        ),
        ("Antigravity", ".gemini/antigravity/code_tracker", Global),
        ("Antigravity", ".gemini/antigravity/implicit", Local),
        ("Antigravity", ".gemini/antigravity/html_artifacts", Global),
        ("Antigravity", ".gemini/antigravity-cli/brain", Global),
        ("Continue", ".continue/sessions", Global),
        ("Continue", ".continue/index", Global),
        ("opencode", ".local/share/opencode/log", Local),
        ("Ollama", ".ollama/logs", Local),
    ] {
        out.push(src(app, Home, rel, Children, tier, false));
    }
    out
}

fn editor_sources() -> Vec<Source> {
    use Base::AppSupport;
    use Tier::{Global, Local};
    use Unit::{CacheChildren, Children};
    let mut out = Vec::new();
    for (app, dir, process) in EDITORS {
        let at = |rel: &str| format!("{dir}/{rel}");
        out.push(src(app, AppSupport, &at("logs"), Children, Local, false));
        out.push(Source {
            busy: Some(process),
            ..src(app, AppSupport, &at("CachedData"), Children, Local, false)
        });
        for cache_sub in [
            "Cache",
            "Code Cache",
            "GPUCache",
            "DawnGraphiteCache",
            "DawnWebGPUCache",
        ] {
            out.push(busy_src(
                app,
                AppSupport,
                &at(cache_sub),
                CacheChildren,
                Local,
                process,
            ));
        }
        out.push(src(
            app,
            AppSupport,
            &at("CachedExtensionVSIXs"),
            Children,
            Local,
            false,
        ));
        out.push(src(
            app,
            AppSupport,
            &at("Crashpad/completed"),
            Children,
            Local,
            false,
        ));
        out.push(src(
            app,
            AppSupport,
            &at("User/workspaceStorage"),
            Children,
            Global,
            false,
        ));
    }
    out
}

pub fn base_dir(home: &Path, base: Base) -> PathBuf {
    let mac = cfg!(target_os = "macos");
    match base {
        Base::Home => home.to_path_buf(),
        Base::AppSupport if mac => home.join("Library/Application Support"),
        Base::AppSupport => home.join(".config"),
        Base::UserCache if mac => home.join("Library/Caches"),
        Base::UserCache => home.join(".cache"),
    }
}
