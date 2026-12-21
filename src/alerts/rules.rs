//! From readings to notices: no false alarms and no mail floods.
//!
//! ```text
//! fine ──bad──▶ pending ──bad for the whole `for` time──▶ open alert (email)
//!  ▲               │                                           │
//!  └──fine again───┘          below the limit minus margin ────┘ (email)
//! ```
//!
//! The time is always passed in, so the tests can play hours in no time.

use std::{
    collections::{BTreeMap, HashMap},
    time::Instant,
};

use serde::{Deserialize, Serialize};

use super::{Kind, Notice, detail, title};
use crate::{
    checks::{Level, Reading, Unit},
    config::{Alerts, Limits, span::Span},
    output::format::duration,
};

/// A problem that lasted long enough.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Alert {
    pub label: String,
    pub level: Level,
    /// Seconds since 1970.
    pub since: u64,
    /// The level you were told about. `None` while muted.
    told: Option<Level>,
    told_at: u64,
}

/// Since when a check is at least this bad. Uses the steady clock, which does
/// not jump and does not count sleep.
#[derive(Debug, Default)]
struct Pending {
    warning: Option<Instant>,
    critical: Option<Instant>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Rules {
    /// By check id. Saved, so a restart does not send the same email again.
    pub open: BTreeMap<String, Alert>,
    #[serde(skip)]
    pending: HashMap<String, Pending>,
}

/// The current time on both clocks.
#[derive(Debug, Clone, Copy)]
pub struct Now {
    pub steady: Instant,
    /// Seconds since 1970.
    pub wall: u64,
}

impl Rules {
    /// Call this once per round. `may_tell` is false for levels that must wait
    /// (muted, quiet hours); they are told later if they are still bad.
    pub fn step(
        &mut self,
        readings: &[Reading],
        now: Now,
        config: &Alerts,
        may_tell: impl Fn(Level) -> bool,
    ) -> Vec<Notice> {
        let lowest = if config.send_warnings { Level::Warning } else { Level::Critical };
        // Checks that were removed from the settings.
        let exists = |id: &String| readings.iter().any(|reading| reading.id == *id);
        self.open.retain(|id, _| exists(id));
        self.pending.retain(|id, _| exists(id));

        let mut notices = Vec::new();
        for reading in readings {
            let lasting = self.pending.entry(reading.id.clone()).or_default().update(reading, now);
            if let Some(level) = lasting.filter(|level| *level >= lowest) {
                let alert = self.open.entry(reading.id.clone()).or_insert_with(|| Alert {
                    label: reading.label.clone(),
                    level,
                    since: now.wall.saturating_sub(reading.hold.as_secs()),
                    told: None,
                    told_at: 0,
                });
                alert.level = alert.level.max(level);
            }
            let Some(alert) = self.open.get_mut(&reading.id) else { continue };
            let mut tell = |kind, level, detail| {
                notices.push(Notice { kind, level, title: title(reading), detail, at: now.wall });
            };

            let calm = calm_level(reading, config.recover_margin, alert.level);
            if calm < lowest {
                if alert.told.is_some() && config.send_recovery {
                    let lasted = duration(now.wall.saturating_sub(alert.since));
                    let detail = if calm >= Level::Warning {
                        format!("no longer critical after {lasted} (still a warning)")
                    } else {
                        format!("fine again after {lasted}")
                    };
                    tell(Kind::Recovered, Level::Ok, detail);
                }
                self.open.remove(&reading.id);
                continue;
            }
            if calm < alert.level {
                // Critical became a warning: no email, but critical is news again.
                alert.level = calm;
                alert.told = alert.told.map(|_| calm);
            }

            let since_told = now.wall.saturating_sub(alert.told_at);
            let repeat = config.repeat_every.as_secs();
            let kind = if alert.told < Some(alert.level) {
                Kind::Raised
            } else if repeat > 0 && since_told >= repeat {
                Kind::Reminder
            } else {
                continue;
            };
            if may_tell(alert.level) {
                let lasts = duration(now.wall.saturating_sub(alert.since));
                let text = format!("for {lasts}, {}", detail(reading, alert.level));
                tell(kind, alert.level, text);
                alert.told = Some(alert.level);
                alert.told_at = now.wall;
            }
        }
        notices
    }
}

impl Pending {
    /// The worst level that lasted for the whole `hold` time.
    fn update(&mut self, reading: &Reading, now: Now) -> Option<Level> {
        let level = severity(reading.level);
        let lasted = |since: &mut Option<Instant>, at_least: Level| {
            *since = (level >= at_least).then(|| since.unwrap_or(now.steady));
            since.is_some_and(|since| now.steady.duration_since(since) >= reading.hold)
        };
        let warning = lasted(&mut self.warning, Level::Warning);
        let critical = lasted(&mut self.critical, Level::Critical);
        if critical { Some(Level::Critical) } else { warning.then_some(Level::Warning) }
    }
}

/// A check that cannot be read is treated like a warning.
fn severity(level: Level) -> Level {
    if level == Level::Unknown { Level::Warning } else { level }
}

/// The level if the limits were `margin` percent lower. So a value that jumps
/// around its limit does not send "bad, fine, bad, fine".
fn calm_level(reading: &Reading, margin: f64, open: Level) -> Level {
    let Some(value) = reading.value else {
        return open; // cannot be read: that is not "fine again"
    };
    match reading.unit {
        Unit::Percent | Unit::Celsius | Unit::PerCore => {
            let lower = |limit: f64| limit * (1.0 - margin / 100.0);
            let (warning, critical) = (lower(reading.warning), lower(reading.critical));
            Limits { warning, critical, hold: Span(reading.hold) }.level(value)
        }
        Unit::State | Unit::Days => reading.level,
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::config::Config;

    /// Plays one check, a round every 30 seconds.
    struct Play {
        rules: Rules,
        config: Alerts,
        start: Instant,
        seconds: u64,
        muted: bool,
    }

    impl Play {
        fn new(settings: &str) -> Self {
            let config = Config::parse(settings).unwrap().alerts;
            let (rules, start) = (Rules::default(), Instant::now());
            Self { rules, config, start, seconds: 0, muted: false }
        }

        /// The kinds and levels of the notices while `value` lasts for `minutes`.
        fn play(&mut self, value: Option<f64>, minutes: u64) -> Vec<(Kind, Level)> {
            let mut told = Vec::new();
            for _ in 0..minutes * 2 {
                self.seconds += 30;
                let limits =
                    Limits { warning: 75.0, critical: 90.0, hold: Span(Duration::from_secs(300)) };
                let reading = Reading {
                    id: "cpu".into(),
                    label: "CPU".into(),
                    level: value.map_or(Level::Unknown, |value| limits.level(value)),
                    value,
                    unit: Unit::Percent,
                    warning: 75.0,
                    critical: 90.0,
                    hold: *limits.hold,
                    detail: "16 cores".into(),
                };
                let steady = self.start + Duration::from_secs(self.seconds);
                let now = Now { steady, wall: 1_000_000 + self.seconds };
                let notices = self.rules.step(&[reading], now, &self.config, |_| !self.muted);
                told.extend(notices.iter().map(|notice| (notice.kind, notice.level)));
            }
            told
        }
    }

    use Kind::{Raised, Recovered, Reminder};
    use Level::{Critical, Ok as Fine, Warning};

    #[test]
    fn one_email_when_bad_and_one_when_fine() {
        let mut play = Play::new("");
        assert_eq!(play.play(Some(95.0), 5), []); // not long enough yet
        assert_eq!(play.play(Some(95.0), 60), [(Raised, Critical)]);
        assert_eq!(play.play(Some(20.0), 60), [(Recovered, Fine)]);
    }

    #[test]
    fn spikes_send_nothing() {
        let mut play = Play::new("");
        for _ in 0..20 {
            assert_eq!(play.play(Some(99.0), 4), []);
            assert_eq!(play.play(Some(10.0), 1), []);
        }
    }

    #[test]
    fn jumping_around_the_limit_is_one_alert() {
        let mut play = Play::new("");
        play.play(Some(91.0), 10);
        for _ in 0..20 {
            assert_eq!(play.play(Some(89.0), 1), []); // above 90 - 5%
            assert_eq!(play.play(Some(91.0), 1), []);
        }
        assert_eq!(play.play(Some(85.0), 1), [(Recovered, Fine)]);
    }

    #[test]
    fn reminds_every_six_hours() {
        let mut play = Play::new("");
        assert_eq!(play.play(Some(95.0), 6), [(Raised, Critical)]);
        assert_eq!(play.play(Some(95.0), 13 * 60), [(Reminder, Critical); 2]);
        let mut never = Play::new("[alerts]\nrepeat_every = \"0s\"");
        assert_eq!(never.play(Some(95.0), 48 * 60), [(Raised, Critical)]);
    }

    #[test]
    fn warnings_only_if_wanted() {
        assert_eq!(Play::new("").play(Some(80.0), 60), []);
        let mut play = Play::new("[alerts]\nsend_warnings = true");
        assert_eq!(play.play(Some(80.0), 10), [(Raised, Warning)]);
        assert_eq!(play.play(Some(95.0), 10), [(Raised, Critical)]);
        assert_eq!(play.play(Some(80.0), 10), []); // better, but not fine
        assert_eq!(play.play(Some(95.0), 10), [(Raised, Critical)]);
        assert_eq!(play.play(Some(10.0), 10), [(Recovered, Fine)]);
    }

    #[test]
    fn unreadable_is_a_warning_and_never_a_recovery() {
        let mut play = Play::new("[alerts]\nsend_warnings = true");
        assert_eq!(play.play(None, 10), [(Raised, Warning)]);
        let mut play = Play::new("");
        play.play(Some(95.0), 10);
        assert_eq!(play.play(None, 60), []);
        assert_eq!(play.play(Some(10.0), 1), [(Recovered, Fine)]);
    }

    #[test]
    fn mute_waits_and_forgets_what_is_over() {
        let mut play = Play::new("");
        play.muted = true;
        assert_eq!(play.play(Some(95.0), 10), []);
        assert_eq!(play.play(Some(10.0), 10), []);
        assert_eq!(play.play(Some(95.0), 10), []);
        play.muted = false;
        assert_eq!(play.play(Some(95.0), 1), [(Raised, Critical)]);
    }

    #[test]
    fn a_restart_does_not_repeat_the_email() {
        let mut play = Play::new("");
        play.play(Some(95.0), 10);
        let saved = serde_json::to_string(&play.rules).unwrap();
        play.rules = serde_json::from_str(&saved).unwrap();
        assert_eq!(play.play(Some(95.0), 60), []);
        assert_eq!(play.play(Some(10.0), 1), [(Recovered, Fine)]);
    }
}
