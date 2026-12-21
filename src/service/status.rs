//! `codeblue status`: what the background service is doing.

use std::{fmt::Write, fs::File};

use anyhow::Result;

use crate::{
    alerts::{
        mute,
        state::{self, State},
    },
    output::format::{clean, date_time, duration, now, word},
};

pub fn status() -> Result<String> {
    let folder = state::folder()?;
    let (state, now) = (State::load(&folder)?, now());
    // The service holds this lock as long as it runs.
    let running = File::open(folder.join("lock")).is_ok_and(|file| file.try_lock_shared().is_err());
    let mut text = String::new();
    let _ = writeln!(text, "Service     {}", if running { "running" } else { "not running" });
    if state.last_check > 0 {
        let ago = duration(now.saturating_sub(state.last_check));
        let _ = writeln!(text, "Last saved  {} ({ago} ago)", date_time(state.last_check));
    }
    if let Some(until) = mute::until(&folder, now) {
        let _ = writeln!(text, "Muted       until {}", date_time(until));
    }
    match &state.outbox.last_error {
        Some(error) => {
            let waiting = state.outbox.waiting.len();
            let _ = writeln!(text, "Email       FAILED, {waiting} waiting: {}", clean(error));
        }
        None => text.push_str("Email       no problem\n"),
    }
    if state.rules.open.is_empty() {
        text.push_str("Alerts      none\n");
    }
    for alert in state.rules.open.values() {
        let (level, since) = (word(alert.level), date_time(alert.since));
        let _ = writeln!(text, "Alert       {level}: {} since {since}", clean(&alert.label));
    }
    Ok(text)
}
