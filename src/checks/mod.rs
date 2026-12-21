//! The health checks. Each file reads one thing and returns a [`Reading`].
//!
//! To add a check: a new file here, and one line in [`Checker::run`].

pub mod certificate;
mod command;
mod cpu;
mod disk;
mod load;
mod memory;
pub mod network;
pub mod processes;
mod services;
mod slow;
mod tcp;
mod temperature;
pub mod url;

use std::time::Duration;

use anyhow::Result;
use serde::{Deserialize, Serialize};

use crate::config::{Config, Days, Limits, span::Span};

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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Unit {
    Percent,
    Celsius,
    /// Load average per CPU core.
    PerCore,
    /// 0 = fine, 0.5 = warning, 1 = broken.
    State,
    /// Days left: less is worse.
    Days,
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

impl Reading {
    /// The value of a full bar.
    pub fn full(&self) -> f64 {
        match self.unit {
            Unit::Percent => 100.0,
            Unit::Celsius | Unit::PerCore => self.critical * 1.25,
            Unit::State => 1.0,
            Unit::Days => 90.0,
        }
    }
}

/// A check that only knows fine or broken.
fn state(id: &str, label: &str, hold: Duration, level: Level, detail: String) -> Reading {
    let value = match level {
        Level::Ok => Some(0.0),
        Level::Unknown => None,
        Level::Warning => Some(0.5),
        Level::Critical => Some(1.0),
    };
    Reading {
        id: id.into(),
        label: label.into(),
        level,
        value,
        unit: Unit::State,
        warning: 0.5,
        critical: 1.0,
        hold,
        detail,
    }
}

/// A check that counts days down.
pub fn days(id: &str, label: &str, limits: Days, left: Measured) -> Reading {
    let Days { warning, critical } = limits;
    // One hour, so that one odd value sends nothing.
    let hold = Span(Duration::from_secs(3600));
    let mut reading = reading(id, label, Unit::Days, Limits { warning, critical, hold }, left);
    reading.level = match reading.value {
        Some(left) if left <= critical => Level::Critical,
        Some(left) if left <= warning => Level::Warning,
        Some(_) => Level::Ok,
        None => Level::Unknown,
    };
    reading
}

/// What a check measured: the value and some words about it.
pub type Measured = Result<(f64, String)>;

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
    slow: slow::Slow,
}

impl Checker {
    /// Runs every check once and waits for all of them.
    pub fn run(&mut self, config: &Config) -> Vec<Reading> {
        let mut all = self.fast(config);
        all.extend(slow::run(config));
        all
    }

    /// For the live view: does not wait for websites and services.
    pub fn run_live(&mut self, config: &Config) -> Vec<Reading> {
        let mut all = self.fast(config);
        all.extend(self.slow.latest(config));
        all
    }

    /// What Linux knows at once. The first run takes about half a second.
    fn fast(&mut self, config: &Config) -> Vec<Reading> {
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
