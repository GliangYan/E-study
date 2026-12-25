//! Logging and metrics setup: structured logs, a Prometheus registry and
//! process metrics. Initialized once per process.

use std::{
    io::{IsTerminal, Write},
    sync::{Once, OnceLock},
    time::Duration,
};

use metrics_exporter_prometheus::{PrometheusBuilder, PrometheusHandle};
use tracing_subscriber::EnvFilter;

use crate::{
    config::{Config, LogFormat},
    error::AppError,
};

static METRICS_INIT: Once = Once::new();
static METRICS_HANDLE: OnceLock<PrometheusHandle> = OnceLock::new();
static METRICS_INIT_ERROR: OnceLock<String> = OnceLock::new();
static PROCESS_COLLECTOR: OnceLock<metrics_process::Collector> = OnceLock::new();

pub struct Observability {
    pub metrics: PrometheusHandle,
}

pub fn init(config: &Config) -> Result<Observability, AppError> {
    init_tracing(config);
    init_metrics().map(|metrics| Observability { metrics })
}

fn init_tracing(config: &Config) {
    // `RUST_LOG` wins over the configured level, as it does in most Rust services.
    let directives = match std::env::var("RUST_LOG") {
        Ok(value) if !value.trim().is_empty() => value,
        _ => config.log.level.clone(),
    };
    let filter = match EnvFilter::try_new(&directives) {
        Ok(filter) => filter,
        Err(error) => {
            // The configured level is validated at startup, so this can only be
            // a bad `RUST_LOG`: say so and fall back instead of logging nothing.
            let _ = writeln!(
                std::io::stderr(),
                "ignoring invalid RUST_LOG `{directives}` ({error})"
            );
            EnvFilter::try_new(&config.log.level).unwrap_or_else(|_| EnvFilter::new("info"))
        }
    };

    let builder = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_target(false)
        .with_ansi(std::io::stdout().is_terminal())
        .with_writer(std::io::stdout);

    // Calling this twice in one process (tests) keeps the first subscriber.
    let _ = match config.log.format {
        LogFormat::Json => builder
            .json()
            .flatten_event(true)
            .with_current_span(false)
            .with_span_list(false)
            .try_init(),
        LogFormat::Console => builder.compact().try_init(),
    };
}

fn init_metrics() -> Result<PrometheusHandle, AppError> {
    METRICS_INIT.call_once(|| {
        let recorder = PrometheusBuilder::new().build_recorder();
        let handle = recorder.handle();
        if let Err(error) = metrics::set_global_recorder(recorder) {
            let _ = METRICS_INIT_ERROR.set(format!("{error:?}"));
            return;
        }
        describe_metrics();
        let _ = METRICS_HANDLE.set(handle);
        PROCESS_COLLECTOR
            .get_or_init(metrics_process::Collector::default)
            .describe();
    });

    METRICS_HANDLE.get().cloned().ok_or_else(|| {
        let reason = METRICS_INIT_ERROR
            .get()
            .map(String::as_str)
            .unwrap_or("metrics recorder was not initialized");
        AppError::bug(format!("cannot install metrics recorder: {reason}"))
    })
}

fn describe_metrics() {
    metrics::describe_counter!(
        "http_requests_total",
        "Number of HTTP requests handled, by method, route pattern and status code"
    );
    metrics::describe_histogram!(
        "http_request_duration_seconds",
        "Time spent handling an HTTP request, up to the response headers"
    );
}

/// Process metrics (CPU, memory, open files) are sampled, not pushed: refresh
/// them until the task that runs this is dropped.
pub async fn collect_process_metrics_forever(every: Duration) {
    let mut ticker = tokio::time::interval(every);
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        // The first tick completes immediately, so the first sample is not late.
        ticker.tick().await;
        sample_process_metrics();
    }
}

/// Take one sample of the process metrics. Does nothing before `init`.
pub fn sample_process_metrics() {
    if let Some(collector) = PROCESS_COLLECTOR.get() {
        collector.collect();
    }
}
