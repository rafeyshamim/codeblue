//! Deciding when you get an email. Sending it is the job of `email`.

pub mod mute;
pub mod rules;
pub mod state;
pub mod system;
pub mod trend;

use serde::{Deserialize, Serialize};

use crate::{
    checks::{Level, Reading, Unit},
    output::format::value,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Kind {
    /// Something got bad.
    Raised,
    /// It is still bad.
    Reminder,
    /// It is fine again.
    Recovered,
    /// Something happened once, like a restart.
    Event,
}

/// One piece of news for an email.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Notice {
    pub kind: Kind,
    pub level: Level,
    /// Short, for the subject: `CPU 96.0%`.
    pub title: String,
    pub detail: String,
    /// When, in seconds since 1970.
    pub at: u64,
}

/// `CPU 96.0%`, or the name alone if there is no number.
pub fn title(reading: &Reading) -> String {
    match reading.value {
        Some(number) => format!("{} {}", reading.label, value(number, reading.unit)),
        None => format!("{} unknown", reading.label),
    }
}

/// `limit 90.0%, 16 cores`
fn detail(reading: &Reading, level: Level) -> String {
    let limit = if level == Level::Critical { reading.critical } else { reading.warning };
    match (reading.value, reading.unit) {
        (Some(_), Unit::Percent | Unit::Celsius | Unit::PerCore) => {
            format!("limit {}, {}", value(limit, reading.unit), reading.detail)
        }
        _ => reading.detail.clone(),
    }
}
