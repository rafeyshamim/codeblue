//! codeblue: server health in your terminal.
//!
//! This file only reads the command line. The work is in:
//! `config` (your limits), `checks` (reading the server), `output` (table and
//! JSON), `ui` (the live view).

mod checks;
mod config;
mod output;
mod ui;

use std::{
    env, fs,
    io::{self, IsTerminal, Write},
    path::PathBuf,
    process::ExitCode,
};

use anyhow::{Context, Result, bail};

use checks::Level;
use config::Config;
use output::Snapshot;

const HELP: &str = "\
codeblue — server health in your terminal

USAGE:
    codeblue                 live view (press ? for the keys)
    codeblue check           check this server once
    codeblue check --json    the same, for scripts
    codeblue config          create or check your settings file

OPTIONS:
    --config <file>    use another settings file
    -h, --help         show this help
    -V, --version      show the version

EXIT CODES of `check`:
    0 ok    1 warning    2 critical    3 unknown, or codeblue failed
";

/// Exit code when codeblue itself fails, so it is not mistaken for a level.
const FAILED: u8 = 3;

fn main() -> ExitCode {
    match run(env::args().skip(1).collect()) {
        Ok(code) => ExitCode::from(code),
        Err(error) => {
            eprintln!("codeblue: {error:#}");
            ExitCode::from(FAILED)
        }
    }
}

fn run(args: Vec<String>) -> Result<u8> {
    let (mut command, mut json, mut path) = (None, false, None);
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-h" | "--help" | "help" => return print(HELP).map(|()| 0),
            "-V" | "--version" => {
                return print(concat!("codeblue ", env!("CARGO_PKG_VERSION"), "\n")).map(|()| 0);
            }
            "--json" => json = true,
            "--config" => {
                path = Some(PathBuf::from(args.next().context("--config needs a file name")?));
            }
            _ if arg.starts_with('-') => bail!("unknown option `{arg}` (see `codeblue --help`)"),
            _ if command.is_some() => bail!("unexpected `{arg}` (see `codeblue --help`)"),
            _ => command = Some(arg),
        }
    }
    match command.as_deref() {
        None if json => bail!("--json only works with `check`"),
        None => ui::run(load(path)?).map(|()| 0),
        Some("check") => check(&load(path)?, json),
        Some("config") if json => bail!("--json only works with `check`"),
        Some("config") => {
            let path = path.map_or_else(config::default_path, Ok)?;
            let created = config::create_default(&path)?;
            Config::load(&path)?;
            let state = if created { "Created" } else { "It is valid:" };
            print(&format!("{state} {}\n", path.display())).map(|()| 0)
        }
        Some(other) => bail!("unknown command `{other}` (see `codeblue --help`)"),
    }
}

/// Loads the settings. A file named with `--config` must exist.
fn load(path: Option<PathBuf>) -> Result<Config> {
    if let Some(path) = path.as_ref().filter(|path| !path.exists()) {
        bail!("{} does not exist", path.display());
    }
    Config::load(&path.map_or_else(config::default_path, Ok)?)
}

fn check(config: &Config, json: bool) -> Result<u8> {
    let checks = checks::Checker::default().run(config);
    let level = checks::worst(&checks);
    let snapshot = Snapshot { name: server_name(config), level, uptime_seconds: uptime(), checks };
    if json {
        print(&output::json(&snapshot)?)?;
    } else {
        // https://no-color.org: any non-empty value turns colors off.
        let no_color = env::var_os("NO_COLOR").is_some_and(|value| !value.is_empty());
        print(&output::table(&snapshot, io::stdout().is_terminal() && !no_color))?;
    }
    Ok(match level {
        Level::Ok => 0,
        Level::Warning => 1,
        Level::Critical => 2,
        Level::Unknown => 3,
    })
}

/// Like `print!`, but a closed pipe (`codeblue check | head -1`) is not a crash.
fn print(text: &str) -> Result<()> {
    match io::stdout().write_all(text.as_bytes()) {
        Err(error) if error.kind() != io::ErrorKind::BrokenPipe => Err(error.into()),
        _ => Ok(()),
    }
}

/// The name from the settings, or else the host name.
fn server_name(config: &Config) -> String {
    if !config.name.is_empty() {
        return config.name.clone();
    }
    let name = fs::read_to_string("/proc/sys/kernel/hostname").unwrap_or_default();
    let name = name.trim();
    if name.is_empty() { "this server".into() } else { name.into() }
}

fn uptime() -> Option<u64> {
    let text = fs::read_to_string("/proc/uptime").ok()?;
    text.split('.').next()?.parse().ok()
}
