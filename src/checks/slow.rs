//! Checks that wait for something: services, websites, ports, own commands.
//!
//! They run at the same time, so one dead website does not delay the others.
//! The live view does not wait for them at all and shows the last result.

use std::{
    collections::HashMap,
    sync::mpsc::{self, Receiver},
    thread,
    time::Instant,
};

use super::{Reading, command, services, tcp, url};
use crate::config::Config;

#[derive(Debug, Default)]
pub struct Slow {
    last: Vec<Reading>,
    started: Option<Instant>,
    job: Option<Receiver<Vec<Reading>>>,
}

impl Slow {
    /// The newest results, without waiting. Starts a new round in the
    /// background if the last one is older than `interval`.
    pub fn latest(&mut self, config: &Config) -> Vec<Reading> {
        if let Some(readings) = self.job.as_ref().and_then(|job| job.try_recv().ok()) {
            self.last = readings;
            self.job = None;
        }
        let due = self.started.is_none_or(|started| started.elapsed() >= *config.interval);
        if due && self.job.is_none() {
            let (sender, job) = mpsc::channel();
            let config = config.clone();
            thread::spawn(move || sender.send(run(&config)));
            (self.started, self.job) = (Some(Instant::now()), Some(job));
        }
        self.last.clone()
    }
}

/// Runs all of them and waits. Every check has its own time limit.
pub fn run(config: &Config) -> Vec<Reading> {
    type Job<'a> = Box<dyn FnOnce() -> Vec<Reading> + Send + 'a>;
    let mut jobs: Vec<Job> = Vec::new();
    if !config.services.names.is_empty() {
        jobs.push(Box::new(|| services::measure(&config.services)));
    }
    for site in &config.url {
        jobs.push(Box::new(|| url::measure(site, config.certificate)));
    }
    for port in &config.tcp {
        jobs.push(Box::new(|| vec![tcp::measure(port)]));
    }
    for own in &config.command {
        jobs.push(Box::new(|| vec![command::measure(own)]));
    }
    let readings = thread::scope(|scope| {
        // Start all of them first, then collect in the order of the settings.
        let running: Vec<_> = jobs.into_iter().map(|job| scope.spawn(job)).collect();
        running.into_iter().flat_map(|job| job.join().unwrap_or_default()).collect()
    });
    unique(readings)
}

/// Two addresses may look the same without their secret part (`?key=…`), and
/// two pages of one website have the same certificate.
fn unique(readings: Vec<Reading>) -> Vec<Reading> {
    let mut seen: HashMap<String, usize> = HashMap::new();
    let mut all = Vec::with_capacity(readings.len());
    for mut reading in readings {
        let count = seen.entry(reading.id.clone()).or_default();
        *count += 1;
        if *count > 1 {
            if reading.id.starts_with("certificate:") {
                continue;
            }
            reading.id = format!("{}#{count}", reading.id);
            reading.label = format!("{} ({count})", reading.label);
        }
        all.push(reading);
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_unique_and_the_order_stays() {
        let text = "[[tcp]]\naddress = \"127.0.0.1:1\"\n\
                    [[url]]\naddress = \"https://127.0.0.1:1/a?x=1\"\n\
                    [[url]]\naddress = \"https://127.0.0.1:1/a?x=2\"";
        let readings = run(&Config::parse(text).unwrap());
        let labels: Vec<&str> = readings.iter().map(|reading| reading.label.as_str()).collect();
        assert_eq!(
            labels,
            ["127.0.0.1:1/a", "SSL 127.0.0.1:1", "127.0.0.1:1/a (2)", "Port 127.0.0.1:1"]
        );
    }
}
