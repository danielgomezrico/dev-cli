#[cfg(test)]
pub struct TempSandbox {
    inner: tempfile::TempDir,
}

#[cfg(test)]
impl TempSandbox {
    pub fn new() -> Self {
        Self {
            inner: tempfile::TempDir::new().expect("tempdir"),
        }
    }

    pub fn path(&self) -> &std::path::Path {
        self.inner.path()
    }
}

#[cfg(test)]
impl Default for TempSandbox {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
pub fn thread_cpu_time() -> std::time::Duration {
    let mut ts: libc::timespec = unsafe { std::mem::zeroed() };
    let r = unsafe { libc::clock_gettime(libc::CLOCK_THREAD_CPUTIME_ID, &mut ts) };
    assert_eq!(r, 0, "the thread CPU clock is not readable");
    std::time::Duration::new(ts.tv_sec as u64, ts.tv_nsec as u32)
}

#[cfg(test)]
pub mod prop {
    pub use proptest::collection;
    pub use proptest::option as prop_option;
    pub use proptest::prelude::*;
    pub use proptest::sample as prop_sample;

    pub fn arb_toml_ident() -> impl Strategy<Value = String> {
        "[a-z][a-z0-9_]{0,10}"
    }

    pub fn arb_dotted_toml_key() -> impl Strategy<Value = String> {
        (arb_toml_ident(), arb_toml_ident()).prop_map(|(table, key)| format!("{table}.{key}"))
    }
}
