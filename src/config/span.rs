//! Times in the settings: a length (`"5m"`) and quiet hours (`"23:00-07:00"`).

use std::{ops::Deref, time::Duration};

use serde::{Deserialize, Deserializer, de::Error};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Span(pub Duration);

impl Deref for Span {
    type Target = Duration;
    fn deref(&self) -> &Duration {
        &self.0
    }
}

/// `"30s"`, `"5m"`, `"2h"`, `"1d"`.
pub fn parse_span(text: &str) -> Option<Duration> {
    let unit = match text.chars().last()? {
        's' => 1,
        'm' => 60,
        'h' => 3600,
        'd' => 86400,
        _ => return None,
    };
    let digits = &text[..text.len() - 1];
    // `parse` would also accept "+5".
    let number: u64 = digits.chars().all(|c| c.is_ascii_digit()).then(|| digits.parse().ok())??;
    number.checked_mul(unit).map(Duration::from_secs)
}

impl<'de> Deserialize<'de> for Span {
    fn deserialize<D: Deserializer<'de>>(source: D) -> Result<Self, D::Error> {
        let text = String::deserialize(source)?;
        parse_span(&text)
            .map(Span)
            .ok_or_else(|| D::Error::custom(format!("bad time \"{text}\" (write it like \"5m\")")))
    }
}

/// A clock time as minutes since midnight.
pub fn parse_clock(text: &str) -> Option<u32> {
    let (hours, minutes) = text.split_once(':')?;
    let number = |text: &str, max: u32| {
        let digits = (1..=2).contains(&text.len()) && text.chars().all(|c| c.is_ascii_digit());
        text.parse::<u32>().ok().filter(|number| digits && *number <= max)
    };
    Some(number(hours, 23)? * 60 + number(minutes, 59)?)
}

/// The quiet hours, or none.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Quiet(Option<(u32, u32)>);

impl Quiet {
    /// Is `minute` (since midnight) inside? `23:00-07:00` goes over midnight.
    pub fn contains(self, minute: u32) -> bool {
        self.0.is_some_and(|(from, to)| {
            if from <= to { (from..to).contains(&minute) } else { minute >= from || minute < to }
        })
    }
}

impl<'de> Deserialize<'de> for Quiet {
    fn deserialize<D: Deserializer<'de>>(source: D) -> Result<Self, D::Error> {
        let text = String::deserialize(source)?;
        if text.is_empty() {
            return Ok(Self(None));
        }
        text.split_once('-')
            .and_then(|(from, to)| Some((parse_clock(from.trim())?, parse_clock(to.trim())?)))
            .map(|times| Self(Some(times)))
            .ok_or_else(|| {
                D::Error::custom(format!("bad quiet time \"{text}\" (like \"23:00-07:00\")"))
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_times() {
        assert_eq!(parse_span("5m"), Some(Duration::from_secs(300)));
        assert_eq!(parse_span("0s"), Some(Duration::ZERO));
        for bad in ["", "5", "m", "-5m", "+5m", "5 m", "1.5h", "99999999999999999999d", "5é"] {
            assert_eq!(parse_span(bad), None, "{bad}");
        }
        assert_eq!(parse_clock("07:05"), Some(425));
        for bad in ["24:00", "7", "07:60", "+7:00", "07:00:00", ""] {
            assert_eq!(parse_clock(bad), None, "{bad}");
        }
    }

    #[test]
    fn quiet_hours_go_over_midnight() {
        let night = Quiet(Some((23 * 60, 7 * 60)));
        assert!(night.contains(23 * 60) && night.contains(0) && night.contains(419));
        assert!(!night.contains(420) && !night.contains(720));
        assert!(!Quiet(None).contains(0));
    }
}
