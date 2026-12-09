//! Opt-in, test-only timings. Never records window content or credentials.
use std::time::Instant;

static ORIGIN: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();

pub(crate) struct Span(&'static str, Option<Instant>);

impl Span {
    pub(crate) fn new(phase: &'static str) -> Self {
        ORIGIN.get_or_init(Instant::now);
        Self(
            phase,
            std::env::var_os("MUSELINK_DESKTOP_PERF").map(|_| Instant::now()),
        )
    }
}

impl Drop for Span {
    fn drop(&mut self) {
        if let Some(start) = self.1 {
            eprintln!(
                "DESKTOP_PERF {}",
                serde_json::json!({
                    "phase": self.0, "elapsed_ms": start.elapsed().as_secs_f64() * 1000.0,
                    "started_ms": start.duration_since(*ORIGIN.get().unwrap()).as_secs_f64()*1000.0
                })
            );
        }
    }
}
