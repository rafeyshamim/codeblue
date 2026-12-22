//! Your settings: `~/.config/codeblue/config.toml`.
//!
//! `default.toml` holds every setting with its default. Your file is laid over
//! it, so you only need the lines you want to change. A new setting is one line
//! in `default.toml` plus one field here.

pub mod span;
pub mod theme;

use std::{
    fs, io,
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    time::Duration,
};

use anyhow::{Context, Result, bail};
use serde::Deserialize;
use toml::Table;

use span::{Quiet, Span};
use theme::Theme;

/// Also written to disk by `codeblue config`.
pub const DEFAULT_FILE: &str = include_str!("default.toml");

/// The limits of a check.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Limits {
    pub warning: f64,
    pub critical: f64,
    /// `for`: how long it must stay bad before an email.
    #[serde(rename = "for")]
    pub hold: Span,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Disk {
    pub paths: Vec<String>,
    pub warning: f64,
    pub critical: f64,
    #[serde(rename = "for")]
    pub hold: Span,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Temperature {
    pub enabled: bool,
    pub warning: f64,
    pub critical: f64,
    #[serde(rename = "for")]
    pub hold: Span,
}

/// Limits where less is worse.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Days {
    pub warning: f64,
    pub critical: f64,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Services {
    pub names: Vec<String>,
    #[serde(rename = "for")]
    pub hold: Span,
}

/// A website: `[[url]]`.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Url {
    pub address: String,
    #[serde(default = "status")]
    pub status: u16,
    #[serde(default = "seconds::<10>")]
    pub timeout: Span,
    #[serde(rename = "for", default = "seconds::<120>")]
    pub hold: Span,
}

/// A port: `[[tcp]]`.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Tcp {
    pub address: String,
    #[serde(default = "seconds::<5>")]
    pub timeout: Span,
    #[serde(rename = "for", default = "seconds::<120>")]
    pub hold: Span,
}

/// Your own check: `[[command]]`.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Own {
    pub name: String,
    pub run: Vec<String>,
    #[serde(default = "seconds::<30>")]
    pub timeout: Span,
    #[serde(rename = "for", default = "seconds::<0>")]
    pub hold: Span,
}

fn status() -> u16 {
    200
}

fn seconds<const SECONDS: u64>() -> Span {
    Span(Duration::from_secs(SECONDS))
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Heartbeat {
    pub url: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Schedule {
    Off,
    Daily,
    Weekly,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Report {
    pub schedule: Schedule,
    pub time: String,
}

impl Report {
    /// The time as minutes since midnight. Checked in [`Config::validate`].
    pub fn minute(&self) -> u32 {
        span::parse_clock(&self.time).unwrap_or(0)
    }
}

/// When to send an email.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Alerts {
    pub send_warnings: bool,
    pub send_recovery: bool,
    /// Percent of the limit.
    pub recover_margin: f64,
    pub restart: bool,
    pub repeat_every: Span,
    pub max_per_hour: usize,
    pub quiet: Quiet,
}

#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Security {
    Tls,
    StartTls,
    None,
}

/// How to send an email.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Email {
    pub to: Vec<String>,
    pub username: String,
    pub from: String,
    pub host: String,
    pub port: u16,
    pub security: Security,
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
    pub interval: Span,
    pub cpu: Limits,
    pub memory: Limits,
    pub swap: Limits,
    pub load: Limits,
    pub disk: Disk,
    pub temperature: Temperature,
    pub services: Services,
    pub certificate: Days,
    pub disk_full: Days,
    // Lists have no line in `default.toml`: `url = []` there and `[[url]]`
    // below it in the same file would be a mistake in TOML.
    #[serde(default)]
    pub url: Vec<Url>,
    #[serde(default)]
    pub tcp: Vec<Tcp>,
    #[serde(default)]
    pub command: Vec<Own>,
    pub heartbeat: Heartbeat,
    pub alerts: Alerts,
    pub email: Email,
    pub report: Report,
    pub ui: Ui,
    pub theme: Theme,
}

impl Disk {
    pub fn limits(&self) -> Limits {
        Limits { warning: self.warning, critical: self.critical, hold: self.hold }
    }
}

impl Temperature {
    pub fn limits(&self) -> Limits {
        Limits { warning: self.warning, critical: self.critical, hold: self.hold }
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
            let Limits { warning, critical, hold } = limits;
            // Written so that `nan` (valid TOML) fails too.
            if !(warning > 0.0 && critical <= max) {
                bail!("[{section}]: limits must be above 0 and at most {max}");
            }
            if warning >= critical {
                bail!("[{section}]: warning ({warning}) must be below critical ({critical})");
            }
            if *hold > Duration::from_secs(86400) {
                bail!("[{section}] for: at most \"1d\"");
            }
        }
        self.validate_lists()?;
        for (section, days) in [("certificate", self.certificate), ("disk_full", self.disk_full)] {
            if !(days.critical >= 0.0 && days.warning > days.critical && days.warning < 365.0) {
                bail!("[{section}]: critical must be 0 or more, and warning above it (days)");
            }
        }
        if span::parse_clock(&self.report.time).is_none() {
            bail!("[report] time: write it like \"09:00\"");
        }
        if !(5..=3600).contains(&self.interval.as_secs()) {
            bail!("interval: must be \"5s\" to \"1h\"");
        }
        if !(0.0..=50.0).contains(&self.alerts.recover_margin) {
            bail!("[alerts] recover_margin: must be 0 to 50");
        }
        if self.alerts.max_per_hour == 0 {
            bail!("[alerts] max_per_hour: must be at least 1");
        }
        let local = ["localhost", "127.0.0.1", "::1"].contains(&self.email.host.as_str());
        if self.email.security == Security::None && !local {
            bail!("[email] security = \"none\" is only allowed for a mail server on this machine");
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

impl Config {
    fn validate_lists(&self) -> Result<()> {
        let is_web = |text: &str| text.starts_with("https://") || text.starts_with("http://");
        let odd = |text: &str| text.chars().any(|c| c.is_control() || c == ' ');
        for name in &self.services.names {
            if name.is_empty() || odd(name) {
                bail!("[services] names: \"{}\" is not a service name", name.escape_debug());
            }
        }
        for url in self.url.iter().map(|url| &url.address) {
            if !is_web(url) || odd(url) {
                bail!("[[url]] address: must start with https:// or http://");
            }
        }
        if !self.heartbeat.url.is_empty() && !is_web(&self.heartbeat.url) {
            bail!("[heartbeat] url: must start with https:// or http://");
        }
        for address in self.tcp.iter().map(|tcp| &tcp.address) {
            let port = address.rsplit_once(':').and_then(|(_, port)| port.parse::<u16>().ok());
            if port.is_none() || odd(address) {
                bail!("[[tcp]] address: write it like \"10.0.0.5:5432\"");
            }
        }
        for own in &self.command {
            if own.name.is_empty() || own.name.chars().any(char::is_control) || own.run.is_empty() {
                bail!("[[command]]: needs a name and a program in `run`");
            }
        }
        let timeouts = (self.url.iter().map(|url| url.timeout))
            .chain(self.tcp.iter().map(|tcp| tcp.timeout))
            .chain(self.command.iter().map(|own| own.timeout));
        for timeout in timeouts {
            if !(1..=120).contains(&timeout.as_secs()) {
                bail!("timeout: must be \"1s\" to \"2m\"");
            }
        }
        // Two checks with one name would mix up their alerts.
        let mut names: Vec<&String> = (self.url.iter().map(|url| &url.address))
            .chain(self.tcp.iter().map(|tcp| &tcp.address))
            .chain(self.command.iter().map(|own| &own.name))
            .collect();
        names.sort();
        if let Some(twice) = names.windows(2).find(|pair| pair[0] == pair[1]) {
            bail!("\"{}\" is there twice", twice[0]);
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
/// For root: `/etc/codeblue/config.toml`.
pub fn default_path() -> Result<PathBuf> {
    if is_root() {
        return Ok(PathBuf::from("/etc/codeblue/config.toml"));
    }
    let folder = home_folder("XDG_CONFIG_HOME", ".config").context("use --config <file>")?;
    Ok(folder.join("codeblue/config.toml"))
}

/// Root has its own places: `sudo` may keep the HOME of the user, and root must
/// never use files that the user can change.
pub fn is_root() -> bool {
    // SAFETY: plain call without arguments.
    unsafe { libc::geteuid() == 0 }
}

/// The folder in `variable`, or else `fallback` in your home folder.
pub fn home_folder(variable: &str, fallback: &str) -> Result<PathBuf> {
    let absolute = |name| std::env::var_os(name).map(PathBuf::from).filter(|p| p.is_absolute());
    absolute(variable)
        .or_else(|| absolute("HOME").map(|home| home.join(fallback)))
        .context("HOME is not set")
}

/// Writes the default file if there is none yet. Returns `true` if it was created.
pub fn create_default(path: &Path) -> Result<bool> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)
            .with_context(|| format!("could not create {}", folder.display()))?;
    }
    // `create_new` never overwrites an existing file. Only you may read it:
    // addresses in it can hold secrets.
    match fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(path) {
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
        assert_eq!((config.cpu.warning, config.cpu.critical), (75.0, 95.0));
        assert_eq!(config.cpu.hold.as_secs(), 300);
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
            ("[[url]]\naddress = \"example.com\"", "https://"),
            ("[[url]]\naddress = \"https://a.b\"\ntimeout = \"0s\"", "timeout"),
            ("[[tcp]]\naddress = \"db\"", "10.0.0.5:5432"),
            ("[[tcp]]\naddress = \"a:1\"\n[[tcp]]\naddress = \"a:1\"", "twice"),
            ("[[command]]\nname = \"x\"\nrun = []", "program"),
            ("[services]\nnames = [\"a b\"]", "service name"),
            ("[certificate]\nwarning = 3", "warning above"),
            ("[report]\ntime = \"9\"", "09:00"),
            ("interval = \"1s\"", "\"5s\" to"),
            ("[cpu]\nfor = \"5 minutes\"", "\"5m\""),
            ("[cpu]\nfor = \"2d\"", "at most"),
            ("[alerts]\nquiet = \"25:00-07:00\"", "23:00-07:00"),
            ("[email]\nsecurity = \"none\"", "on this machine"),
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
