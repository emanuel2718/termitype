//! Reporting for scripts/bench.sh. Keep the raw measurements in the log and
//! call attention to changes large enough to investigate on a shared runner.
use std::fmt::Write;

pub struct Row {
    pub name: String,
    pub unit: &'static str,
    pub values: Vec<f64>,
}

// Minimum relative and absolute increases, in the row's own units. Ignore
// extreme samples, the sender's scheduling delay and control runs.
fn threshold(name: &str) -> Option<(f64, f64)> {
    match name {
        "binary size" => Some((0.02, 0.0)),
        n if n.ends_with(": memory footprint") => Some((0.10, 128.0)),
        n if n.ends_with(": cpu") => Some((0.20, 250.0)),
        "startup, fresh home p50"
        | "startup, reused home p50"
        | "startup, cpu"
        | "shutdown, ctrl-c to exit p50"
        | "1000 keys at once, median"
        | "palette paste, 1000 characters and close, median" => Some((0.20, 0.5)),
        n if n.starts_with("key to repaint p50, ")
            || n.starts_with("first 20 keys, p50, ")
            || n.starts_with("cpu per key, ") =>
        {
            Some((0.20, 5.0))
        }
        n if n.starts_with("bytes per key mean, ") => Some((0.20, 4.0)),
        n if n.contains("keys without cursor motion") => Some((0.0, 1.0)),
        _ => None,
    }
}

pub struct Report {
    pub table: String,
    pub summary: String,
    pub warnings: Vec<String>,
}

// Keep the log in the driver's native units, but make the headline rows
// comparable to a process monitor. 10,000 microseconds per second is 1% CPU.
fn display(unit: &str, value: f64) -> String {
    match unit {
        "us/s" => format!("{:.4}%", value / 10_000.0),
        "KiB" => format!("{:.2} MiB", value / 1024.0),
        "" => format!("{value:.0}"),
        _ => format!("{value:.1} {unit}"),
    }
}

pub fn compare(rows: &[Row]) -> Report {
    let mut table = format!(
        "{:<55}{:>7}{:>12}{:>12}{:>11}\n",
        "Metric", "Unit", "Base", "Current", "Change"
    );
    let mut highlights =
        String::from("| Metric | Base | Current | Change |\n|---|---:|---:|---:|\n");
    let mut warnings = Vec::new();
    for row in rows {
        let name = row.name.as_str();
        let unit = row.unit;
        if !cfg!(target_os = "macos")
            && (name.ends_with(": instructions") || name.ends_with(": system calls"))
        {
            continue;
        }
        let &[base, current] = row.values.as_slice() else {
            panic!("expected two measurements for {name}");
        };
        let diff = current - base;
        let change = if !diff.is_finite() {
            "n/a".into()
        } else if diff == 0.0 {
            "0.0%".into()
        } else if base == 0.0 {
            format!("+{}", display(unit, current))
        } else {
            format!("{:+.1}%", diff * 100.0 / base)
        };
        let flag = threshold(name)
            .is_some_and(|(ratio, minimum)| diff > 0.0 && diff >= minimum && diff >= ratio * base);
        if flag {
            warnings.push(format!("{name} ({change})"));
        }
        let mark = if flag { " !" } else { "" };
        writeln!(
            table,
            "{name:<55}{unit:>7}{base:>12.1}{current:>12.1}{change:>11}{mark}"
        )
        .unwrap();
        if flag
            || matches!(
                name,
                "binary size"
                    | "startup, fresh home p50"
                    | "startup, reused home p50"
                    | "idle: cpu"
                    | "idle: memory footprint"
                    | "typing 120 wpm: cpu"
                    | "typing 120 wpm: memory footprint"
                    | "key to repaint p50, 80x24, 30s test"
                    | "key to repaint p50, 250x80, 30s test"
                    | "first 20 keys, p50, 250x80"
                    | "1000 keys at once, median"
                    | "palette paste, 1000 characters and close, median"
            )
        {
            writeln!(
                highlights,
                "| {name} | {} | {} | {change}{mark} |",
                display(unit, base),
                display(unit, current)
            )
            .unwrap();
        }
    }

    let headline = match warnings.len() {
        0 => "No increases crossed the review thresholds.".to_string(),
        1 => "**One possible regression** marked with `!`. Recheck locally.".to_string(),
        n => format!("**{n} possible regressions** marked with `!`. Recheck locally."),
    };
    let summary = format!(
        "{headline}\n\n{highlights}\nChange is relative to the base. Lower costs are better. \
         CPU is a percentage of one core. Timing varies on shared runners.\n\n\
         <details><summary>All measurements</summary>\n\n\
         ```text\n{table}```\n\n</details>\n"
    );
    Report {
        table,
        summary,
        warnings,
    }
}
