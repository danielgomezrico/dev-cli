use std::path::{Path, PathBuf};

use crate::engine::config;
use crate::engine::disk::{self, Level, Volume};
use crate::engine::fs_size::compact_size;
use crate::engine::output::{self, Doc, JsonVal};
use crate::wrappers::env;
use crate::wrappers::fs;
use crate::wrappers::json;
pub use crate::wrappers::process::Runner as CmdRunner;
use crate::wrappers::stdio::{print_out, println_out, read_stdin_to_string};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConfigReq {
    List,
    Get { key: String },
    Set { key: String, value: String },
    Unset { key: String },
}

pub struct AgentRuntime<'a> {
    pub runner: &'a (dyn CmdRunner + Sync),
}

impl<'a> AgentRuntime<'a> {
    pub fn new(runner: &'a (dyn CmdRunner + Sync)) -> Self {
        Self { runner }
    }
}

pub fn load_config(warn: Option<u64>, critical: Option<u64>) -> Result<config::Config, i32> {
    let mut cfg = config::load_strict().map_err(|e| {
        output::error(
            &e,
            vec![format!(
                "Fix that value, or delete {} to go back to defaults",
                config::Config::default_path().display()
            )],
            output::EXIT_ERROR,
        )
    })?;
    if let Some(w) = warn {
        cfg.override_with("disk.warn_free", w);
    }
    if let Some(c) = critical {
        cfg.override_with("disk.critical_free", c);
    }
    Ok(cfg)
}

pub fn watched_volumes(cfg: &config::Config, extra: &[PathBuf]) -> Vec<Volume> {
    let home = fs::home_dir();
    let mut paths = vec![env::current_dir().unwrap_or_else(|| home.clone()), home];
    paths.extend(extra.iter().cloned());
    disk::volumes(&paths, &cfg.thresholds())
}

pub fn disk_table(vols: &[Volume], home: &Path) -> JsonVal {
    output::table(
        vols.iter()
            .map(|v| {
                vec![
                    (
                        "volume",
                        JsonVal::from(crate::engine::candidate::display_path(&v.mount, home)),
                    ),
                    ("free", JsonVal::from(compact_size(v.free))),
                    ("pct", JsonVal::from(format!("{}%", v.pct_free()))),
                    ("level", JsonVal::from(v.level.as_str())),
                ]
            })
            .collect(),
    )
}

pub fn worst(vols: &[Volume]) -> Level {
    vols.iter().map(|v| v.level).max().unwrap_or(Level::Ok)
}

pub fn home_dir() -> PathBuf {
    fs::home_dir()
}

pub fn self_pid() -> i32 {
    env::process_id() as i32
}

pub fn bin_display(home: &Path) -> String {
    env::current_exe()
        .and_then(|p| fs::canonicalize(&p).ok())
        .map(|p| crate::engine::candidate::display_path(&p, home))
        .unwrap_or_else(|| "dev".into())
}

pub fn read_file_text(path: &Path) -> std::io::Result<String> {
    fs::read_to_string(path)
}

pub fn path_exists(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok()
}

pub fn remove_dir_raw(path: &Path) -> std::io::Result<()> {
    fs::remove_dir_all(path)
}

pub fn write_stdout_raw(text: &str) {
    print_out(text);
}

pub fn write_stdout_line(text: &str) {
    println_out(text);
}

pub fn read_stdin_payload() -> String {
    read_stdin_to_string()
}

pub fn parse_hook_json(input: &str) -> Option<JsonVal> {
    json::parse_str(input).ok()
}

pub fn minify_hook_json(val: &JsonVal) -> String {
    json::to_minified_string(val)
}

pub fn emit_doc(doc: Doc) {
    doc.print();
}

#[cfg(test)]
pub fn new_test_process_runner() -> impl CmdRunner {
    crate::wrappers::process::ProcessRunner::new()
}

#[cfg(test)]
pub use crate::wrappers::process::RunResult as TestRunResult;

#[cfg(test)]
pub use crate::wrappers::test_support::TempSandbox;

#[cfg(test)]
pub fn create_dir_all(path: &Path) -> std::io::Result<()> {
    fs::create_dir_all(path)
}

#[cfg(test)]
pub fn write_text(path: &Path, text: &str) -> std::io::Result<()> {
    fs::write_string(path, text)
}
