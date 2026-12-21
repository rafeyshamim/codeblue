//! The health checks. Each file reads one thing and returns a [`Reading`].
//!
//! To add a check: a new file here, and one line in [`Checker::run`].

mod cpu;
mod disk;
mod load;
mod memory;
pub mod network;
pub mod processes;
mod temperature;

use std::time::Duration;

use anyhow::Result;
use serde::{Deserialize, Serialize};

use crate::config::{Config, Limits};

/// How bad it is, from best to worst.
///
/// `Unknown` (could not be read) is worse than `Ok`: a check that does not work
/// must never look healthy.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    Ok,
    Unknown,
    Warning,
    Critical,
}

impl Limits {
    pub fn level(self, value: f64) -> Level {
        if !value.is_finite() {
            Level::Unknown
        } else if value >= self.critical {
            Level::Critical
        } else if value >= self.warning {
            Level::Warning
        } else {
            Level::Ok
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Unit {
    Percent,
    Celsius,
    /// Load average per CPU core.
    PerCore,
}

/// The result of one check.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Reading {
    /// Fixed name for scripts, like `cpu` or `disk:/home`.
    pub id: String,
    /// Name for people, like `CPU` or `Disk /home`.
    pub label: String,
    pub level: Level,
    /// `None` if it could not be read; `detail` then says why.
    pub value: Option<f64>,
    pub unit: Unit,
    pub warning: f64,
    pub critical: f64,
    /// How long it must stay bad before an email.
    #[serde(skip)]
    pub hold: Duration,
    /// More words, like `3.1 of 16.0 GB`.
    pub detail: String,
}

/// What a check measured: the value and some words about it.
type Measured = Result<(f64, String)>;

fn reading(id: &str, label: &str, unit: Unit, limits: Limits, measured: Measured) -> Reading {
    let (value, detail) = match measured {
        Ok((value, detail)) => (Some(value), detail),
        Err(error) => (None, format!("{error:#}")),
    };
    Reading {
        id: id.into(),
        label: label.into(),
        level: value.map_or(Level::Unknown, |value| limits.level(value)),
        value,
        unit,
        warning: limits.warning,
        critical: limits.critical,
        hold: *limits.hold,
        detail,
    }
}

/// Runs the checks. Keep it for the next run: CPU use is the difference to the
/// run before.
#[derive(Debug, Default)]
pub struct Checker {
    cpu: cpu::Cpu,
}

impl Checker {
    /// Runs every check once. The first run takes about half a second.
    pub fn run(&mut self, config: &Config) -> Vec<Reading> {
        let (memory, swap) = memory::measure();
        let mut all = vec![
            reading("cpu", "CPU", Unit::Percent, config.cpu, self.cpu.measure()),
            reading("memory", "Memory", Unit::Percent, config.memory, memory),
            reading("swap", "Swap", Unit::Percent, config.swap, swap),
            reading("load", "Load", Unit::PerCore, config.load, load::measure()),
        ];
        for path in &config.disk.paths {
            let (id, label) = (format!("disk:{path}"), format!("Disk {path}"));
            all.push(reading(
                &id,
                &label,
                Unit::Percent,
                config.disk.limits(),
                disk::measure(path),
            ));
        }
        if config.temperature.enabled {
            let limits = config.temperature.limits();
            all.push(reading(
                "temperature",
                "CPU heat",
                Unit::Celsius,
                limits,
                temperature::measure(),
            ));
        }
        all
    }
}

/// The worst level of all readings.
pub fn worst(readings: &[Reading]) -> Level {
    readings.iter().map(|reading| reading.level).max().unwrap_or(Level::Unknown)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::span::Span;

    const LIMITS: Limits = Limits { warning: 75.0, critical: 90.0, hold: Span(Duration::ZERO) };

    #[test]
    fn levels_start_exactly_at_the_limit() {
        assert_eq!(LIMITS.level(74.9), Level::Ok);
        assert_eq!(LIMITS.level(75.0), Level::Warning);
        assert_eq!(LIMITS.level(89.9), Level::Warning);
        assert_eq!(LIMITS.level(90.0), Level::Critical);
        assert_eq!(LIMITS.level(f64::NAN), Level::Unknown);
    }

    #[test]
    fn a_failed_check_is_never_ok() {
        let failed =
            reading("cpu", "CPU", Unit::Percent, LIMITS, Err(anyhow::anyhow!("no /proc/stat")));
        assert_eq!((failed.level, failed.value), (Level::Unknown, None));
        assert_eq!(failed.detail, "no /proc/stat");
        let fine = reading("cpu", "CPU", Unit::Percent, LIMITS, Ok((5.0, String::new())));
        assert_eq!(worst(&[fine, failed]), Level::Unknown);
    }

    #[test]
    fn this_computer_can_be_read() {
        let readings = Checker::default().run(&Config::parse("").unwrap());
        assert_eq!(readings.len(), 5);
        for reading in readings {
            let value = reading.value.unwrap_or_else(|| panic!("{}", reading.detail));
            assert!((0.0..=1000.0).contains(&value), "{reading:?}");
        }
    }
}
