//! Load average: how many tasks want to run (or wait for a disk), per CPU core.
//! About 1.0 per core means "fully busy"; more means tasks are waiting.

use std::{fs, thread};

use anyhow::{Context, Result};

use super::Measured;

pub fn measure() -> Measured {
    let text = fs::read_to_string("/proc/loadavg").context("could not read /proc/loadavg")?;
    let [one, five, fifteen] = parse(&text)?;
    Ok((five / cores() as f64, format!("{one} {five} {fifteen} (1, 5, 15 min)")))
}

/// CPU cores this program may use.
pub fn cores() -> usize {
    thread::available_parallelism().map_or(1, usize::from)
}

/// `0.52 0.58 0.59 1/900 12345`: the averages of 1, 5 and 15 minutes.
fn parse(text: &str) -> Result<[f64; 3]> {
    let mut numbers = text.split_whitespace().map(|number| number.parse::<f64>().ok());
    let mut next = || numbers.next().flatten().context("could not understand /proc/loadavg");
    Ok([next()?, next()?, next()?])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_loadavg() {
        assert_eq!(parse("0.52 1.50 2.25 1/900 12345\n").unwrap(), [0.52, 1.5, 2.25]);
        assert!(parse("0.52 1.50").is_err());
        assert!(parse("").is_err());
    }
}
