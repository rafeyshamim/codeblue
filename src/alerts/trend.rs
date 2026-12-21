//! "Disk full in 9 days": a straight line through the values of the last days.

use std::collections::VecDeque;

use serde::{Deserialize, Serialize};

const DAY: f64 = 86400.0;
/// One value per hour, for two weeks.
const EVERY: u64 = 3600;
const KEEP: usize = 14 * 24;
/// Less than one day of values says nothing about the future.
const NEEDED: f64 = DAY;
/// "Not in the next year" is all the same.
pub const FAR: f64 = 365.0;

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Trend {
    /// (seconds since 1970, percent)
    values: VecDeque<(u64, f64)>,
}

impl Trend {
    pub fn add(&mut self, now: u64, percent: f64) {
        // The clock was set back: values from the future are useless.
        self.values.retain(|(time, _)| *time <= now);
        if self.values.back().is_some_and(|(time, _)| now - time < EVERY) {
            return;
        }
        if self.values.len() == KEEP {
            self.values.pop_front();
        }
        self.values.push_back((now, percent));
    }

    /// Days until 100%, at most [`FAR`]. `None` while there are too few values.
    pub fn days_left(&self) -> Option<f64> {
        let (first, last) = (self.values.front()?, self.values.back()?);
        if ((last.0 - first.0) as f64) < NEEDED {
            return None;
        }
        // Least squares, with days since the first value as x.
        let count = self.values.len() as f64;
        let points = || self.values.iter().map(|(t, v)| ((t - first.0) as f64 / DAY, *v));
        let mean_x = points().map(|(x, _)| x).sum::<f64>() / count;
        let mean_y = points().map(|(_, y)| y).sum::<f64>() / count;
        let spread = points().map(|(x, _)| (x - mean_x).powi(2)).sum::<f64>();
        let per_day = points().map(|(x, y)| (x - mean_x) * (y - mean_y)).sum::<f64>() / spread;
        if per_day <= 0.0 {
            return Some(FAR);
        }
        Some(((100.0 - last.1) / per_day).clamp(0.0, FAR))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn after(hours: u64, percent: impl Fn(f64) -> f64) -> Option<f64> {
        let mut trend = Trend::default();
        for minute in 0..=hours * 60 {
            trend.add(1_000_000 + minute * 60, percent(minute as f64 / 1440.0));
        }
        assert!(trend.values.len() <= KEEP);
        trend.days_left()
    }

    #[test]
    fn looks_ahead() {
        assert_eq!(after(20, |day| 50.0 + day), None); // too early
        let left = after(48, |day| 70.0 + day * 3.0).unwrap();
        assert!((left - 8.0).abs() < 0.01, "{left}"); // 76% now, 3% per day
        assert_eq!(after(1000, |_| 60.0), Some(FAR));
        assert_eq!(after(48, |day| 60.0 - day), Some(FAR));
        // Up and down every day (log files) is not growing.
        assert!(after(240, |day| 60.0 + day.fract() * 5.0).unwrap() > 100.0);
    }
}
