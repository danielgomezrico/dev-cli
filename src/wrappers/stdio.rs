use std::cell::RefCell;
use std::io::Read;
use std::sync::Mutex;

use crate::logger::LogSink;

#[derive(Default)]
struct CapturedIo {
    stdin: String,
    stdout: String,
    stderr: String,
}

thread_local! {
    static CAPTURED: RefCell<Option<CapturedIo>> = const { RefCell::new(None) };
    static TRANSCRIPT: RefCell<Option<String>> = const { RefCell::new(None) };
}

pub fn with_transcript<R>(f: impl FnOnce() -> R) -> (R, String) {
    let prev = TRANSCRIPT.with(|slot| slot.replace(Some(String::new())));
    let result = f();
    let text = TRANSCRIPT.with(|slot| slot.replace(prev));
    (result, text.unwrap_or_default())
}

pub fn transcribe(text: &str) {
    TRANSCRIPT.with(|slot| {
        if let Some(buf) = slot.borrow_mut().as_mut() {
            buf.push_str(text);
        }
    });
}

pub fn with_captured_io<R>(stdin: &str, f: impl FnOnce() -> R) -> (R, String, String) {
    let prev = CAPTURED.with(|slot| {
        slot.replace(Some(CapturedIo {
            stdin: stdin.to_string(),
            stdout: String::new(),
            stderr: String::new(),
        }))
    });
    let result = f();
    let io = CAPTURED
        .with(|slot| std::mem::replace(&mut *slot.borrow_mut(), prev))
        .unwrap_or_default();
    (result, io.stdout, io.stderr)
}

pub fn is_captured() -> bool {
    CAPTURED.with(|slot| slot.borrow().is_some())
}

pub fn print_out(text: &str) {
    transcribe(text);
    let captured = CAPTURED.with(|slot| {
        if let Some(buf) = slot.borrow_mut().as_mut() {
            buf.stdout.push_str(text);
            true
        } else {
            false
        }
    });
    if !captured {
        print!("{text}");
    }
}

pub fn println_out(text: &str) {
    transcribe(text);
    transcribe("\n");
    let captured = CAPTURED.with(|slot| {
        if let Some(buf) = slot.borrow_mut().as_mut() {
            buf.stdout.push_str(text);
            buf.stdout.push('\n');
            true
        } else {
            false
        }
    });
    if !captured {
        println!("{text}");
    }
}

pub fn eprintln_out(text: &str) {
    transcribe(text);
    transcribe("\n");
    let captured = CAPTURED.with(|slot| {
        if let Some(buf) = slot.borrow_mut().as_mut() {
            buf.stderr.push_str(text);
            buf.stderr.push('\n');
            true
        } else {
            false
        }
    });
    if !captured {
        eprintln!("{text}");
    }
}

pub fn read_stdin_to_string() -> String {
    if let Some(input) = CAPTURED.with(|slot| slot.borrow().as_ref().map(|b| b.stdin.clone())) {
        return input;
    }
    let mut input = String::new();
    if let Err(err) = std::io::stdin().read_to_string(&mut input) {
        crate::logger::d(|| format!("stdin read ended: {err}"));
    }
    input
}

pub struct ConsoleLogSink;

impl LogSink for ConsoleLogSink {
    fn write(&self, level: &'static str, line: &str) {
        eprintln_out(&format!("[{level}] {line}"));
    }
}

pub trait OutputWriter: Send + Sync {
    fn write_stdout(&self, line: &str);
    fn write_stderr(&self, line: &str);
}

pub struct StdIoWriter;

impl OutputWriter for StdIoWriter {
    fn write_stdout(&self, line: &str) {
        println!("{line}");
    }

    fn write_stderr(&self, line: &str) {
        eprintln!("{line}");
    }
}

#[derive(Default)]
pub struct BufferWriter {
    pub stdout: Mutex<Vec<String>>,
    pub stderr: Mutex<Vec<String>>,
}

impl BufferWriter {
    pub fn new() -> Self {
        Self::default()
    }
}

impl OutputWriter for BufferWriter {
    fn write_stdout(&self, line: &str) {
        self.stdout.lock().unwrap().push(line.to_string());
    }

    fn write_stderr(&self, line: &str) {
        self.stderr.lock().unwrap().push(line.to_string());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wrappers::test_support::prop::*;

    fn subject() -> BufferWriter {
        BufferWriter::new()
    }

    #[test]
    fn buffer_writer_and_thread_capture_isolate_stdout_and_stderr() {
        let out = subject();
        out.write_stdout("alpha");
        out.write_stderr("beta");
        assert_eq!(*out.stdout.lock().unwrap(), vec!["alpha"]);
        assert_eq!(*out.stderr.lock().unwrap(), vec!["beta"]);

        let (val, stdout, stderr) = with_captured_io("payload", || {
            println_out("hello");
            eprintln_out("warn");
            read_stdin_to_string()
        });
        assert_eq!(val, "payload");
        assert_eq!(stdout, "hello\n");
        assert_eq!(stderr, "warn\n");
    }

    #[test]
    fn a_transcript_holds_shown_logged_and_hidden_text_and_ends_with_its_scope() {
        let ((_, transcript), stdout, stderr) = with_captured_io("", || {
            with_transcript(|| {
                println_out("shown");
                transcribe("hidden\n");
                ConsoleLogSink.write("WARN", "careful");
            })
        });
        assert_eq!(transcript, "shown\nhidden\n[WARN] careful\n");
        assert_eq!(stdout, "shown\n");
        assert_eq!(stderr, "[WARN] careful\n");
        let ((), after, _) = with_captured_io("", || transcribe("lost"));
        assert_eq!(after, "");
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(32))]

        #[test]
        fn captured_io_and_buffer_writer_separate_streams_and_restore_nested_scopes(
            outer_stdin in "[A-Za-z0-9 _:-]{0,32}",
            inner_stdin in "[A-Za-z0-9 _:-]{0,32}",
            ops in collection::vec((0u8..3, "[A-Za-z0-9 _./-]{0,20}"), 0..24),
        ) {
            let writer = subject();
            let mut exp_buf_out: Vec<String> = Vec::new();
            let mut exp_buf_err: Vec<String> = Vec::new();
            let mut exp_cap_out = String::new();
            let mut exp_cap_err = String::new();

            let (seen_before, seen_inner, seen_after, got_out, got_err) = {
                let mut inner_seen = String::new();
                let mut after_seen = String::new();
                let (before_seen, out_s, err_s) = with_captured_io(&outer_stdin, || {
                    let b = read_stdin_to_string();
                    for (kind, text) in &ops {
                        match kind {
                            0 => {
                                print_out(text);
                                exp_cap_out.push_str(text);
                            }
                            1 => {
                                println_out(text);
                                writer.write_stdout(text);
                                exp_cap_out.push_str(text);
                                exp_cap_out.push('\n');
                                exp_buf_out.push(text.clone());
                            }
                            _ => {
                                eprintln_out(text);
                                writer.write_stderr(text);
                                exp_cap_err.push_str(text);
                                exp_cap_err.push('\n');
                                exp_buf_err.push(text.clone());
                            }
                        }
                    }
                    let (in_s, sub_out, sub_err) = with_captured_io(&inner_stdin, || {
                        print_out("inner-out");
                        eprintln_out("inner-err");
                        read_stdin_to_string()
                    });
                    assert_eq!(sub_out, "inner-out");
                    assert_eq!(sub_err, "inner-err\n");
                    inner_seen = in_s;
                    after_seen = read_stdin_to_string();
                    b
                });
                (before_seen, inner_seen, after_seen, out_s, err_s)
            };

            prop_assert_eq!(seen_before, outer_stdin.clone());
            prop_assert_eq!(seen_inner, inner_stdin);
            prop_assert_eq!(seen_after, outer_stdin);
            prop_assert_eq!(got_out, exp_cap_out);
            prop_assert_eq!(got_err, exp_cap_err);
            prop_assert_eq!(&*writer.stdout.lock().unwrap(), &exp_buf_out);
            prop_assert_eq!(&*writer.stderr.lock().unwrap(), &exp_buf_err);
        }
    }
}
