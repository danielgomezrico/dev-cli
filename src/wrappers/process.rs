use std::collections::HashMap;
use std::io::{Read, Write};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::Mutex;
use std::thread;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunResult {
    pub exit_code: i32,
    pub stdout: String,
    pub stderr: String,
}

impl RunResult {
    pub fn new(exit_code: i32, stdout: String, stderr: String) -> Self {
        Self {
            exit_code,
            stdout,
            stderr,
        }
    }

    pub fn success(stdout: String) -> Self {
        Self::new(0, stdout, String::new())
    }

    pub fn failure(exit_code: i32, stderr: String) -> Self {
        Self::new(exit_code, String::new(), stderr)
    }

    pub fn is_success(&self) -> bool {
        self.exit_code == 0
    }
}

pub trait Runner: Send + Sync {
    fn run(&self, executable: &str, args: &[&str], working_dir: Option<&str>) -> RunResult;
    fn which(&self, executable: &str) -> Option<String>;

    fn run_timeout(
        &self,
        executable: &str,
        args: &[&str],
        working_dir: Option<&str>,
        _timeout: Duration,
    ) -> RunResult {
        self.run(executable, args, working_dir)
    }

    fn run_input(
        &self,
        executable: &str,
        args: &[&str],
        working_dir: Option<&str>,
        _input: &str,
        timeout: Duration,
    ) -> RunResult {
        self.run_timeout(executable, args, working_dir, timeout)
    }

    fn call_count(&self) -> usize {
        0
    }
}

pub struct Timed<'a> {
    inner: &'a (dyn Runner + Sync),
    timeout: Duration,
}

impl<'a> Timed<'a> {
    pub fn new(inner: &'a (dyn Runner + Sync), timeout: Duration) -> Self {
        Self { inner, timeout }
    }
}

impl Runner for Timed<'_> {
    fn run(&self, executable: &str, args: &[&str], working_dir: Option<&str>) -> RunResult {
        self.inner
            .run_timeout(executable, args, working_dir, self.timeout)
    }

    fn run_timeout(
        &self,
        executable: &str,
        args: &[&str],
        working_dir: Option<&str>,
        timeout: Duration,
    ) -> RunResult {
        self.inner
            .run_timeout(executable, args, working_dir, timeout)
    }

    fn run_input(
        &self,
        executable: &str,
        args: &[&str],
        working_dir: Option<&str>,
        input: &str,
        timeout: Duration,
    ) -> RunResult {
        self.inner
            .run_input(executable, args, working_dir, input, timeout)
    }

    fn which(&self, executable: &str) -> Option<String> {
        self.inner.which(executable)
    }

    fn call_count(&self) -> usize {
        self.inner.call_count()
    }
}

fn drain(mut reader: impl Read + Send + 'static) -> Receiver<String> {
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = reader.read_to_end(&mut buf);
        let _ = tx.send(String::from_utf8_lossy(&buf).trim().to_string());
    });
    rx
}

fn collect(rx: Option<Receiver<String>>, deadline: Instant) -> String {
    rx.and_then(|rx| {
        rx.recv_timeout(deadline.saturating_duration_since(Instant::now()))
            .ok()
    })
    .unwrap_or_default()
}

pub struct ProcessRunner {
    calls: AtomicUsize,
}

impl ProcessRunner {
    pub fn new() -> Self {
        Self {
            calls: AtomicUsize::new(0),
        }
    }
}

impl Default for ProcessRunner {
    fn default() -> Self {
        Self::new()
    }
}

impl Runner for ProcessRunner {
    fn run(&self, executable: &str, args: &[&str], working_dir: Option<&str>) -> RunResult {
        self.calls.fetch_add(1, Ordering::Relaxed);
        let mut cmd = Command::new(executable);
        cmd.args(args);
        if let Some(dir) = working_dir {
            cmd.current_dir(dir);
        }
        match cmd.output() {
            Ok(output) => RunResult::new(
                output.status.code().unwrap_or(1),
                String::from_utf8_lossy(&output.stdout).trim().to_string(),
                String::from_utf8_lossy(&output.stderr).trim().to_string(),
            ),
            Err(err) => RunResult::new(1, String::new(), err.to_string()),
        }
    }

    fn run_timeout(
        &self,
        executable: &str,
        args: &[&str],
        working_dir: Option<&str>,
        timeout: Duration,
    ) -> RunResult {
        self.run_input(executable, args, working_dir, "", timeout)
    }

    fn run_input(
        &self,
        executable: &str,
        args: &[&str],
        working_dir: Option<&str>,
        input: &str,
        timeout: Duration,
    ) -> RunResult {
        self.calls.fetch_add(1, Ordering::Relaxed);
        let mut cmd = Command::new(executable);
        cmd.args(args)
            .stdin(if input.is_empty() {
                Stdio::null()
            } else {
                Stdio::piped()
            })
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        if let Some(dir) = working_dir {
            cmd.current_dir(dir);
        }
        let mut child = match cmd.spawn() {
            Ok(c) => c,
            Err(err) => return RunResult::new(1, String::new(), err.to_string()),
        };
        if let Some(mut stdin) = child.stdin.take() {
            let input = input.to_string();
            thread::spawn(move || stdin.write_all(input.as_bytes()));
        }
        let out = child.stdout.take().map(drain);
        let err = child.stderr.take().map(drain);
        let deadline = Instant::now() + timeout;
        let mut poll = Duration::from_millis(1);
        loop {
            match child.try_wait() {
                Ok(Some(status)) => {
                    let grace = deadline.max(Instant::now() + Duration::from_secs(1));
                    return RunResult::new(
                        status.code().unwrap_or(1),
                        collect(out, grace),
                        collect(err, grace),
                    );
                }
                Ok(None) if Instant::now() < deadline => {
                    thread::sleep(poll);
                    poll = (poll * 2).min(Duration::from_millis(50));
                }
                _ => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return RunResult::new(
                        1,
                        String::new(),
                        format!("{executable}: timed out after {timeout:?}"),
                    );
                }
            }
        }
    }

    fn which(&self, executable: &str) -> Option<String> {
        self.calls.fetch_add(1, Ordering::Relaxed);
        let which_cmd = if cfg!(target_os = "windows") {
            "where"
        } else {
            "which"
        };
        match Command::new(which_cmd).arg(executable).output() {
            Ok(output) if output.status.success() => String::from_utf8_lossy(&output.stdout)
                .lines()
                .next()
                .map(|l| l.trim().to_string()),
            _ => None,
        }
    }

    fn call_count(&self) -> usize {
        self.calls.load(Ordering::Relaxed)
    }
}

#[derive(Default)]
pub struct FakeRunner {
    responses: Mutex<HashMap<String, RunResult>>,
    binaries: Mutex<HashMap<String, String>>,
    recorded: Mutex<Vec<(String, Vec<String>)>>,
}

impl FakeRunner {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn on_run(&self, key: impl Into<String>, result: RunResult) {
        self.responses.lock().unwrap().insert(key.into(), result);
    }

    pub fn on_which(&self, exe: impl Into<String>, path: impl Into<String>) {
        self.binaries
            .lock()
            .unwrap()
            .insert(exe.into(), path.into());
    }

    pub fn recorded_calls(&self) -> Vec<(String, Vec<String>)> {
        self.recorded.lock().unwrap().clone()
    }
}

impl Runner for FakeRunner {
    fn run(&self, executable: &str, args: &[&str], _working_dir: Option<&str>) -> RunResult {
        let owned_args: Vec<String> = args.iter().map(|s| (*s).to_string()).collect();
        self.recorded
            .lock()
            .unwrap()
            .push((executable.to_string(), owned_args));
        let full_key = if args.is_empty() {
            executable.to_string()
        } else {
            format!("{executable} {}", args.join(" "))
        };
        let map = self.responses.lock().unwrap();
        map.get(&full_key)
            .or_else(|| map.get(executable))
            .cloned()
            .unwrap_or_else(|| RunResult::failure(1, "unmocked command".to_string()))
    }

    fn which(&self, executable: &str) -> Option<String> {
        self.binaries.lock().unwrap().get(executable).cloned()
    }

    fn call_count(&self) -> usize {
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wrappers::test_support::prop::*;

    fn subject() -> ProcessRunner {
        ProcessRunner::new()
    }

    fn fake_subject() -> FakeRunner {
        FakeRunner::new()
    }

    fn timed_subject(inner: &(dyn Runner + Sync), timeout: Duration) -> Timed<'_> {
        Timed::new(inner, timeout)
    }

    fn arb_run_result() -> impl Strategy<Value = RunResult> {
        (
            -2i32..=127i32,
            "[A-Za-z0-9_ ./:-]{0,32}",
            "[A-Za-z0-9_ ./:-]{0,32}",
        )
            .prop_map(|(code, out, err)| RunResult::new(code, out, err))
    }

    #[test]
    fn run_timeout_kills_hung_process_without_sleep_binary() {
        let runner = subject();
        let started = Instant::now();
        let r = runner.run_timeout(
            "tail",
            &["-f", "/dev/null"],
            None,
            Duration::from_millis(25),
        );
        assert!(!r.is_success());
        assert!(r.stderr.contains("timed out"), "{r:?}");
        assert!(started.elapsed() < Duration::from_secs(2));
        assert_eq!(runner.call_count(), 1);
    }

    #[test]
    fn run_timeout_drains_large_pipe_and_fake_runner_satisfies_contract() {
        let runner = subject();
        let r = runner.run_timeout(
            "sh",
            &["-c", "head -c 300000 /dev/zero; echo err >&2; exit 3"],
            None,
            Duration::from_secs(10),
        );
        assert_eq!(r.exit_code, 3);
        assert_eq!(r.stdout.len(), 300_000);
        assert_eq!(r.stderr, "err");

        let fake = fake_subject();
        fake.on_run("git status", RunResult::success("clean".to_string()));
        assert_eq!(fake.run("git", &["status"], None).stdout, "clean");
        assert_eq!(fake.call_count(), 0);
        assert_eq!(fake.recorded_calls().len(), 1);
    }

    #[test]
    fn run_timeout_reports_spawn_failure() {
        let runner = subject();
        let r = runner.run_timeout("dev-no-such-exe", &[], None, Duration::from_secs(1));
        assert!(!r.is_success());
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(32))]

        #[test]
        fn fake_runner_and_timed_decorator_precedence_and_call_recording_hold(
            exe in "[a-z]{2,8}",
            specific_arg in "[a-z0-9_-]{1,8}",
            other_arg in "[a-z0-9_-]{1,8}",
            fallback_res in arb_run_result(),
            specific_res in arb_run_result(),
            bin_path in "/[a-z]{2,6}/[a-z]{2,8}",
            timeout_ms in 1u64..5_000,
        ) {
            prop_assume!(specific_arg != other_arg);
            prop_assert_eq!(fallback_res.is_success(), fallback_res.exit_code == 0);
            prop_assert_eq!(specific_res.is_success(), specific_res.exit_code == 0);

            let fake = fake_subject();
            fake.on_run(exe.clone(), fallback_res.clone());
            fake.on_run(format!("{exe} {specific_arg}"), specific_res.clone());
            fake.on_which(exe.clone(), bin_path.clone());

            let timed = timed_subject(&fake, Duration::from_millis(timeout_ms));
            prop_assert_eq!(timed.which(&exe), Some(bin_path));
            prop_assert_eq!(timed.which("unregistered-bin"), None);

            let got_specific = timed.run(&exe, &[specific_arg.as_str()], None);
            prop_assert_eq!(got_specific, specific_res);

            let got_fallback = timed.run_timeout(
                &exe,
                &[other_arg.as_str()],
                Some("/tmp"),
                Duration::from_millis(timeout_ms),
            );
            prop_assert_eq!(got_fallback, fallback_res);

            let got_unmocked = timed.run("unmocked-exe", &[], None);
            prop_assert!(!got_unmocked.is_success());

            prop_assert_eq!(
                fake.recorded_calls(),
                vec![
                    (exe.clone(), vec![specific_arg]),
                    (exe, vec![other_arg]),
                    ("unmocked-exe".to_string(), Vec::new()),
                ]
            );
        }
    }
}
