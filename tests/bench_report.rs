#[path = "../benches/tty/report.rs"]
mod report;

use report::{Row, compare};

fn row(name: &str, unit: &'static str, base: f64, current: f64) -> Row {
    Row {
        name: name.into(),
        unit,
        values: vec![base, current],
    }
}

#[test]
fn change_is_relative_to_the_base_and_the_summary_uses_one_core() {
    let report = compare(&[
        row("binary size", "KiB", 4096.0, 3072.0),
        row("typing 120 wpm: cpu", "us/s", 1000.0, 1250.0),
    ]);
    assert!(report.table.contains("-25.0%"));
    assert!(report.summary.contains("4.00 MiB | 3.00 MiB | -25.0%"));
    assert!(report.summary.contains("0.1000% | 0.1250% | +25.0% !"));
    assert_eq!(report.warnings, ["typing 120 wpm: cpu (+25.0%)"]);
}

#[test]
fn small_deltas_and_tail_latency_stay_in_the_log() {
    let report = compare(&[
        row("binary size", "KiB", 3000.0, 3030.0),
        row("idle: memory footprint", "KiB", 512.0, 620.0),
        row("idle: memory footprint", "KiB", 4096.0, 4300.0),
        row("startup, fresh home p50", "ms", 1.0, 1.3),
        row("startup, reused home p95", "ms", 2.0, 15.0),
    ]);
    assert!(report.warnings.is_empty());
    assert!(report.summary.contains("No increases crossed"));
    assert!(report.table.contains("+650.0%"));
}

#[test]
fn increases_that_reach_both_thresholds_appear_in_the_summary() {
    let report = compare(&[
        row("binary size", "KiB", 3000.0, 3060.0),
        row("idle: memory footprint", "KiB", 1280.0, 1408.0),
        row("startup, reused home p50", "ms", 2.5, 3.0),
        row("cpu per key, 80x24, 30s test", "us", 25.0, 30.0),
        row("bytes per key mean, 80x24, 30s test", "B", 20.0, 24.0),
    ]);
    assert_eq!(report.warnings.len(), 5);
    assert!(report.summary.contains("5 possible regressions"));
    assert!(report.summary.contains("| cpu per key, 80x24, 30s test |"));
}

#[test]
fn a_zero_baseline_shows_absolute_changes_and_catches_lost_responses() {
    let report = compare(&[
        row("idle: cpu", "us/s", 0.0, 0.0),
        row("typing 60 wpm: keys without cursor motion", "", 0.0, 1.0),
        row(
            "key to cursor motion p99, 80x24, 30s test",
            "us",
            42.0,
            f64::NAN,
        ),
    ]);
    assert_eq!(
        report.warnings,
        ["typing 60 wpm: keys without cursor motion (+1)"]
    );
    assert!(report.summary.contains("0 | 1 | +1 !"));
    assert!(report.table.contains("n/a"));
    assert!(!report.summary.contains("inf%"));
}
