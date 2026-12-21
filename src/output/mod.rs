//! Showing the readings: a table for people, JSON for scripts.

pub mod format;
mod table;

use serde::Serialize;

use crate::checks::{Level, Reading};

pub use table::table;

/// One complete check of this server.
#[derive(Debug, Serialize)]
pub struct Snapshot {
    pub name: String,
    pub level: Level,
    pub uptime_seconds: Option<u64>,
    pub checks: Vec<Reading>,
}

pub fn json(snapshot: &Snapshot) -> serde_json::Result<String> {
    Ok(serde_json::to_string_pretty(snapshot)? + "\n")
}
