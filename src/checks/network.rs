//! Network speed of all network cards together. Shown only, it has no limits.

use std::{fs, path::Path, time::Instant};

/// Bytes per second.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Speed {
    pub down: f64,
    pub up: f64,
}

/// Remembers the last counters; speed is the difference to them.
#[derive(Debug, Default)]
pub struct Network {
    last: Option<(Instant, u64, u64)>,
}

impl Network {
    /// `None` on the first call, or without a network card.
    pub fn measure(&mut self) -> Option<Speed> {
        let text = fs::read_to_string("/proc/net/dev").ok()?;
        let is_card = |name: &str| Path::new("/sys/class/net").join(name).join("device").exists();
        // Docker bridges and VPNs would count the same data twice. Inside a
        // container there is no real card, so there everything counts.
        let (down, up) = sum(&text, is_card).or_else(|| sum(&text, |_| true))?;
        let now = Instant::now();
        let (before, old_down, old_up) = self.last.replace((now, down, up))?;
        let seconds = now.duration_since(before).as_secs_f64();
        // A card that was unplugged makes the sums smaller: that is no traffic.
        let speed = |new: u64, old: u64| new.saturating_sub(old) as f64 / seconds;
        (seconds > 0.0).then(|| Speed { down: speed(down, old_down), up: speed(up, old_up) })
    }
}

/// Adds up the received and sent bytes. Lines: `eth0: <bytes> …7 more… <bytes> …`.
fn sum(text: &str, wanted: impl Fn(&str) -> bool) -> Option<(u64, u64)> {
    text.lines()
        .filter_map(|line| {
            let (name, numbers) = line.split_once(':')?;
            let name = name.trim();
            if name == "lo" || !wanted(name) {
                return None;
            }
            let mut numbers = numbers.split_whitespace().map(|number| number.parse::<u64>().ok());
            Some((numbers.next()??, numbers.nth(7)??))
        })
        .reduce(|a, b| (a.0.saturating_add(b.0), a.1.saturating_add(b.1)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adds_up_cards() {
        let text = "Inter-| Receive | Transmit\n face |bytes packets\n\
                    lo: 9 0 0 0 0 0 0 0 9 0 0 0 0 0 0 0\n\
                    eth0: 100 0 0 0 0 0 0 0 20 0 0 0 0 0 0 0\n\
                    wlan0:5 0 0 0 0 0 0 0 1 0 0 0 0 0 0 0\n";
        assert_eq!(sum(text, |_| true), Some((105, 21)));
        assert_eq!(sum(text, |name| name == "eth0"), Some((100, 20)));
        assert_eq!(sum(text, |_| false), None);
    }
}
