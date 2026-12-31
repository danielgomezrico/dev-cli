use std::borrow::Cow;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

static DEBUG_ENABLED: AtomicBool = AtomicBool::new(false);

pub trait LogSink: Send + Sync {
    fn write(&self, level: &'static str, line: &str);
}

struct StderrSink;

impl LogSink for StderrSink {
    fn write(&self, level: &'static str, line: &str) {
        if level == "ERROR" || level == "WARN" || level == "DEBUG" {
            eprintln!("[{level}] {line}");
        }
    }
}

fn sink_slot() -> &'static Mutex<Arc<dyn LogSink>> {
    static SINK: OnceLock<Mutex<Arc<dyn LogSink>>> = OnceLock::new();
    SINK.get_or_init(|| Mutex::new(Arc::new(StderrSink)))
}

pub trait LogInput {
    fn into_cow(self) -> Cow<'static, str>;
}

impl LogInput for &'static str {
    fn into_cow(self) -> Cow<'static, str> {
        Cow::Borrowed(self)
    }
}

impl LogInput for String {
    fn into_cow(self) -> Cow<'static, str> {
        Cow::Owned(self)
    }
}

impl LogInput for &String {
    fn into_cow(self) -> Cow<'static, str> {
        Cow::Owned(self.clone())
    }
}

impl<F> LogInput for F
where
    F: FnOnce() -> String,
{
    fn into_cow(self) -> Cow<'static, str> {
        Cow::Owned(self())
    }
}

pub fn set_debug(enabled: bool) {
    DEBUG_ENABLED.store(enabled, Ordering::Relaxed);
}

pub fn debug_enabled() -> bool {
    DEBUG_ENABLED.load(Ordering::Relaxed)
}

pub fn set_sink(sink: Arc<dyn LogSink>) {
    if let Ok(mut guard) = sink_slot().lock() {
        *guard = sink;
    }
}

pub fn reset_sink() {
    set_sink(Arc::new(StderrSink));
}

fn is_secret_key(key: &str) -> bool {
    let upper = key.to_ascii_uppercase();
    upper.contains("KEY")
        || upper.contains("TOKEN")
        || upper.contains("SECRET")
        || upper.contains("PASSWORD")
}

fn scrub_token(token: &str, out: &mut String) {
    for sep in ['=', ':'] {
        if let Some((k, v)) = token.split_once(sep) {
            if is_secret_key(k) && !v.is_empty() {
                out.push_str(k);
                out.push(sep);
                out.push_str("[REDACTED]");
                return;
            }
            if sep == '=' {
                if let Some(pos) = v.find("op://") {
                    out.push_str(k);
                    out.push('=');
                    out.push_str(&v[..pos]);
                    out.push_str("op://[REDACTED]");
                    return;
                }
            }
        }
    }
    if let Some(pos) = token.find("op://") {
        out.push_str(&token[..pos]);
        out.push_str("op://[REDACTED]");
    } else {
        out.push_str(token);
    }
}

pub fn scrub_secrets(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for (idx, token) in raw.split_whitespace().enumerate() {
        if idx > 0 {
            out.push(' ');
        }
        scrub_token(token, &mut out);
    }
    out
}

pub fn scrub_layout(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for piece in raw.split_inclusive(char::is_whitespace) {
        let token = piece.trim_end();
        scrub_token(token, &mut out);
        out.push_str(&piece[token.len()..]);
    }
    out
}

fn emit(level: &'static str, text: &str) {
    let clean = scrub_secrets(text);
    let current = sink_slot().lock().ok().map(|g| Arc::clone(&g));
    if let Some(sink) = current {
        sink.write(level, &clean);
    }
}

pub fn d(msg: impl LogInput) {
    if !DEBUG_ENABLED.load(Ordering::Relaxed) {
        return;
    }
    let cow = msg.into_cow();
    emit("DEBUG", &cow);
}

pub fn w(msg: impl LogInput) {
    let cow = msg.into_cow();
    emit("WARN", &cow);
}

pub fn e(msg: impl LogInput) {
    let cow = msg.into_cow();
    emit("ERROR", &cow);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    struct CaptureSink {
        lines: Mutex<Vec<(String, String)>>,
    }

    impl CaptureSink {
        fn new() -> Self {
            Self {
                lines: Mutex::new(Vec::new()),
            }
        }

        fn snapshot(&self) -> Vec<(String, String)> {
            self.lines.lock().unwrap().clone()
        }
    }

    impl LogSink for CaptureSink {
        fn write(&self, level: &'static str, line: &str) {
            self.lines
                .lock()
                .unwrap()
                .push((level.to_string(), line.to_string()));
        }
    }

    fn subject() -> Arc<CaptureSink> {
        Arc::new(CaptureSink::new())
    }

    #[test]
    fn line_reaches_fake_sink_and_scrubs_secrets_while_debug_off_is_zero_cost() {
        static SERIAL: Mutex<()> = Mutex::new(());
        let _guard = SERIAL.lock().unwrap();
        let fake = subject();
        set_sink(fake.clone());
        set_debug(false);

        let evaluated = AtomicUsize::new(0);
        d(|| {
            evaluated.fetch_add(1, Ordering::SeqCst);
            "expensive debug payload".to_string()
        });
        assert_eq!(evaluated.load(Ordering::SeqCst), 0);

        w("API_TOKEN=xyz987 op://proj-cli-dev/dev-config/item");
        e(String::from("disk failure"));

        set_debug(true);
        d(|| {
            evaluated.fetch_add(1, Ordering::SeqCst);
            "debug active".to_string()
        });
        set_debug(false);
        reset_sink();

        assert_eq!(evaluated.load(Ordering::SeqCst), 1);
        let captured = fake.snapshot();
        assert_eq!(captured.len(), 3);
        assert_eq!(
            captured[0],
            (
                "WARN".to_string(),
                "API_TOKEN=[REDACTED] op://[REDACTED]".to_string()
            )
        );
        assert_eq!(
            captured[1],
            ("ERROR".to_string(), "disk failure".to_string())
        );
        assert_eq!(
            captured[2],
            ("DEBUG".to_string(), "debug active".to_string())
        );
    }
}
