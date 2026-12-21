//! The last values of each check, drawn as a small graph.

use std::collections::{HashMap, VecDeque};

use crate::checks::Reading;

/// Values kept per check. Fixed, so memory use does not grow.
const KEEP: usize = 120;

#[derive(Debug, Default)]
pub struct History {
    values: HashMap<String, VecDeque<Option<f64>>>,
}

impl History {
    pub fn add(&mut self, readings: &[Reading]) {
        for reading in readings {
            let values = self.values.entry(reading.id.clone()).or_default();
            if values.len() == KEEP {
                values.pop_front();
            }
            values.push_back(reading.value);
        }
    }

    /// The newest `width` values as `▁▂▃▄▅▆▇█`, the newest on the right. `full`
    /// is the value of the highest bar. A value that could not be read is a gap.
    pub fn graph(&self, id: &str, full: f64, width: usize) -> String {
        const BARS: [char; 8] = ['▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'];
        let Some(values) = self.values.get(id) else { return " ".repeat(width) };
        let bars = values.iter().skip(values.len().saturating_sub(width)).map(|value| {
            value.map_or(' ', |value| {
                let part = (value / full).clamp(0.0, 1.0);
                BARS[((part * 8.0) as usize).min(7)]
            })
        });
        " ".repeat(width.saturating_sub(values.len())) + &bars.collect::<String>()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checks::{Level, Unit};

    #[test]
    fn keeps_the_newest_values() {
        let mut history = History::default();
        let mut reading = Reading {
            id: "cpu".into(),
            label: "CPU".into(),
            level: Level::Ok,
            value: None,
            unit: Unit::Percent,
            warning: 75.0,
            critical: 90.0,
            hold: std::time::Duration::ZERO,
            detail: String::new(),
        };
        for value in [None, Some(0.0), Some(50.0), Some(100.0)] {
            reading.value = value;
            history.add(std::slice::from_ref(&reading));
        }
        assert_eq!(history.graph("cpu", 100.0, 6), "   ▁▅█");
        assert_eq!(history.graph("cpu", 100.0, 2), "▅█");
        assert_eq!(history.graph("disk", 100.0, 3), "   ");
        for _ in 0..500 {
            history.add(std::slice::from_ref(&reading));
        }
        assert_eq!(history.values["cpu"].len(), KEEP);
    }
}
