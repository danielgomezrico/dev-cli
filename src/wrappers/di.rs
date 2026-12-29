use std::any::type_name;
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
        self.inner.singleton(instance);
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

    #[derive(Debug, PartialEq, Eq)]
    struct SampleLabel(&'static str);

    #[derive(Debug, PartialEq, Eq)]
    struct SampleLimit(usize);

    fn subject() -> Injector {
        let inj = Injector::new();
        inj.register(SampleLabel("prod"));
        inj.register(SampleLimit(50));
        inj
    }

    #[test]
    fn each_registered_type_resolves_and_one_line_override_replaces_single_instance() {
        let root = subject();
        assert_eq!(*root.resolve::<SampleLabel>(), SampleLabel("prod"));
        assert_eq!(*root.resolve::<SampleLimit>(), SampleLimit(50));

        let scoped = root.override_with(SampleLabel("fake"));
        assert_eq!(*scoped.resolve::<SampleLabel>(), SampleLabel("fake"));
        assert_eq!(*scoped.resolve::<SampleLimit>(), SampleLimit(50));
        assert_eq!(*root.resolve::<SampleLabel>(), SampleLabel("prod"));
    }
}
