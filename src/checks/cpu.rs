//! CPU use of all cores together, from two samples of `/proc/stat`.

use std::{fs, thread, time::Duration};

use anyhow::{Context, Result, bail};

use super::Measured;

/// Time between the first two samples.
const SAMPLE: Duration = Duration::from_millis(500);

/// Time counters since boot, in clock ticks.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Ticks {
    idle: u64,
    total: u64,
}

/// Remembers the last sample, so only the first measurement has to wait.
#[derive(Debug, Default)]
pub struct Cpu {
    last: Option<Ticks>,
}

impl Cpu {
    pub fn measure(&mut self) -> Measured {
        let before = match self.last.take() {
            Some(ticks) => ticks,
            None => {
                let ticks = read()?;
                thread::sleep(SAMPLE);
                ticks
            }
        };
        let now = read()?;
        self.last = Some(now);
        let cores = super::load::cores();
        Ok((busy_percent(before, now)?, format!("{cores} cores")))
    }
}

fn read() -> Result<Ticks> {
    parse(&fs::read_to_string("/proc/stat").context("could not read /proc/stat")?)
}

/// First line: `cpu user nice system idle iowait irq softirq steal guest guest_nice`.
fn parse(text: &str) -> Result<Ticks> {
    let line = text.lines().next().and_then(|line| line.strip_prefix("cpu "));
    let numbers: Vec<u64> = line
        .context("/proc/stat has no cpu line")?
        .split_whitespace()
        .take(8) // guest time is already part of user time
        .map(|number| number.parse().context("bad number in /proc/stat"))
        .collect::<Result<_>>()?;
    if numbers.len() < 4 {
        bail!("/proc/stat is too short");
    }
    // Waiting for a disk (iowait) is not CPU work.
    let idle = numbers[3] + numbers.get(4).unwrap_or(&0);
    Ok(Ticks { idle, total: numbers.iter().sum() })
}

fn busy_percent(before: Ticks, after: Ticks) -> Result<f64> {
    let total = after.total.saturating_sub(before.total);
    if total == 0 {
        bail!("the CPU counters did not move");
    }
    // iowait may go down a little, so this is limited to what is possible.
    let idle = after.idle.saturating_sub(before.idle).min(total);
    Ok((total - idle) as f64 * 100.0 / total as f64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_proc_stat() {
        let ticks = parse("cpu  10 0 20 60 10 0 0 0 5 0\ncpu0 1 2 3 4\n").unwrap();
        assert_eq!(ticks, Ticks { idle: 70, total: 100 });
        assert!(parse("").is_err());
        assert!(parse("cpu 1 2").is_err());
        assert!(parse("cpu a b c d").is_err());
    }

    #[test]
    fn calculates_percent() {
        let ticks = |idle, total| Ticks { idle, total };
        assert_eq!(busy_percent(ticks(70, 100), ticks(120, 200)).unwrap(), 50.0);
        assert_eq!(busy_percent(ticks(70, 100), ticks(60, 200)).unwrap(), 100.0);
        assert!(busy_percent(ticks(70, 100), ticks(70, 100)).is_err());
    }
}
