//! The colored table of `codeblue check`.

use std::fmt::Write;

use super::{
    Snapshot,
    format::{duration, value},
};
use crate::checks::{Level, Reading, Unit};

const BAR_WIDTH: usize = 20;

pub fn table(snapshot: &Snapshot, color: bool) -> String {
    let mut text = format!("codeblue · {}", snapshot.name);
    if let Some(seconds) = snapshot.uptime_seconds {
        let _ = write!(text, " · up {}", duration(seconds));
    }
    text.push_str("\n\n");
    let widest = snapshot.checks.iter().map(|check| check.label.chars().count()).max();
    for check in &snapshot.checks {
        line(&mut text, check, widest.unwrap_or(0), color);
    }
    let _ = writeln!(text, "\n{}", paint(summary(&snapshot.checks), snapshot.level, color));
    text
}

fn line(text: &mut String, check: &Reading, label_width: usize, color: bool) {
    let shown = check.value.map_or("?".into(), |number| value(number, check.unit));
    let _ = writeln!(
        text,
        "  {:<label_width$}  {}  {shown:>8}  {}  {}",
        check.label,
        paint(bar(check), check.level, color),
        paint(format!("{:<8}", word(check.level)), check.level, color),
        check.detail,
    );
}

/// The bar is full at 100% (or at the critical limit for other units).
fn bar(check: &Reading) -> String {
    let full = if check.unit == Unit::Percent { 100.0 } else { check.critical };
    let part = (check.value.unwrap_or(0.0) / full).clamp(0.0, 1.0);
    let filled = (part * BAR_WIDTH as f64).round() as usize;
    "█".repeat(filled) + &"░".repeat(BAR_WIDTH - filled)
}

/// Always shown next to the color, for people who cannot tell colors apart.
fn word(level: Level) -> &'static str {
    match level {
        Level::Ok => "ok",
        Level::Unknown => "unknown",
        Level::Warning => "WARNING",
        Level::Critical => "CRITICAL",
    }
}

fn summary(checks: &[Reading]) -> String {
    let parts: Vec<String> = [Level::Critical, Level::Warning, Level::Unknown]
        .into_iter()
        .filter_map(|level| {
            let count = checks.iter().filter(|check| check.level == level).count();
            (count > 0).then(|| format!("{count} {}", word(level).to_lowercase()))
        })
        .collect();
    if parts.is_empty() { "Everything is fine.".into() } else { parts.join(", ") }
}

fn paint(text: String, level: Level, color: bool) -> String {
    let code = match level {
        Level::Ok => 32,
        Level::Unknown => 35,
        Level::Warning => 33,
        Level::Critical => 31,
    };
    if color { format!("\x1b[{code}m{text}\x1b[0m") } else { text }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(label: &str, level: Level, value: Option<f64>) -> Reading {
        Reading {
            id: label.to_lowercase(),
            label: label.into(),
            level,
            value,
            unit: Unit::Percent,
            warning: 75.0,
            critical: 90.0,
            detail: "detail".into(),
        }
    }

    #[test]
    fn draws_the_table() {
        let snapshot = Snapshot {
            name: "web".into(),
            level: Level::Critical,
            uptime_seconds: Some(3700),
            checks: vec![
                check("CPU", Level::Critical, Some(95.0)),
                check("Disk /", Level::Ok, Some(50.0)),
                check("Swap", Level::Unknown, None),
            ],
        };
        let plain = table(&snapshot, false);
        assert_eq!(
            plain,
            "codeblue · web · up 1h 1m\n\n\
             \x20 CPU     ███████████████████░     95.0%  CRITICAL  detail\n\
             \x20 Disk /  ██████████░░░░░░░░░░     50.0%  ok        detail\n\
             \x20 Swap    ░░░░░░░░░░░░░░░░░░░░         ?  unknown   detail\n\n\
             1 critical, 1 unknown\n"
        );
        assert!(table(&snapshot, true).contains("\x1b[31mCRITICAL\x1b[0m"));
    }
}
