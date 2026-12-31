use std::path::{Path, PathBuf};
use std::time::{Instant, SystemTime};

use super::deletion_log::{rfc3339, rotate_if_big};
use crate::logger::{scrub_layout, w};
use crate::wrappers::env;
use crate::wrappers::fs;
use crate::wrappers::json::{self, obj, JsonVal};
use crate::wrappers::stdio::with_transcript;
use crate::wrappers::style::strip_ansi;

pub const FILE_NAME: &str = "free-runs.log";
pub const MAX_BYTES: u64 = 10 * 1024 * 1024;

pub fn path_in(dir: &Path) -> PathBuf {
    dir.join(FILE_NAME)
}

pub fn recorded(dir: &Path, argv: &[String], now: SystemTime, run: impl FnOnce() -> i32) -> i32 {
    let started = Instant::now();
    let (code, output) = with_transcript(run);
    let elapsed_ms = started.elapsed().as_millis() as u64;
    let args: Vec<String> = argv.iter().skip(1).map(|a| scrub_layout(a)).collect();
    let cwd = env::current_dir().map_or_else(String::new, |p| p.display().to_string());
    let line = json::to_minified_string(&obj([
        ("ts", JsonVal::from(rfc3339(now))),
        ("version", JsonVal::from(env::VERSION)),
        ("args", JsonVal::from(args)),
        ("cwd", JsonVal::from(cwd)),
        ("exit", JsonVal::from(code)),
        ("elapsed_ms", JsonVal::from(elapsed_ms)),
        ("output", JsonVal::from(scrub_layout(&strip_ansi(&output)))),
    ]));
    if let Err(err) = append(dir, &line, MAX_BYTES) {
        w(format!(
            "could not record this run in {}: {err}",
            path_in(dir).display()
        ));
    }
    code
}

fn append(dir: &Path, line: &str, max_bytes: u64) -> std::io::Result<()> {
    let path = path_in(dir);
    rotate_if_big(&path, max_bytes)?;
    fs::append_line(&path, line)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wrappers::stdio::{println_out, with_captured_io};
    use crate::wrappers::test_support::{prop::*, TempSandbox};
    use std::time::{Duration, UNIX_EPOCH};

    fn subject(dir: &Path, args: &[&str], text: &str, code: i32) -> (i32, String) {
        let argv: Vec<String> = args.iter().map(|a| (*a).to_string()).collect();
        let now = UNIX_EPOCH + Duration::from_secs(951_782_400);
        let (got, stdout, _) = with_captured_io("", || {
            recorded(dir, &argv, now, || {
                println_out(text);
                code
            })
        });
        (got, stdout)
    }

    fn runs(dir: &Path) -> Vec<JsonVal> {
        fs::read_lines(&path_in(dir))
            .unwrap()
            .iter()
            .map(|l| json::parse_str(l).unwrap())
            .collect()
    }

    fn str_at<'a>(v: &'a JsonVal, k: &str) -> Option<&'a str> {
        v.get(k).and_then(JsonVal::as_str)
    }

    #[test]
    fn a_run_is_one_line_with_plain_output_and_no_secret() {
        let tmp = TempSandbox::new();
        let shown = "\u{1b}[32mitems\u{1b}[0m\n  a1   API_TOKEN=xyz987";
        let (code, stdout) = subject(tmp.path(), &["dev", "free-ram-space"], shown, 2);
        assert_eq!(code, 2);
        assert_eq!(stdout, format!("{shown}\n"));
        let found = runs(tmp.path());
        assert_eq!(found.len(), 1);
        assert_eq!(str_at(&found[0], "ts"), Some("2000-02-29T00:00:00Z"));
        assert_eq!(str_at(&found[0], "version"), Some(env::VERSION));
        assert_eq!(found[0].get("exit").and_then(JsonVal::as_u64), Some(2));
        assert_eq!(
            str_at(&found[0], "output"),
            Some("items\n  a1   API_TOKEN=[REDACTED]\n")
        );
    }

    #[test]
    fn a_full_file_is_kept_once_as_the_older_file() {
        let tmp = TempSandbox::new();
        for line in ["first", "second", "third"] {
            append(tmp.path(), line, 1).unwrap();
        }
        let older = tmp.path().join(format!("{FILE_NAME}.1"));
        assert_eq!(fs::read_to_string(&older).unwrap(), "second\n");
        assert_eq!(fs::read_to_string(&path_in(tmp.path())).unwrap(), "third\n");
    }

    #[test]
    fn a_log_that_cannot_be_written_never_changes_the_run() {
        let tmp = TempSandbox::new();
        let blocker = tmp.path().join("file");
        fs::write_string(&blocker, "").unwrap();
        let (code, stdout) = subject(&blocker.join("sub"), &["dev"], "done", 0);
        assert_eq!((code, stdout.as_str()), (0, "done\n"));
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(32))]

        #[test]
        fn every_run_adds_one_line_that_holds_what_was_shown(
            shown in collection::vec("[a-z0-9 /.\"\\\\\n]{0,40}", 1..6),
        ) {
            let tmp = TempSandbox::new();
            for text in &shown {
                subject(tmp.path(), &["dev", "free-disk-space"], text, 0);
            }
            let found = runs(tmp.path());
            prop_assert_eq!(found.len(), shown.len());
            for (run, text) in found.iter().zip(&shown) {
                let expected = format!("{text}\n");
                prop_assert_eq!(str_at(run, "output"), Some(expected.as_str()));
            }
        }
    }
}
