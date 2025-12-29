use dashmap::DashMap;
use std::sync::atomic::{AtomicU64, Ordering};

const LATENCY_BUCKETS_MS: [u64; 5] = [50, 100, 250, 500, 1000];

pub struct MetricsRegistry {
    requests_total: AtomicU64,
    errors_total: AtomicU64,
    request_duration_ms_total: AtomicU64,
    request_duration_count: AtomicU64,
    active_sessions: AtomicU64,
    backend_requests: DashMap<String, AtomicU64>,
    latency_buckets: Vec<AtomicU64>,
    latency_overflow: AtomicU64,
}

impl Default for MetricsRegistry {
    fn default() -> Self {
        let latency_buckets = LATENCY_BUCKETS_MS
            .iter()
            .map(|_| AtomicU64::new(0))
            .collect();
        Self {
            requests_total: AtomicU64::new(0),
            errors_total: AtomicU64::new(0),
            request_duration_ms_total: AtomicU64::new(0),
            request_duration_count: AtomicU64::new(0),
            active_sessions: AtomicU64::new(0),
            backend_requests: DashMap::new(),
            latency_buckets,
            latency_overflow: AtomicU64::new(0),
        }
    }
}

impl MetricsRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn record_request(&self, duration_ms: u64, success: bool) {
        self.requests_total.fetch_add(1, Ordering::Relaxed);
        if !success {
            self.errors_total.fetch_add(1, Ordering::Relaxed);
        }
        self.request_duration_ms_total
            .fetch_add(duration_ms, Ordering::Relaxed);
        self.request_duration_count
            .fetch_add(1, Ordering::Relaxed);
        let mut bucketed = false;
        for (index, upper) in LATENCY_BUCKETS_MS.iter().enumerate() {
            if duration_ms <= *upper {
                self.latency_buckets[index].fetch_add(1, Ordering::Relaxed);
                bucketed = true;
                break;
            }
        }
        if !bucketed {
            self.latency_overflow.fetch_add(1, Ordering::Relaxed);
        }
    }

    pub fn increment_backend_requests(&self, backend: &str) {
        let entry = self
            .backend_requests
            .entry(backend.to_string())
            .or_insert_with(|| AtomicU64::new(0));
        entry.fetch_add(1, Ordering::Relaxed);
    }

    pub fn set_active_sessions(&self, count: u64) {
        self.active_sessions.store(count, Ordering::Relaxed);
    }

    pub fn reset(&self) {
        self.requests_total.store(0, Ordering::Relaxed);
        self.errors_total.store(0, Ordering::Relaxed);
        self.request_duration_ms_total.store(0, Ordering::Relaxed);
        self.request_duration_count.store(0, Ordering::Relaxed);
        self.active_sessions.store(0, Ordering::Relaxed);
        self.backend_requests.clear();
        for bucket in &self.latency_buckets {
            bucket.store(0, Ordering::Relaxed);
        }
        self.latency_overflow.store(0, Ordering::Relaxed);
    }

    pub fn render(&self) -> String {
        let total = self.requests_total.load(Ordering::Relaxed);
        let errors = self.errors_total.load(Ordering::Relaxed);
        let duration_total_ms = self.request_duration_ms_total.load(Ordering::Relaxed);
        let duration_count = self.request_duration_count.load(Ordering::Relaxed);
        let active = self.active_sessions.load(Ordering::Relaxed);

        let mut output = String::new();
        output.push_str("# TYPE mcp_requests_total counter\n");
        output.push_str(&format!("mcp_requests_total {}\n", total));
        output.push_str("# TYPE mcp_request_errors_total counter\n");
        output.push_str(&format!("mcp_request_errors_total {}\n", errors));
        output.push_str("# TYPE mcp_request_duration_seconds summary\n");
        output.push_str(&format!(
            "mcp_request_duration_seconds_sum {}\n",
            (duration_total_ms as f64) / 1000.0
        ));
        output.push_str(&format!(
            "mcp_request_duration_seconds_count {}\n",
            duration_count
        ));
        output.push_str("# TYPE mcp_request_duration_seconds_bucket counter\n");
        let mut cumulative = 0;
        for (index, upper) in LATENCY_BUCKETS_MS.iter().enumerate() {
            let count = self.latency_buckets[index].load(Ordering::Relaxed);
            cumulative += count;
            output.push_str(&format!(
                "mcp_request_duration_seconds_bucket{{le=\"{}\"}} {}\n",
                (*upper as f64) / 1000.0,
                cumulative
            ));
        }
        let overflow = self.latency_overflow.load(Ordering::Relaxed);
        cumulative += overflow;
        output.push_str(&format!(
            "mcp_request_duration_seconds_bucket{{le=\"+Inf\"}} {}\n",
            cumulative
        ));
        output.push_str("# TYPE mcp_active_sessions gauge\n");
        output.push_str(&format!("mcp_active_sessions {}\n", active));
        output.push_str("# TYPE mcp_backend_requests_total counter\n");
        for entry in self.backend_requests.iter() {
            let count = entry.value().load(Ordering::Relaxed);
            output.push_str(&format!(
                "mcp_backend_requests_total{{backend=\"{}\"}} {}\n",
                entry.key(),
                count
            ));
        }

        output
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // ===================
    // Constructor Tests
    // ===================

    #[test]
    fn test_new_creates_empty_registry() {
        let metrics = MetricsRegistry::new();
        let output = metrics.render();
        assert!(output.contains("mcp_requests_total 0"));
        assert!(output.contains("mcp_request_errors_total 0"));
    }

    #[test]
    fn test_default_creates_empty_registry() {
        let metrics = MetricsRegistry::default();
        let output = metrics.render();
        assert!(output.contains("mcp_requests_total 0"));
    }

    // ===================
    // Record Request Tests
    // ===================

    #[test]
    fn test_record_request_updates_counters_and_buckets() {
        let metrics = MetricsRegistry::new();
        metrics.record_request(25, true);
        metrics.record_request(1500, false);

        let output = metrics.render();
        assert!(output.contains("mcp_requests_total 2"));
        assert!(output.contains("mcp_request_errors_total 1"));
        assert!(output.contains("mcp_request_duration_seconds_count 2"));
        assert!(output.contains("mcp_request_duration_seconds_bucket{le=\"0.05\"} 1"));
        assert!(output.contains("mcp_request_duration_seconds_bucket{le=\"+Inf\"} 2"));
    }

    #[test]
    fn test_record_request_success() {
        let metrics = MetricsRegistry::new();
        metrics.record_request(10, true);

        let output = metrics.render();
        assert!(output.contains("mcp_requests_total 1"));
        assert!(output.contains("mcp_request_errors_total 0"));
    }

    #[test]
    fn test_record_request_failure() {
        let metrics = MetricsRegistry::new();
        metrics.record_request(10, false);

        let output = metrics.render();
        assert!(output.contains("mcp_requests_total 1"));
        assert!(output.contains("mcp_request_errors_total 1"));
    }

    #[test]
    fn test_record_request_updates_duration() {
        let metrics = MetricsRegistry::new();
        metrics.record_request(100, true);
        metrics.record_request(200, true);

        let output = metrics.render();
        // Total should be 300ms = 0.3s
        assert!(output.contains("mcp_request_duration_seconds_sum 0.3"));
        assert!(output.contains("mcp_request_duration_seconds_count 2"));
    }

    // ===================
    // Latency Bucket Tests
    // ===================

    #[test]
    fn test_latency_bucket_50ms() {
        let metrics = MetricsRegistry::new();
        metrics.record_request(50, true);

        let output = metrics.render();
        assert!(output.contains("mcp_request_duration_seconds_bucket{le=\"0.05\"} 1"));
    }

    #[test]
    fn test_latency_bucket_100ms() {
        let metrics = MetricsRegistry::new();
        metrics.record_request(100, true);

        let output = metrics.render();
        assert!(output.contains("mcp_request_duration_seconds_bucket{le=\"0.1\"} 1"));
    }

    #[test]
    fn test_latency_bucket_250ms() {
        let metrics = MetricsRegistry::new();
        metrics.record_request(250, true);

        let output = metrics.render();
        assert!(output.contains("mcp_request_duration_seconds_bucket{le=\"0.25\"} 1"));
    }

    #[test]
    fn test_latency_bucket_500ms() {
        let metrics = MetricsRegistry::new();
        metrics.record_request(500, true);

        let output = metrics.render();
        assert!(output.contains("mcp_request_duration_seconds_bucket{le=\"0.5\"} 1"));
    }

    #[test]
    fn test_latency_bucket_1000ms() {
        let metrics = MetricsRegistry::new();
        metrics.record_request(1000, true);

        let output = metrics.render();
        assert!(output.contains("mcp_request_duration_seconds_bucket{le=\"1\"} 1"));
    }

    #[test]
    fn test_latency_bucket_overflow() {
        let metrics = MetricsRegistry::new();
        metrics.record_request(2000, true);

        let output = metrics.render();
        // Should be in +Inf bucket only
        assert!(output.contains("mcp_request_duration_seconds_bucket{le=\"+Inf\"} 1"));
        assert!(output.contains("mcp_request_duration_seconds_bucket{le=\"1\"} 0"));
    }

    #[test]
    fn test_latency_buckets_cumulative() {
        let metrics = MetricsRegistry::new();
        // Add one request to each bucket
        metrics.record_request(25, true);   // <= 50ms
        metrics.record_request(75, true);   // <= 100ms
        metrics.record_request(200, true);  // <= 250ms
        metrics.record_request(400, true);  // <= 500ms
        metrics.record_request(800, true);  // <= 1000ms
        metrics.record_request(2000, true); // overflow

        let output = metrics.render();
        // Buckets should be cumulative
        assert!(output.contains("mcp_request_duration_seconds_bucket{le=\"0.05\"} 1"));
        assert!(output.contains("mcp_request_duration_seconds_bucket{le=\"0.1\"} 2"));
        assert!(output.contains("mcp_request_duration_seconds_bucket{le=\"0.25\"} 3"));
        assert!(output.contains("mcp_request_duration_seconds_bucket{le=\"0.5\"} 4"));
        assert!(output.contains("mcp_request_duration_seconds_bucket{le=\"1\"} 5"));
        assert!(output.contains("mcp_request_duration_seconds_bucket{le=\"+Inf\"} 6"));
    }

    // ===================
    // Backend Requests Tests
    // ===================

    #[test]
    fn test_increment_backend_requests() {
        let metrics = MetricsRegistry::new();
        metrics.increment_backend_requests("backend1");

        let output = metrics.render();
        assert!(output.contains("mcp_backend_requests_total{backend=\"backend1\"} 1"));
    }

    #[test]
    fn test_increment_backend_requests_multiple() {
        let metrics = MetricsRegistry::new();
        metrics.increment_backend_requests("backend1");
        metrics.increment_backend_requests("backend1");
        metrics.increment_backend_requests("backend1");

        let output = metrics.render();
        assert!(output.contains("mcp_backend_requests_total{backend=\"backend1\"} 3"));
    }

    #[test]
    fn test_increment_backend_requests_multiple_backends() {
        let metrics = MetricsRegistry::new();
        metrics.increment_backend_requests("backend1");
        metrics.increment_backend_requests("backend2");

        let output = metrics.render();
        assert!(output.contains("mcp_backend_requests_total{backend=\"backend1\"} 1"));
        assert!(output.contains("mcp_backend_requests_total{backend=\"backend2\"} 1"));
    }

    // ===================
    // Active Sessions Tests
    // ===================

    #[test]
    fn test_set_active_sessions() {
        let metrics = MetricsRegistry::new();
        metrics.set_active_sessions(5);

        let output = metrics.render();
        assert!(output.contains("mcp_active_sessions 5"));
    }

    #[test]
    fn test_set_active_sessions_updates() {
        let metrics = MetricsRegistry::new();
        metrics.set_active_sessions(10);
        metrics.set_active_sessions(3);

        let output = metrics.render();
        assert!(output.contains("mcp_active_sessions 3"));
    }

    // ===================
    // Reset Tests
    // ===================

    #[test]
    fn test_reset_clears_metrics() {
        let metrics = MetricsRegistry::new();
        metrics.record_request(10, false);
        metrics.increment_backend_requests("b1");
        metrics.set_active_sessions(3);
        metrics.reset();

        let output = metrics.render();
        assert!(output.contains("mcp_requests_total 0"));
        assert!(output.contains("mcp_request_errors_total 0"));
        assert!(output.contains("mcp_active_sessions 0"));
        assert!(!output.contains("backend=\"b1\""));
    }

    #[test]
    fn test_reset_clears_latency_buckets() {
        let metrics = MetricsRegistry::new();
        metrics.record_request(25, true);
        metrics.record_request(2000, true);
        metrics.reset();

        let output = metrics.render();
        assert!(output.contains("mcp_request_duration_seconds_bucket{le=\"0.05\"} 0"));
        assert!(output.contains("mcp_request_duration_seconds_bucket{le=\"+Inf\"} 0"));
    }

    // ===================
    // Render Format Tests
    // ===================

    #[test]
    fn test_render_prometheus_format() {
        let metrics = MetricsRegistry::new();

        let output = metrics.render();

        // Check TYPE comments
        assert!(output.contains("# TYPE mcp_requests_total counter"));
        assert!(output.contains("# TYPE mcp_request_errors_total counter"));
        assert!(output.contains("# TYPE mcp_request_duration_seconds summary"));
        assert!(output.contains("# TYPE mcp_active_sessions gauge"));
        assert!(output.contains("# TYPE mcp_backend_requests_total counter"));
    }

    // ===================
    // Concurrent Access Tests
    // ===================

    #[test]
    fn test_concurrent_record_requests() {
        use std::sync::Arc;
        use std::thread;

        let metrics = Arc::new(MetricsRegistry::new());
        let mut handles = vec![];

        for _ in 0..10 {
            let m = metrics.clone();
            handles.push(thread::spawn(move || {
                for _ in 0..100 {
                    m.record_request(10, true);
                }
            }));
        }

        for h in handles {
            h.join().unwrap();
        }

        let output = metrics.render();
        assert!(output.contains("mcp_requests_total 1000"));
    }

    #[test]
    fn test_concurrent_backend_increments() {
        use std::sync::Arc;
        use std::thread;

        let metrics = Arc::new(MetricsRegistry::new());
        let mut handles = vec![];

        for i in 0..5 {
            let m = metrics.clone();
            handles.push(thread::spawn(move || {
                for _ in 0..100 {
                    m.increment_backend_requests(&format!("backend-{}", i));
                }
            }));
        }

        for h in handles {
            h.join().unwrap();
        }

        let output = metrics.render();
        // Each backend should have 100 requests
        for i in 0..5 {
            assert!(output.contains(&format!("mcp_backend_requests_total{{backend=\"backend-{}\"}} 100", i)));
        }
    }
}
