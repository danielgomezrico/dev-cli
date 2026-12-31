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

pub fn inherit_thread_env<R>(f: impl FnOnce() -> R) -> impl FnOnce() -> R {
    let env = THREAD_ENV.with(|slot| slot.borrow().clone());
    move || {
        THREAD_ENV.with(|slot| slot.replace(env));
        f()
    }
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
    use crate::wrappers::test_support::prop::*;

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

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(32))]

        #[test]
        fn fake_env_and_nested_thread_env_resolve_and_restore_lexically(
            outer in collection::vec(
                ("DEV_PROP_[A-Z]{1,6}", "[A-Za-z0-9_./:-]{0,20}"),
                1..8
            ),
            inner in collection::vec(
                ("DEV_PROP_[A-Z]{1,6}", "[A-Za-z0-9_./:-]{0,20}"),
                1..8
            ),
        ) {
            let outer_refs: Vec<(&str, &str)> =
                outer.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
            let inner_refs: Vec<(&str, &str)> =
                inner.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
            let outer_fake = subject(&outer_refs);
            let inner_fake = subject(&inner_refs);

            for (k, _) in &outer {
                prop_assert_eq!(OsEnv.get(k), None);
            }

            with_thread_env(&outer_refs, || {
                for (k, _) in &outer {
                    let exp = outer_fake.get(k);
                    assert_eq!(var(k), exp);
                    assert_eq!(OsEnv.get(k), exp);
                    assert_eq!(var_os(k), exp.map(OsString::from));
                }
                with_thread_env(&inner_refs, || {
                    for (k, _) in &inner {
                        assert_eq!(var(k), inner_fake.get(k));
                        assert_eq!(OsEnv.get(k), inner_fake.get(k));
                    }
                });
                for (k, _) in &outer {
                    assert_eq!(var(k), outer_fake.get(k));
                }
            });

            for (k, _) in &outer {
                prop_assert_eq!(var(k), None);
            }
        }

        #[test]
        fn split_paths_round_trips_joined_segments(
            segments in collection::vec("/[a-z]{1,8}/[a-z0-9_-]{1,8}", 1..8)
        ) {
            let expected: Vec<PathBuf> = segments.into_iter().map(PathBuf::from).collect();
            let joined = std::env::join_paths(&expected).unwrap();
            prop_assert_eq!(split_paths(&joined), expected);
        }
    }
}
