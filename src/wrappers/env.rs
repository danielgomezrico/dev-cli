use std::cell::RefCell;
use std::collections::HashMap;
use std::ffi::OsString;
use std::path::PathBuf;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

thread_local! {
    static THREAD_ENV: RefCell<Option<HashMap<String, String>>> = const { RefCell::new(None) };
}

pub fn with_thread_env<R>(pairs: &[(&str, &str)], f: impl FnOnce() -> R) -> R {
    let map: HashMap<String, String> = pairs
        .iter()
        .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
        .collect();
    let prev = THREAD_ENV.with(|slot| slot.replace(Some(map)));
    let out = f();
    THREAD_ENV.with(|slot| {
        *slot.borrow_mut() = prev;
    });
    out
}

pub fn var(key: &str) -> Option<String> {
    if let Some(found) =
        THREAD_ENV.with(|slot| slot.borrow().as_ref().and_then(|m| m.get(key).cloned()))
    {
        return Some(found);
    }
    std::env::var(key).ok()
}

pub fn var_os(key: &str) -> Option<OsString> {
    if let Some(found) = THREAD_ENV.with(|slot| {
        slot.borrow()
            .as_ref()
            .and_then(|m| m.get(key).map(OsString::from))
    }) {
        return Some(found);
    }
    std::env::var_os(key)
}

pub fn current_dir() -> Option<PathBuf> {
    std::env::current_dir().ok()
}

pub fn current_exe() -> Option<PathBuf> {
    std::env::current_exe().ok()
}

pub fn temp_dir() -> PathBuf {
    std::env::temp_dir()
}

pub fn split_paths(value: &OsString) -> Vec<PathBuf> {
    std::env::split_paths(value).collect()
}

pub fn process_id() -> u32 {
    std::process::id()
}

pub fn exit_process(code: i32) -> ! {
    std::process::exit(code)
}

pub trait EnvSource: Send + Sync {
    fn get(&self, key: &str) -> Option<String>;
}

pub struct OsEnv;

impl EnvSource for OsEnv {
    fn get(&self, key: &str) -> Option<String> {
        var(key)
    }
}

#[derive(Default, Clone)]
pub struct FakeEnv {
    vars: HashMap<String, String>,
}

impl FakeEnv {
    pub fn from_pairs(pairs: &[(&str, &str)]) -> Self {
        Self {
            vars: pairs
                .iter()
                .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
                .collect(),
        }
    }
}

impl EnvSource for FakeEnv {
    fn get(&self, key: &str) -> Option<String> {
        self.vars.get(key).cloned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn subject(pairs: &[(&str, &str)]) -> FakeEnv {
        FakeEnv::from_pairs(pairs)
    }

    #[test]
    fn env_sources_lookup_and_version_is_present() {
        let env = subject(&[("DEV_PLAN_LIMIT", "25")]);
        assert_eq!(env.get("DEV_PLAN_LIMIT").as_deref(), Some("25"));
        assert_eq!(env.get("MISSING"), None);
        assert!(!VERSION.is_empty());
        assert_eq!(OsEnv.get("DEFINITELY_UNSET_DEV_TEST_KEY"), None);
    }
}
