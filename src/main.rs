//! codeblue: server health in your terminal.
//!
//! This file only reads the command line. The work is in:
//! `config` (your settings), `checks` (reading the server), `output` (table and
//! JSON), `ui` (the live view), `alerts` (when to send an email), `email`
//! (sending it), `service` (the background program), `setup` (`codeblue init`).

mod alerts;
mod checks;
mod config;
mod email;
mod output;
mod service;
mod setup;
mod ui;

use std::{
    env, fs,
    io::{self, IsTerminal, Write},
    path::{Path, PathBuf},
    process::ExitCode,
};

use anyhow::{Context, Result, bail};

use alerts::{mute, state::State};
use checks::{Checker, Level, processes::Processes};
use config::Config;
use email::{
    message,
    smtp::{Mailer, password_file},
};
use output::{
    Snapshot,
    format::{date_time, now},
};

const HELP: &str = "\
codeblue — server health in your terminal

USAGE:
    codeblue                 live view (press ? for the keys)
    codeblue check           check this server once
    codeblue check --json    the same, for scripts
    codeblue config          create or check your settings file

EMAIL ALERTS:
    codeblue init            set up your email and limits (asks questions)
    codeblue test-mail       send a test email
    codeblue run             keep checking and send emails
    codeblue install         do that in the background, also after a restart
    codeblue uninstall       stop and remove the background service
    codeblue report          send a report now (--print / --html: only show it)
    codeblue status          is it running? open alerts, email problems
    codeblue mute 2h         no emails for this time (30m, 2h, 1d)
    codeblue unmute          emails again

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
    // The library for encrypted connections. It can only be set once.
    let _ = checks::certificate::encryption().install_default();
    match run(env::args().skip(1).collect()) {
        Ok(code) => ExitCode::from(code),
        Err(error) => {
            eprintln!("codeblue: {error:#}");
            ExitCode::from(FAILED)
        }
    }
}

fn run(args: Vec<String>) -> Result<u8> {
    let (mut words, mut json, mut path) = (Vec::new(), false, None);
    let mut show = None;
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-h" | "--help" | "help" => return print(HELP).map(|()| 0),
            "-V" | "--version" => {
                return print(concat!("codeblue ", env!("CARGO_PKG_VERSION"), "\n")).map(|()| 0);
            }
            "--json" => json = true,
            "--print" => show = Some(false),
            "--html" => show = Some(true),
            "--config" => {
                path = Some(PathBuf::from(args.next().context("--config needs a file name")?));
            }
            _ if arg.starts_with('-') => bail!("unknown option `{arg}` (see `codeblue --help`)"),
            _ => words.push(arg),
        }
    }
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    if json && words != ["check"] {
        bail!("--json only works with `check`");
    }
    if show.is_some() && words != ["report"] {
        bail!("--print and --html only work with `report`");
    }
    let must_exist = path.is_some();
    let path = path.map_or_else(config::default_path, Ok)?;
    let load = || load(&path, must_exist);
    match words[..] {
        [] => ui::run(load()?)?,
        ["check"] => return check(&load()?, json),
        ["config"] => {
            let created = config::create_default(&path)?;
            Config::load(&path)?;
            let state = if created { "Created" } else { "It is valid:" };
            print(&format!("{state} {}\n", path.display()))?;
        }
        ["init"] => setup::init(&path)?,
        ["test-mail"] => {
            let config = load()?;
            let mailer = Mailer::new(&config, &password_file(&path))?;
            let checks = Checker::default().run(&config);
            mailer.send(&message::test(&server_name(&config), &checks))?;
            print(&format!(
                "Sent to {}. Look in the spam folder too.\n",
                config.email.to.join(", ")
            ))?;
        }
        ["run"] => service::run::run(&load()?, &path)?,
        ["install"] => service::systemd::install(&load()?, &path)?,
        ["uninstall"] => service::systemd::uninstall()?,
        ["report"] => report(&load()?, &path, show)?,
        ["status"] => print(&service::status::status()?)?,
        ["mute", time] => {
            let time = config::span::parse_span(time)
                .filter(|time| (60..=30 * 86400).contains(&time.as_secs()))
                .context("use a time from 1m to 30d, like `codeblue mute 2h`")?;
            let until = now() + time.as_secs();
            mute::set(until)?;
            print(&format!("No emails until {}.\n", date_time(until)))?;
        }
        ["mute"] => bail!("for how long? Like `codeblue mute 2h`"),
        ["unmute"] => {
            print(if mute::clear()? { "Emails are on again.\n" } else { "It was not muted.\n" })?;
        }
        [..] => bail!("unknown command `{}` (see `codeblue --help`)", words.join(" ")),
    }
    Ok(0)
}

/// Loads the settings. A file named with `--config` must exist.
fn load(path: &Path, must_exist: bool) -> Result<Config> {
    if must_exist && !path.exists() {
        bail!("{} does not exist", path.display());
    }
    Config::load(path)
}

/// `codeblue report`: the same email as the service sends, right now.
/// `show`: only print it, as text (`false`) or HTML (`true`).
fn report(config: &Config, path: &Path, show: Option<bool>) -> Result<()> {
    // Find a missing password before the checks.
    let mailer =
        if show.is_some() { None } else { Some(Mailer::new(config, &password_file(path))?) };
    let history = State::load(&alerts::state::folder()?)?.history;
    let mut processes = Processes::default();
    processes.measure();
    let checks = Checker::default().run(config);
    let email =
        message::report(&server_name(config), &history, now(), &checks, &processes.measure());
    match mailer {
        Some(mailer) => {
            mailer.send(&email)?;
            print(&format!("Sent to {}.\n", config.email.to.join(", ")))
        }
        None if show == Some(true) => print(&email.html),
        None => print(&format!("Subject: {}\n\n{}", email.subject, email.text)),
    }
}

fn check(config: &Config, json: bool) -> Result<u8> {
    let checks = Checker::default().run(config);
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
