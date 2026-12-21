//! `codeblue mute 2h`: no emails until then. A small file next to the state, so
//! the command and the background service do not write to the same file.

use std::{fs, io, path::Path};

use anyhow::{Context, Result};

use super::state::{self, write_private};

const FILE: &str = "muted-until";

/// The end of the mute in seconds since 1970, if it is still going on.
pub fn until(folder: &Path, now: u64) -> Option<u64> {
    fs::read_to_string(folder.join(FILE)).ok()?.trim().parse().ok().filter(|until| *until > now)
}

pub fn set(until: u64) -> Result<()> {
    write_private(&state::folder()?.join(FILE), &until.to_string())
}

/// Ends the mute. Returns `false` if there was none.
pub fn clear() -> Result<bool> {
    match fs::remove_file(state::folder()?.join(FILE)) {
        Ok(()) => Ok(true),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error).context("could not end the mute"),
    }
}
