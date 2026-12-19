//! clap parse errors → TOON on stdout (exit 2), with the valid flags of the
//! subcommand in play so the agent fixes it in one turn.

use clap::error::{ContextKind, ContextValue, ErrorKind};
use clap::Command;

use crate::output::{Doc, EXIT_OK, EXIT_USAGE};

/// Flags that changed name: old → new.
const RENAMED: &[(&str, &str, &str)] = &[("dev purge", "-v", "-v was renamed; use --verbose")];

pub fn report(e: clap::Error, argv: &[String]) -> i32 {
    match e.kind() {
        ErrorKind::DisplayHelp
        | ErrorKind::DisplayVersion
        | ErrorKind::DisplayHelpOnMissingArgumentOrSubcommand => {
            let _ = e.print();
            EXIT_OK
        }
        _ => {
            println!("{}", render(&e, argv, &crate::cli_command()));
            EXIT_USAGE
        }
    }
}

pub fn render(e: &clap::Error, argv: &[String], root: &Command) -> String {
    let (path, cmd) = subcommand_in_play(root, argv);
    let flags = valid_flags(&cmd);
    let strings = |k: ContextKind| -> Vec<String> {
        match e.get(k) {
            Some(ContextValue::String(s)) => vec![s.clone()],
            Some(ContextValue::Strings(v)) => v.clone(),
            _ => Vec::new(),
        }
    };
    let invalid = strings(ContextKind::InvalidArg);
    let mut help: Vec<String> = Vec::new();
    let msg = match e.kind() {
        ErrorKind::UnknownArgument => {
            let token = invalid
                .first()
                .map(|s| s.split_whitespace().next().unwrap_or(s).to_string())
                .unwrap_or_default();
            if let Some((_, _, hint)) = RENAMED
                .iter()
                .find(|(p, old, _)| *p == path && *old == token)
            {
                help.push(hint.to_string());
            }
            if token == "--version" || token == "-V" {
                help.push("the version flag works only alone: `dev --version`".into());
            }
            if token.starts_with('-') {
                format!("unknown flag {token} for `{path}`")
            } else {
                format!("unexpected argument `{token}` for `{path}`")
            }
        }
        ErrorKind::MissingRequiredArgument => format!(
            "missing required argument(s) for `{path}`: {}",
            invalid.join(", ")
        ),
        ErrorKind::InvalidValue | ErrorKind::ValueValidation => {
            let value = strings(ContextKind::InvalidValue).join(", ");
            let valid = strings(ContextKind::ValidValue);
            if !valid.is_empty() {
                help.push(format!(
                    "valid values for {}: {}",
                    invalid.join(", "),
                    valid.join(", ")
                ));
            }
            match e.kind() {
                ErrorKind::ValueValidation => first_line(e),
                _ => format!("invalid value `{value}` for {}", invalid.join(", ")),
            }
        }
        ErrorKind::InvalidSubcommand => {
            let sub = strings(ContextKind::InvalidSubcommand).join(", ");
            format!("unknown subcommand `{sub}` for `{path}`")
        }
        _ => first_line(e),
    };
    if !flags.is_empty() {
        help.push(format!(
            "valid flags for `{path}`: {} (--help always allowed)",
            flags.join(", ")
        ));
    }
    let subs: Vec<String> = cmd
        .get_subcommands()
        .map(|s| s.get_name().to_string())
        .filter(|n| n != "help")
        .collect();
    if !subs.is_empty() {
        help.push(format!("subcommands: {}", subs.join(", ")));
    }
    if let Some(u) = usage(&cmd, &path) {
        help.push(u);
    }
    Doc::new().set("error", msg).help(help).render()
}

fn first_line(e: &clap::Error) -> String {
    let text = e.render().to_string();
    text.lines()
        .next()
        .unwrap_or("invalid arguments")
        .trim_start_matches("error: ")
        .replace('\'', "`")
}

/// Deepest subcommand named in argv, with its `dev a b` path.
fn subcommand_in_play(root: &Command, argv: &[String]) -> (String, Command) {
    let mut cmd = root.clone();
    let mut path = vec!["dev".to_string()];
    for a in argv.iter().skip(1) {
        if a.starts_with('-') {
            continue;
        }
        let next = cmd
            .get_subcommands()
            .find(|s| s.get_name() == a || s.get_all_aliases().any(|al| al == a))
            .cloned();
        match next {
            Some(s) => {
                path.push(s.get_name().to_string());
                cmd = s;
            }
            None => break,
        }
    }
    (path.join(" "), cmd)
}

fn valid_flags(cmd: &Command) -> Vec<String> {
    cmd.get_arguments()
        .filter(|a| !a.is_positional() && a.get_id() != "help")
        .map(|a| match (a.get_long(), a.get_short()) {
            (Some(l), Some(s)) => format!("--{l}/-{s}"),
            (Some(l), None) => format!("--{l}"),
            (None, Some(s)) => format!("-{s}"),
            (None, None) => a.get_id().to_string(),
        })
        .collect()
}

fn usage(cmd: &Command, path: &str) -> Option<String> {
    let mut c = cmd.clone().bin_name(path);
    let u = c.render_usage().to_string();
    let u = u.trim_start_matches("Usage: ").trim();
    (!u.is_empty()).then(|| format!("usage: {u}"))
}
