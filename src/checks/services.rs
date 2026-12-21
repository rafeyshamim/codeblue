//! Are these systemd services running?

use std::time::Duration;

use super::{Level, Reading, command::output, state};
use crate::config::Services;

pub fn measure(config: &Services) -> Vec<Reading> {
    let mut words = vec!["systemctl".to_string(), "is-active".into(), "--".into()];
    words.extend(config.names.iter().cloned());
    // Prints one word per service, in the same order.
    let answer = output(&words, Duration::from_secs(10));
    let lines: Vec<&str> =
        answer.as_ref().map(|(_, text)| text.lines().collect()).unwrap_or_default();
    let reading = |(index, name): (usize, &String)| {
        let (level, detail) = match (lines.get(index), &answer) {
            (Some(word), _) => (level(word), word.to_string()),
            (None, Err(error)) => (Level::Unknown, format!("{error:#}")),
            (None, Ok(_)) => (Level::Unknown, "systemd did not answer".into()),
        };
        state(&format!("service:{name}"), name, *config.hold, level, detail)
    };
    config.names.iter().enumerate().map(reading).collect()
}

fn level(word: &str) -> Level {
    match word {
        "active" | "reloading" | "refreshing" => Level::Ok,
        "activating" | "deactivating" | "maintenance" => Level::Warning,
        _ => Level::Critical, // inactive, failed
    }
}
