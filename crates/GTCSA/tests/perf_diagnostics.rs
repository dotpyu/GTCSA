//! Temporary test harness for `src/perf_diagnostics.rs`.
//!
//! `main.rs` is owned by the W0 integration step, so the module is not yet a
//! `mod` there. Including the file directly keeps the module's unit tests
//! (`ring`, `percentiles`, `bounded behavior`) running in CI until the
//! integration lands; afterwards this file can be dropped or kept as-is.
#[path = "../src/perf_diagnostics.rs"]
#[allow(dead_code)] // The host loop has not wired the module yet.
mod perf_diagnostics;
