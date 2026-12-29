use std::io::Read;
use std::sync::Mutex;

pub fn print_out(text: &str) {
    print!("{text}");
}

pub fn println_out(text: &str) {
    println!("{text}");
}

pub fn eprintln_out(text: &str) {
    eprintln!("{text}");
}

pub fn read_stdin_to_string() -> String {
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
    fn buffer_writer_captures_stdout_and_stderr() {
        let out = subject();
        out.write_stdout("alpha");
        out.write_stderr("beta");
        assert_eq!(*out.stdout.lock().unwrap(), vec!["alpha"]);
        assert_eq!(*out.stderr.lock().unwrap(), vec!["beta"]);
    }
}
