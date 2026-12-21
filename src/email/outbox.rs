//! News that still has to be sent.
//!
//! Everything that waits goes out as one email. So a mail server that was away
//! for an hour, or many alerts at once, never cause a flood.

use serde::{Deserialize, Serialize};

use crate::alerts::Notice;

/// Older news is dropped if more than this waits.
const KEEP: usize = 50;
const HOUR: u64 = 3600;
/// Seconds to wait after the first, second, … failure.
const RETRY: [u64; 4] = [60, 300, 900, 1800];

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Outbox {
    pub waiting: Vec<Notice>,
    /// When emails were sent in the last hour.
    sent: Vec<u64>,
    failures: usize,
    next_try: u64,
    pub last_error: Option<String>,
}

impl Outbox {
    pub fn add(&mut self, notices: Vec<Notice>) {
        self.waiting.extend(notices);
        let too_many = self.waiting.len().saturating_sub(KEEP);
        self.waiting.drain(..too_many);
    }

    /// Is the mail server given time to recover after a failure?
    pub fn may_try(&self, now: u64) -> bool {
        // The second part: the clock was set back.
        now >= self.next_try || self.next_try - now > RETRY[RETRY.len() - 1]
    }

    /// Is there something to send, and may it be sent now?
    pub fn ready(&mut self, now: u64, max_per_hour: usize) -> bool {
        self.sent.retain(|sent| *sent <= now && now - sent < HOUR);
        !self.waiting.is_empty() && self.sent.len() < max_per_hour && self.may_try(now)
    }

    /// The email with all waiting news went out.
    pub fn sent(&mut self, now: u64) {
        self.waiting.clear();
        self.sent.push(now);
        self.worked();
    }

    /// The mail server took an email.
    pub fn worked(&mut self) {
        self.failures = 0;
        self.next_try = 0;
        self.last_error = None;
    }

    pub fn failed(&mut self, now: u64, error: String) {
        self.next_try = now + RETRY[self.failures.min(RETRY.len() - 1)];
        self.failures += 1;
        self.last_error = Some(error);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{alerts::Kind, checks::Level};

    fn notice(at: u64) -> Notice {
        let (title, detail) = (String::new(), String::new());
        Notice { kind: Kind::Raised, level: Level::Critical, title, detail, at }
    }

    #[test]
    fn retries_later_and_later() {
        let mut outbox = Outbox::default();
        assert!(!outbox.ready(1000, 10));
        outbox.add(vec![notice(1000)]);
        let mut now = 1000;
        for wait in [60, 300, 900, 1800, 1800] {
            assert!(outbox.ready(now, 10));
            outbox.failed(now, "no network".into());
            assert!(!outbox.ready(now + wait - 1, 10));
            now += wait;
        }
        assert!(outbox.ready(now, 10));
        assert!(outbox.ready(5, 10)); // the clock was set back
        outbox.sent(now);
        assert!(outbox.waiting.is_empty() && outbox.last_error.is_none());
    }

    #[test]
    fn limits_emails_per_hour_and_waiting_news() {
        let mut outbox = Outbox::default();
        for now in [0, 10] {
            outbox.add(vec![notice(now)]);
            assert!(outbox.ready(now, 2));
            outbox.sent(now);
        }
        outbox.add((0..80).map(notice).collect());
        assert_eq!((outbox.waiting.len(), outbox.waiting[0].at), (50, 30));
        assert!(!outbox.ready(3599, 2));
        assert!(outbox.ready(3600, 2));
    }
}
