//! Small text helpers.

use std::time::{SystemTime, UNIX_EPOCH};

use crate::checks::{Level, Unit};

/// Names from outside (processes) must not be able to control the terminal.
pub fn clean(text: &str) -> String {
    text.chars().map(|c| if c.is_control() { '?' } else { c }).collect()
}

/// `1536` → `1.5 KiB`.
pub fn bytes(count: u64) -> String {
    const UNITS: [&str; 6] = ["B", "KiB", "MiB", "GiB", "TiB", "PiB"];
    let mut value = count as f64;
    let mut unit = 0;
    // 1023.95 would be printed as "1024.0".
    while value >= 1023.95 && unit + 1 < UNITS.len() {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 { format!("{count} B") } else { format!("{value:.1} {}", UNITS[unit]) }
}

/// `93784` → `1d 2h`. Shows the two largest parts.
pub fn duration(seconds: u64) -> String {
    let (days, hours, minutes) = (seconds / 86400, seconds / 3600 % 24, seconds / 60 % 60);
    match (days, hours, minutes) {
        (0, 0, 0) => format!("{seconds}s"),
        (0, 0, _) => format!("{minutes}m"),
        (0, ..) => format!("{hours}h {minutes}m"),
        _ => format!("{days}d {hours}h"),
    }
}

/// Seconds since 1970.
pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |time| time.as_secs())
}

/// The clock of this computer for a time in seconds since 1970.
pub fn local(time: u64) -> libc::tm {
    let time = time as libc::time_t;
    // SAFETY: `tm` is plain data, all zeros is a valid value.
    let mut parts: libc::tm = unsafe { std::mem::zeroed() };
    // SAFETY: both pointers are valid; on failure `parts` stays zero.
    unsafe { libc::localtime_r(&time, &mut parts) };
    parts
}

/// `2026-12-22 14:02`
pub fn date_time(time: u64) -> String {
    let t = local(time);
    let (year, month) = (t.tm_year + 1900, t.tm_mon + 1);
    format!("{year}-{month:02}-{:02} {:02}:{:02}", t.tm_mday, t.tm_hour, t.tm_min)
}

/// A value with its unit. Rounded down, so that "90%" is never shown for a
/// value that is still below a limit of 90.
pub fn value(value: f64, unit: Unit) -> String {
    match unit {
        Unit::Percent => format!("{:.1}%", (value * 10.0).floor() / 10.0),
        Unit::Celsius => format!("{:.1}°C", (value * 10.0).floor() / 10.0),
        Unit::PerCore => format!("{:.2}", (value * 100.0).floor() / 100.0),
        Unit::State if value >= 1.0 => "down".into(),
        Unit::State => if value > 0.0 { "warning" } else { "up" }.into(),
        Unit::Days if value >= 365.0 => "> 1 year".into(),
        Unit::Days => format!("{:.0} days", value.floor()),
    }
}

/// Always shown next to the color, for people who cannot tell colors apart.
pub fn word(level: Level) -> &'static str {
    match level {
        Level::Ok => "ok",
        Level::Unknown => "unknown",
        Level::Warning => "WARNING",
        Level::Critical => "CRITICAL",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats() {
        assert_eq!(clean("a\x1b[2Jb"), "a?[2Jb");
        assert_eq!(bytes(0), "0 B");
        assert_eq!(bytes(1023), "1023 B");
        assert_eq!(bytes(1536), "1.5 KiB");
        assert_eq!(bytes(1024 * 1024 - 1), "1.0 MiB");
        assert!(bytes(u64::MAX).ends_with(" PiB"));
        assert_eq!(duration(42), "42s");
        assert_eq!(duration(3700), "1h 1m");
        assert_eq!(duration(93784), "1d 2h");
        assert_eq!(value(89.99, Unit::Percent), "89.9%");
        assert_eq!(value(0.5, Unit::PerCore), "0.50");
    }
}
