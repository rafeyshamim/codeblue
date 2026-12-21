//! Your settings: `~/.config/codeblue/config.toml`.
//!
//! `default.toml` holds every setting with its default. Your file is laid over
//! it, so you only need the lines you want to change. A new setting is one line
//! in `default.toml` plus one field here.

pub mod theme;

use std::{
    fs, io,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, bail};
use serde::Deserialize;
use toml::Table;

use theme::Theme;

/// Also written to disk by `codeblue config`.
pub const DEFAULT_FILE: &str = include_str!("default.toml");

/// The two limits of a check.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Limits {
    pub warning: f64,
    pub critical: f64,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Disk {
    pub paths: Vec<String>,
    pub warning: f64,
    pub critical: f64,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Temperature {
    pub enabled: bool,
    pub warning: f64,
    pub critical: f64,
}

/// The live view.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Ui {
    /// Seconds between updates.
    pub refresh: f64,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub name: String,
    pub cpu: Limits,
    pub memory: Limits,
    pub swap: Limits,
    pub load: Limits,
    pub disk: Disk,
    pub temperature: Temperature,
    pub ui: Ui,
    pub theme: Theme,
}

impl Disk {
    pub fn limits(&self) -> Limits {
        Limits { warning: self.warning, critical: self.critical }
    }
}

impl Temperature {
    pub fn limits(&self) -> Limits {
        Limits { warning: self.warning, critical: self.critical }
    }
}

impl Config {
    /// Reads `path`. A missing file means "all defaults".
    pub fn load(path: &Path) -> Result<Self> {
        let text = match fs::read_to_string(path) {
            Ok(text) => text,
            Err(error) if error.kind() == io::ErrorKind::NotFound => String::new(),
            Err(error) => {
                return Err(error).with_context(|| format!("could not read {}", path.display()));
            }
        };
        Self::parse(&text).with_context(|| format!("mistake in {}", path.display()))
    }

    pub fn parse(text: &str) -> Result<Self> {
        let mut table: Table = DEFAULT_FILE.parse().expect("default.toml is valid");
        overlay(&mut table, text.parse()?);
        let config: Self = table.try_into()?;
        config.validate()?;
        Ok(config)
    }

    fn validate(&self) -> Result<()> {
        if self.name.chars().any(char::is_control) {
            bail!("name: must be plain text on one line");
        }
        let percent = 100.0;
        for (section, limits, max) in [
            ("cpu", self.cpu, percent),
            ("memory", self.memory, percent),
            ("swap", self.swap, percent),
            ("load", self.load, 1000.0),
            ("disk", self.disk.limits(), percent),
            ("temperature", self.temperature.limits(), 150.0),
        ] {
            let Limits { warning, critical } = limits;
            // Written so that `nan` (valid TOML) fails too.
            if !(warning > 0.0 && critical <= max) {
                bail!("[{section}]: limits must be above 0 and at most {max}");
            }
            if warning >= critical {
                bail!("[{section}]: warning ({warning}) must be below critical ({critical})");
            }
        }
        if !(0.5..=60.0).contains(&self.ui.refresh) {
            bail!("[ui] refresh: must be 0.5 to 60 seconds");
        }
        if let Some(path) = self.disk.paths.iter().find(|path| !path.starts_with('/')) {
            bail!("[disk] paths: \"{path}\" must start with /");
        }
        Ok(())
    }
}

/// Puts the values of `top` over `base`, section by section.
fn overlay(base: &mut Table, top: Table) {
    for (key, value) in top {
        match (base.get_mut(&key), value) {
            (Some(toml::Value::Table(base)), toml::Value::Table(top)) => overlay(base, top),
            (_, value) => {
                base.insert(key, value);
            }
        }
    }
}

/// `$XDG_CONFIG_HOME/codeblue/config.toml`, normally `~/.config/codeblue/config.toml`.
pub fn default_path() -> Result<PathBuf> {
    let absolute = |name| std::env::var_os(name).map(PathBuf::from).filter(|p| p.is_absolute());
    let folder = absolute("XDG_CONFIG_HOME")
        .or_else(|| absolute("HOME").map(|home| home.join(".config")))
        .context("HOME is not set: use --config <file>")?;
    Ok(folder.join("codeblue/config.toml"))
}

/// Writes the default file if there is none yet. Returns `true` if it was created.
pub fn create_default(path: &Path) -> Result<bool> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)
            .with_context(|| format!("could not create {}", folder.display()))?;
    }
    // `create_new` never overwrites an existing file.
    match fs::OpenOptions::new().write(true).create_new(true).open(path) {
        Ok(mut file) => {
            io::Write::write_all(&mut file, DEFAULT_FILE.as_bytes())?;
            Ok(true)
        }
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => Ok(false),
        Err(error) => Err(error).with_context(|| format!("could not create {}", path.display())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn your_file_changes_only_what_it_names() {
        let config =
            Config::parse("[cpu]\ncritical = 95\n[disk]\npaths = [\"/\", \"/home\"]").unwrap();
        assert_eq!(config.cpu, Limits { warning: 75.0, critical: 95.0 });
        assert_eq!(config.disk.paths, ["/", "/home"]);
        assert_eq!(config.disk.critical, 90.0);
        assert_eq!(config.memory, Config::parse("").unwrap().memory);
    }

    #[test]
    fn mistakes_are_reported() {
        for (text, expected) in [
            ("[cpu]\nwarning = 95", "must be below critical"),
            ("[cpu]\ncritical = 120", "at most 100"),
            ("[cpu]\nwarning = nan", "above 0"),
            ("[cpu]\ncritcal = 90", "critcal"),
            ("[cpuu]\ncritical = 90", "cpuu"),
            ("[cpu]\ncritical = \"high\"", "critical"),
            ("cpu = 5", "cpu"),
            ("[disk]\npaths = [\"home\"]", "must start with /"),
            ("name = \"a\\nb\"", "one line"),
            ("[ui]\nrefresh = 0", "0.5 to 60"),
            ("[theme]\npreset = \"pink\"", "codeblue, riff"),
            ("[theme]\naccent = \"#12\"", "unknown color \"#12\""),
            ("[theme]\nborder = \"thick\"", "thick"),
            ("[cpu", "line 1"),
        ] {
            let error = format!("{:#}", Config::parse(text).unwrap_err());
            assert!(error.contains(expected), "{text:?} gave: {error}");
        }
    }
}
