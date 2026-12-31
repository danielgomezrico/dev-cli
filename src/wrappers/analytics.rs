use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::Arc;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AnalyticsEvent {
    FreeDiskSpaceCompleted {
        items_deleted: usize,
        bytes_freed: u64,
    },
    AgentPlanCreated {
        candidates: usize,
    },
    AgentCleanCompleted {
        items_deleted: usize,
        bytes_freed: u64,
    },
    ConfigUpdated {
        key: String,
    },
    InstallUpdated {
        agents: usize,
    },
}

pub trait AnalyticsService: Send + Sync {
    fn record(&self, event: &AnalyticsEvent);
}

pub struct LoggerAnalyticsService;

impl LoggerAnalyticsService {
    pub fn new() -> Self {
        Self
    }
}

impl Default for LoggerAnalyticsService {
    fn default() -> Self {
        Self::new()
    }
}

impl AnalyticsService for LoggerAnalyticsService {
    fn record(&self, event: &AnalyticsEvent) {
        crate::logger::d(|| format!("analytics: {event:?}"));
    }
}

#[derive(Clone, Default)]
pub struct Analytics {
    services: Vec<Arc<dyn AnalyticsService>>,
}

impl Analytics {
    pub fn new(services: Vec<Arc<dyn AnalyticsService>>) -> Self {
        Self { services }
    }

    pub fn emit(&self, event: AnalyticsEvent) {
        for svc in &self.services {
            let _ = catch_unwind(AssertUnwindSafe(|| svc.record(&event)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wrappers::test_support::prop::*;
    use std::sync::Mutex;

    struct FakeAnalytics {
        events: Mutex<Vec<AnalyticsEvent>>,
    }

    impl FakeAnalytics {
        fn new() -> Self {
            Self {
                events: Mutex::new(Vec::new()),
            }
        }
    }

    impl AnalyticsService for FakeAnalytics {
        fn record(&self, event: &AnalyticsEvent) {
            self.events.lock().unwrap().push(event.clone());
        }
    }

    struct ThrowingAnalytics;

    impl AnalyticsService for ThrowingAnalytics {
        fn record(&self, _event: &AnalyticsEvent) {
            panic!("analytics backend failure");
        }
    }

    fn subject(services: Vec<Arc<dyn AnalyticsService>>) -> Analytics {
        Analytics::new(services)
    }

    fn arb_analytics_event() -> impl Strategy<Value = AnalyticsEvent> {
        prop_oneof![
            (0usize..10_000, any::<u64>()).prop_map(|(items_deleted, bytes_freed)| {
                AnalyticsEvent::FreeDiskSpaceCompleted {
                    items_deleted,
                    bytes_freed,
                }
            }),
            (0usize..10_000).prop_map(|candidates| AnalyticsEvent::AgentPlanCreated { candidates }),
            (0usize..10_000, any::<u64>()).prop_map(|(items_deleted, bytes_freed)| {
                AnalyticsEvent::AgentCleanCompleted {
                    items_deleted,
                    bytes_freed,
                }
            }),
            "[a-z]{2,8}\\.[a-z_]{2,12}".prop_map(|key| AnalyticsEvent::ConfigUpdated { key }),
            (0usize..16).prop_map(|agents| AnalyticsEvent::InstallUpdated { agents }),
        ]
    }

    #[test]
    fn two_fake_services_receive_typed_event() {
        let a = Arc::new(FakeAnalytics::new());
        let b = Arc::new(FakeAnalytics::new());
        let analytics = subject(vec![a.clone(), b.clone()]);
        let ev = AnalyticsEvent::AgentPlanCreated { candidates: 7 };
        analytics.emit(ev.clone());
        assert_eq!(*a.events.lock().unwrap(), vec![ev.clone()]);
        assert_eq!(*b.events.lock().unwrap(), vec![ev]);
    }

    #[test]
    fn throwing_service_stops_nothing() {
        let healthy = Arc::new(FakeAnalytics::new());
        let analytics = subject(vec![Arc::new(ThrowingAnalytics), healthy.clone()]);
        let ev = AnalyticsEvent::FreeDiskSpaceCompleted {
            items_deleted: 2,
            bytes_freed: 1024,
        };
        analytics.emit(ev.clone());
        assert_eq!(*healthy.events.lock().unwrap(), vec![ev]);
    }

    #[test]
    fn none_attached_is_valid() {
        let analytics = subject(Vec::new());
        analytics.emit(AnalyticsEvent::InstallUpdated { agents: 1 });
        assert_eq!(analytics.services.len(), 0);
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(16))]

        #[test]
        fn fan_out_delivers_exact_event_sequence_to_every_healthy_service_across_panics(
            topology in collection::vec(any::<bool>(), 0..6),
            events in collection::vec(arb_analytics_event(), 0..8),
        ) {
            let mut healthy_sinks: Vec<Arc<FakeAnalytics>> = Vec::new();
            let mut services: Vec<Arc<dyn AnalyticsService>> = Vec::with_capacity(topology.len());
            for is_healthy in topology {
                if is_healthy {
                    let sink = Arc::new(FakeAnalytics::new());
                    healthy_sinks.push(sink.clone());
                    services.push(sink);
                } else {
                    services.push(Arc::new(ThrowingAnalytics));
                }
            }
            let analytics = subject(services);
            for ev in &events {
                analytics.emit(ev.clone());
            }
            for sink in healthy_sinks {
                prop_assert_eq!(&*sink.events.lock().unwrap(), &events);
            }
        }
    }
}
