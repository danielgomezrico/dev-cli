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
pub mod prop {
    pub use proptest::collection;
    pub use proptest::option as prop_option;
    pub use proptest::prelude::*;
    pub use proptest::sample as prop_sample;
}
