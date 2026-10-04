//! Load-stage profiling observer. Compiled only under `cfg(test)`.
//!
//! Exists to answer one question with evidence: inside a single `load()` invocation, how much wall
//! time goes to cache digest verification, to each ONNX session creation, to each tokenizer load,
//! and to teardown. It is an observer, not a shortcut: nothing here skips verification, promotes a
//! cached digest, or changes what production does.
//!
//! Stages are recorded as they complete, in order, against one shared clock, so the sum is a real
//! decomposition of the measured load rather than a subtraction across separate wall clocks.

use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Wall-clock origin shared by every stage in one process.
///
/// A `LazyLock` so the origin is fixed the first time anything is recorded, and every later stage
/// compares against that same instant.
static ORIGIN: std::sync::LazyLock<Instant> = std::sync::LazyLock::new(Instant::now);

/// Completed stages, in completion order.
static STAGES: Mutex<Vec<Stage>> = Mutex::new(Vec::new());

/// One completed stage.
#[derive(Debug, Clone)]
pub(crate) struct Stage {
    /// Coarse stage name, e.g. `verify_all` or `session:vision`.
    pub(crate) label: String,
    /// Time from the shared origin to this stage finishing.
    pub(crate) at: Duration,
    /// Wall time this stage itself took.
    pub(crate) took: Duration,
}

/// Times `body` as one stage and returns its value.
pub(crate) fn stage<T>(label: &str, body: impl FnOnce() -> T) -> T {
    let started = Instant::now();
    let out = body();
    let took = started.elapsed();
    let entry = Stage {
        label: label.to_string(),
        at: ORIGIN.elapsed(),
        took,
    };
    if let Ok(mut stages) = STAGES.lock() {
        stages.push(entry);
    }
    out
}

/// Same as [`stage`], for a fallible body. The stage is recorded whether it succeeded or not, so a
/// failure marker shows up in the timeline instead of vanishing.
pub(crate) fn try_stage<T, E>(label: &str, body: impl FnOnce() -> Result<T, E>) -> Result<T, E> {
    stage(label, body)
}

/// Shared origin, so callers can measure gaps the stages did not cover.
pub(crate) fn origin_elapsed() -> Duration {
    ORIGIN.elapsed()
}

/// A copy of every recorded stage.
pub(crate) fn snapshot() -> Vec<Stage> {
    STAGES.lock().map(|s| s.clone()).unwrap_or_default()
}

/// Drops every recorded stage. Only used to keep two samples in one process from blending.
pub(crate) fn reset() {
    if let Ok(mut stages) = STAGES.lock() {
        stages.clear();
    }
}

/// Prints a stage timeline plus a total, with nothing path-specific or content-specific in it.
pub(crate) fn report(indent: &str) {
    let stages = snapshot();
    let mut accounted = Duration::ZERO;
    for stage in &stages {
        println!(
            "{indent}[stage] {:<28} at={:>10.3}ms took={:>10.3}ms",
            stage.label,
            stage.at.as_secs_f64() * 1000.0,
            stage.took.as_secs_f64() * 1000.0
        );
        accounted += stage.took;
    }
    let total = origin_elapsed();
    println!(
        "{indent}[stage] {:<28} at={:>10.3}ms took={:>10.3}ms",
        "TOTAL_SINCE_ORIGIN",
        total.as_secs_f64() * 1000.0,
        total.as_secs_f64() * 1000.0
    );
    println!(
        "{indent}[stage] {:<28} at={:>10.3}ms took={:>10.3}ms",
        "SUM_OF_STAGES",
        total.as_secs_f64() * 1000.0,
        accounted.as_secs_f64() * 1000.0
    );
    println!(
        "{indent}[stage] {:<28} at={:>10.3}ms took={:>10.3}ms",
        "UNATTRIBUTED_SINCE_ORIGIN",
        total.as_secs_f64() * 1000.0,
        total.saturating_sub(accounted).as_secs_f64() * 1000.0
    );
}
