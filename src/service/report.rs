//! The daily or weekly report: averages, highest values and all alerts.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::{
    alerts::Notice,
    checks::{Reading, Unit},
    config::Schedule,
    output::format::local,
};

/// Alerts listed in one report.
const KEEP: usize = 100;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Sum {
    pub label: String,
    pub unit: Unit,
    total: f64,
    count: u64,
    pub highest: f64,
}

impl Sum {
    pub fn average(&self) -> f64 {
        self.total / self.count as f64
    }
}

/// Everything since the last report.
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct History {
    /// Seconds since 1970; 0 before the first round.
    pub since: u64,
    pub sums: BTreeMap<String, Sum>,
    pub alerts: Vec<Notice>,
}

impl History {
    pub fn add(&mut self, now: u64, readings: &[Reading], notices: &[Notice]) {
        if self.since == 0 {
            self.since = now;
        }
        for reading in readings {
            // An average of "up" or "days left" says nothing.
            let number = matches!(reading.unit, Unit::Percent | Unit::Celsius | Unit::PerCore);
            let Some(value) = reading.value.filter(|_| number) else { continue };
            let sum = self.sums.entry(reading.id.clone()).or_insert_with(|| Sum {
                label: reading.label.clone(),
                unit: reading.unit,
                total: 0.0,
                count: 0,
                highest: value,
            });
            sum.total += value;
            sum.count += 1;
            sum.highest = sum.highest.max(value);
        }
        self.alerts.extend_from_slice(notices);
        let too_many = self.alerts.len().saturating_sub(KEEP);
        self.alerts.drain(..too_many);
    }
}

/// Is a report due? If the computer was off at the time, it is sent later.
/// `minute` is the time of day.
pub fn is_due(schedule: Schedule, minute: u32, since: u64, now: u64) -> bool {
    let days = match schedule {
        Schedule::Off => return false,
        Schedule::Daily => 1,
        Schedule::Weekly => 7,
    };
    let mut clock = local(now);
    if schedule == Schedule::Weekly {
        clock.tm_mday -= (clock.tm_wday + 6) % 7; // back to Monday
    }
    (clock.tm_hour, clock.tm_min, clock.tm_sec) = ((minute / 60) as i32, (minute % 60) as i32, 0);
    clock.tm_isdst = -1; // let the system find out
    let time = |clock: &mut libc::tm| {
        // SAFETY: `clock` is a valid `tm`; mktime also accepts day 0 or -3.
        u64::try_from(unsafe { libc::mktime(clock) }).unwrap_or(0)
    };
    let mut last = time(&mut clock.clone());
    if last > now {
        clock.tm_mday -= days; // not yet today / this week
        last = time(&mut clock);
    }
    since < last
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::output::format::date_time;

    /// The times at which reports go out in 15 days, checked every 10 minutes.
    fn reports(schedule: Schedule) -> Vec<String> {
        let start = 1_797_900_000;
        let (mut since, mut sent) = (start, Vec::new());
        for now in (start..start + 15 * 86400).step_by(600) {
            if is_due(schedule, 9 * 60, since, now) {
                sent.push(date_time(now));
                since = now;
            }
        }
        sent
    }

    #[test]
    fn once_a_day_or_week() {
        let daily = reports(Schedule::Daily);
        assert!((14..=16).contains(&daily.len()), "{daily:?}");
        assert!(daily[1..].iter().all(|time| time.contains(" 09:0")), "{daily:?}");
        assert!((2..=3).contains(&reports(Schedule::Weekly).len()));
        assert!(reports(Schedule::Off).is_empty());
    }

    #[test]
    fn a_missed_report_is_sent_later() {
        let now = 1_797_900_000;
        assert!(is_due(Schedule::Daily, 9 * 60, now - 3 * 86400, now));
        assert!(!is_due(Schedule::Daily, 9 * 60, now, now));
    }
}
