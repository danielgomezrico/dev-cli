use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::Arc;
use std::time::Instant;

pub trait MonitoringService: Send + Sync {
    fn report_error(&self, scope: &str, message: &str);
    fn record_operation(&self, operation: &str, duration_ms: u64);
}

pub struct LoggerMonitoringService;

impl LoggerMonitoringService {
    pub fn new() -> Self {
        Self
    }
}

impl Default for LoggerMonitoringService {
    fn default() -> Self {
        Self::new()
    }
}

impl MonitoringService for LoggerMonitoringService {
    fn report_error(&self, scope: &str, message: &str) {
        crate::logger::w(format!("{scope}: {message}"));
    }

    fn record_operation(&self, operation: &str, duration_ms: u64) {
        crate::logger::d(|| format!("monitoring: {operation} took {duration_ms}ms"));
    }
}

#[derive(Clone, Default)]
pub struct Monitoring {
    services: Vec<Arc<dyn MonitoringService>>,
}

impl Monitoring {
    pub fn new(services: Vec<Arc<dyn MonitoringService>>) -> Self {
        Self { services }
    }

    pub fn report_error(&self, scope: &str, message: &str) {
        for svc in &self.services {
            let _ = catch_unwind(AssertUnwindSafe(|| svc.report_error(scope, message)));
        }
    }

    pub fn record_operation(&self, operation: &str, duration_ms: u64) {
        for svc in &self.services {
            let _ = catch_unwind(AssertUnwindSafe(|| {
                svc.record_operation(operation, duration_ms)
            }));
        }
    }

    pub fn measure<R>(&self, operation: &str, f: impl FnOnce() -> R) -> R {
        let started = Instant::now();
        let out = f();
        self.record_operation(operation, started.elapsed().as_millis() as u64);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    struct FakeMonitoring {
        errors: Mutex<Vec<(String, String)>>,
        timings: Mutex<Vec<(String, u64)>>,
    }

    impl FakeMonitoring {
        fn new() -> Self {
            Self {
                errors: Mutex::new(Vec::new()),
                timings: Mutex::new(Vec::new()),
            }
        }
    }

    impl MonitoringService for FakeMonitoring {
        fn report_error(&self, scope: &str, message: &str) {
            self.errors
                .lock()
                .unwrap()
                .push((scope.to_string(), message.to_string()));
        }

        fn record_operation(&self, operation: &str, duration_ms: u64) {
            self.timings
                .lock()
                .unwrap()
                .push((operation.to_string(), duration_ms));
        }
    }

    struct ThrowingMonitoring;

    impl MonitoringService for ThrowingMonitoring {
        fn report_error(&self, _scope: &str, _message: &str) {
            panic!("monitoring backend crashed");
        }

        fn record_operation(&self, _operation: &str, _duration_ms: u64) {
            panic!("monitoring metric crashed");
        }
    }

    fn subject(services: Vec<Arc<dyn MonitoringService>>) -> Monitoring {
        Monitoring::new(services)
    }

    #[test]
    fn two_fake_services_receive_errors_and_measurements() {
        let a = Arc::new(FakeMonitoring::new());
        let b = Arc::new(FakeMonitoring::new());
        let mon = subject(vec![a.clone(), b.clone()]);
        mon.report_error("purge", "lock busy");
        let val = mon.measure("scan", || 99);
        assert_eq!(val, 99);
        assert_eq!(a.errors.lock().unwrap().len(), 1);
        assert_eq!(b.errors.lock().unwrap().len(), 1);
        assert_eq!(a.timings.lock().unwrap()[0].0, "scan");
        assert_eq!(b.timings.lock().unwrap()[0].0, "scan");
    }

    #[test]
    fn throwing_service_stops_nothing() {
        let healthy = Arc::new(FakeMonitoring::new());
        let mon = subject(vec![Arc::new(ThrowingMonitoring), healthy.clone()]);
        mon.report_error("trash", "journal corrupt");
        mon.record_operation("clean", 12);
        assert_eq!(healthy.errors.lock().unwrap().len(), 1);
        assert_eq!(
            healthy.timings.lock().unwrap()[0],
            ("clean".to_string(), 12)
        );
    }

    #[test]
    fn none_attached_is_valid() {
        let mon = subject(Vec::new());
        mon.report_error("none", "ignored");
        assert_eq!(mon.measure("noop", || 7), 7);
    }
}
