use std::any::{type_name, TypeId};
use std::sync::Arc;

use dependency_injector::Container;

#[derive(Clone)]
pub struct Injector {
    inner: Container,
}

impl Default for Injector {
    fn default() -> Self {
        Self::new()
    }
}

impl Injector {
    pub fn new() -> Self {
        Self {
            inner: Container::new(),
        }
    }

    pub fn register<T: Send + Sync + 'static>(&self, instance: T) {
        self.inner.singleton(instance);
    }

    pub fn register_arc<T: Send + Sync + 'static>(&self, instance: Arc<T>) {
        self.inner.register_by_id(TypeId::of::<T>(), instance);
    }

    pub fn try_resolve<T: Send + Sync + 'static>(&self) -> Option<Arc<T>> {
        self.inner.get::<T>().ok()
    }

    pub fn resolve<T: Send + Sync + 'static>(&self) -> Arc<T> {
        self.inner
            .get::<T>()
            .unwrap_or_else(|_| panic!("unregistered dependency `{}`", type_name::<T>()))
    }

    pub fn override_with<T: Send + Sync + 'static>(&self, replacement: T) -> Self {
        let child = self.inner.scope();
        child.singleton(replacement);
        Self { inner: child }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wrappers::test_support::prop::*;

    #[derive(Debug, Clone, PartialEq, Eq)]
    struct SampleLabel(String);

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    struct SampleLimit(u64);

    #[derive(Debug, PartialEq, Eq)]
    struct MissingDep;

    fn subject(label: &str, limit: Arc<SampleLimit>) -> Injector {
        let inj = Injector::new();
        inj.register(SampleLabel(label.to_string()));
        inj.register_arc(limit);
        inj
    }

    #[test]
    fn each_registered_type_resolves_and_one_line_override_replaces_single_instance() {
        let arc_limit = Arc::new(SampleLimit(50));
        let root = subject("prod", arc_limit.clone());
        assert_eq!(*root.resolve::<SampleLabel>(), SampleLabel("prod".into()));
        assert!(Arc::ptr_eq(&root.resolve::<SampleLimit>(), &arc_limit));
        assert!(root.try_resolve::<MissingDep>().is_none());

        let scoped = root.override_with(SampleLabel("fake".into()));
        assert_eq!(*scoped.resolve::<SampleLabel>(), SampleLabel("fake".into()));
        assert_eq!(*scoped.resolve::<SampleLimit>(), SampleLimit(50));
        assert_eq!(*root.resolve::<SampleLabel>(), SampleLabel("prod".into()));
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(32))]

        #[test]
        fn child_override_chains_isolate_ancestors_and_preserve_arc_bindings(
            root_label in "[a-z0-9_-]{1,16}",
            root_limit in any::<u64>(),
            overrides in collection::vec(any::<u64>(), 1..16),
        ) {
            let shared = Arc::new(SampleLimit(root_limit));
            let root = subject(&root_label, shared.clone());
            prop_assert!(Arc::ptr_eq(&root.resolve::<SampleLimit>(), &shared));
            let mut chain: Vec<(Injector, u64)> = vec![(root.clone(), root_limit)];
            for next_limit in overrides {
                let parent = &chain.last().unwrap().0;
                let child = parent.override_with(SampleLimit(next_limit));
                prop_assert_eq!(*child.resolve::<SampleLimit>(), SampleLimit(next_limit));
                prop_assert_eq!(&child.resolve::<SampleLabel>().0, &root_label);
                prop_assert!(child.try_resolve::<MissingDep>().is_none());
                chain.push((child, next_limit));
            }
            for (scope, expected_limit) in chain {
                prop_assert_eq!(*scope.resolve::<SampleLimit>(), SampleLimit(expected_limit));
                prop_assert_eq!(&scope.resolve::<SampleLabel>().0, &root_label);
            }
        }
    }
}
