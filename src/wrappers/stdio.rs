use std::cell::RefCell;
use std::io::Read;
use std::sync::Mutex;

#[derive(Default)]
struct CapturedIo {
    stdin: String,
    stdout: String,
    stderr: String,
}

thread_local! {
    static CAPTURED: RefCell<Option<CapturedIo>> = const { RefCell::new(None) };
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

pub fn print_out(text: &str) {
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
}
