//! What the background service remembers over a restart:
//! `~/.local/state/codeblue/state.json`.

use std::{
    collections::BTreeMap,
    fs, io,
    os::unix::fs::{DirBuilderExt, OpenOptionsExt},
    path::{Path, PathBuf},
};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use super::{rules::Rules, system::System, trend::Trend};
use crate::{email::outbox::Outbox, service::report::History};

/// New fields need no migration: missing ones get their default.
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct State {
    /// Seconds since 1970.
    pub last_check: u64,
    pub rules: Rules,
    pub outbox: Outbox,
    pub system: System,
    /// By disk.
    pub trends: BTreeMap<String, Trend>,
    pub history: History,
}

impl State {
    pub fn load(folder: &Path) -> Result<Self> {
        let path = folder.join("state.json");
        let text = match fs::read_to_string(&path) {
            Ok(text) => text,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(error) => {
                return Err(error).with_context(|| format!("could not read {}", path.display()));
            }
        };
        serde_json::from_str(&text).or_else(|error| {
            // Starting fresh is better than a watcher that does not start.
            eprintln!("codeblue: {} is damaged ({error}), starting fresh", path.display());
            Ok(Self::default())
        })
    }

    pub fn save(&self, folder: &Path) -> Result<()> {
        write_private(&folder.join("state.json"), &serde_json::to_string(self)?)
    }
}

/// `$XDG_STATE_HOME/codeblue`, normally `~/.local/state/codeblue`.
/// For root: `/var/lib/codeblue`.
pub fn folder() -> Result<PathBuf> {
    if crate::config::is_root() {
        return Ok(PathBuf::from("/var/lib/codeblue"));
    }
    let base = crate::config::home_folder("XDG_STATE_HOME", ".local/state")?;
    Ok(base.join("codeblue"))
}

/// Writes a file only you can read. It is written under another name first, so
/// a crash or a full disk never leaves half a file.
pub fn write_private(path: &Path, text: &str) -> Result<()> {
    let write = || -> io::Result<()> {
        if let Some(folder) = path.parent() {
            fs::DirBuilder::new().recursive(true).mode(0o700).create(folder)?;
        }
        let temporary = path.with_extension("tmp");
        let _ = fs::remove_file(&temporary); // it may have other permissions
        let mut file =
            fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&temporary)?;
        io::Write::write_all(&mut file, text.as_bytes())?;
        fs::rename(&temporary, path)
    };
    write().with_context(|| format!("could not write {}", path.display()))
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt;

    use super::*;

    #[test]
    fn survives_missing_damaged_and_old_files() {
        let folder = std::env::temp_dir().join(format!("codeblue-state-{}", std::process::id()));
        assert_eq!(State::load(&folder).unwrap().last_check, 0);
        State { last_check: 7, ..State::default() }.save(&folder).unwrap();
        assert_eq!(State::load(&folder).unwrap().last_check, 7);
        let file = folder.join("state.json");
        assert_eq!(fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
        fs::write(&file, "{\"last_check\": 9}").unwrap();
        assert_eq!(State::load(&folder).unwrap().last_check, 9);
        fs::write(&file, "{\"last_ch").unwrap();
        assert_eq!(State::load(&folder).unwrap().last_check, 0);
        fs::remove_dir_all(&folder).unwrap();
    }
}
