//! Memory and swap use, from `/proc/meminfo`.

use std::fs;

use anyhow::{Context, Result, anyhow};

use super::Measured;
use crate::output::format::bytes;

/// Returns (memory, swap).
pub fn measure() -> (Measured, Measured) {
    match fs::read_to_string("/proc/meminfo") {
        Ok(text) => (memory(&text), swap(&text)),
        Err(error) => {
            let failed = || Err(anyhow!("could not read /proc/meminfo: {error}"));
            (failed(), failed())
        }
    }
}

/// `MemAvailable` is what programs can still get: the disk cache counts as free.
fn memory(text: &str) -> Measured {
    let total = field(text, "MemTotal")?;
    used(total, field(text, "MemAvailable")?).context("/proc/meminfo says there is no memory")
}

fn swap(text: &str) -> Measured {
    let total = field(text, "SwapTotal")?;
    let free = field(text, "SwapFree")?;
    Ok(used(total, free).unwrap_or((0.0, "no swap".into())))
}

fn used(total: u64, free: u64) -> Option<(f64, String)> {
    let used = total.saturating_sub(free);
    let detail = format!("{} of {}", bytes(used), bytes(total));
    (total > 0).then_some((used as f64 * 100.0 / total as f64, detail))
}

/// Reads a line like `MemTotal:  16000000 kB`, in bytes.
fn field(text: &str, name: &str) -> Result<u64> {
    text.lines()
        .find_map(|line| line.strip_prefix(name)?.strip_prefix(':'))
        .and_then(|rest| rest.split_whitespace().next()?.parse::<u64>().ok())
        .map(|kib| kib.saturating_mul(1024))
        .with_context(|| format!("/proc/meminfo has no {name}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_meminfo() {
        let text = "MemTotal: 4194304 kB\nMemFree: 1 kB\nMemAvailable: 1048576 kB\nSwapTotal: 0 kB\nSwapFree: 0 kB\n";
        assert_eq!(memory(text).unwrap(), (75.0, "3.0 GiB of 4.0 GiB".into()));
        assert_eq!(swap(text).unwrap(), (0.0, "no swap".into()));
        assert!(memory("MemTotal: 5 kB").is_err());
        assert!(memory("MemTotal: 0 kB\nMemAvailable: 0 kB").is_err());
    }
}
