//! `codeblue init`: asks a few questions and writes the settings.

use std::{
    fs,
    io::{self, IsTerminal, Write},
    path::Path,
    sync::OnceLock,
};

use anyhow::{Context, Result, bail};
use toml::Table;

use crate::{
    alerts::state::write_private,
    config::{self, Config},
    email::smtp::password_file,
};

pub fn init(path: &Path) -> Result<()> {
    if !io::stdin().is_terminal() {
        bail!("`codeblue init` asks questions: run it in a terminal");
    }
    config::create_default(path)?;
    let mut text = fs::read_to_string(path)?;
    let old = Config::load(path)?;
    println!("Press Enter to keep the value in [brackets].\n");

    let email = loop {
        let email = ask("Your email address", old.email.to.first().map_or("", String::as_str))?;
        if email.parse::<lettre::message::Mailbox>().is_ok() && email.contains('@') {
            break email;
        }
        println!("  That is not an email address.");
    };
    let username = if old.email.username.is_empty() { &email } else { &old.email.username };
    let username = ask("Send from this account", username)?;
    let guess = match username.rsplit('@').next() {
        _ if old.email.username == username => old.email.host.as_str(),
        Some("outlook.com" | "hotmail.com" | "live.com") => {
            bail!("Outlook does not allow app passwords any more: please send from another account")
        }
        Some("gmail.com") => "smtp.gmail.com",
        Some("yahoo.com") => "smtp.mail.yahoo.com",
        Some("icloud.com" | "me.com") => "smtp.mail.me.com",
        _ => old.email.host.as_str(),
    };
    let host = ask("Mail server", guess)?;
    let (port, security) = if host == "smtp.mail.me.com" {
        (587, "starttls")
    } else if host == old.email.host {
        (old.email.port, "")
    } else {
        (465, "tls")
    };
    let cpu = ask_limit("CPU is critical at (percent)", old.cpu.critical)?;
    let memory = ask_limit("Memory is critical at (percent)", old.memory.critical)?;
    let disk = ask_limit("Disk is critical at (percent)", old.disk.critical)?;

    let quote = |text: &str| toml::Value::from(text).to_string();
    // Only the first receiver is asked for: the others stay.
    let mut to = old.email.to.clone();
    to.splice(..to.len().min(1), [email]);
    if to != old.email.to {
        let list: Vec<String> = to.iter().map(|to| quote(to)).collect();
        set(&mut text, "email", "to", &format!("[{}]", list.join(", ")));
    }
    set(&mut text, "email", "username", &quote(&username));
    set(&mut text, "email", "host", &quote(&host));
    set(&mut text, "email", "port", &port.to_string());
    if !security.is_empty() {
        set(&mut text, "email", "security", &quote(security));
    }
    for (section, critical, warning) in [
        ("cpu", cpu, old.cpu.warning),
        ("memory", memory, old.memory.warning),
        ("disk", disk, old.disk.warning),
    ] {
        set(&mut text, section, "critical", &critical.to_string());
        if warning >= critical {
            // Keep the warning below the new limit. A very small one is not rounded.
            let lower = critical * 0.85;
            let warning = if lower.round() < critical { lower.round() } else { lower };
            set(&mut text, section, "warning", &warning.to_string());
        }
    }
    Config::parse(&text).context("these answers do not fit together")?;

    let password_file = password_file(path);
    if host.ends_with("gmail.com") {
        println!(
            "\nGmail needs an app password, not your normal one:\n  \
             1. Turn on 2-step verification: https://myaccount.google.com/security\n  \
             2. Make an app password: https://myaccount.google.com/apppasswords"
        );
    }
    let keep = if password_file.exists() { " [keep the saved one]" } else { "" };
    let password = ask_hidden(&format!("Password (it stays hidden){keep}: "))?;
    if !password.is_empty() {
        write_private(&password_file, &(password + "\n"))?;
    }
    write_private(path, &text)?;
    println!("\nSaved {}\nNext: codeblue test-mail", path.display());
    Ok(())
}

fn ask(question: &str, default: &str) -> Result<String> {
    print!(
        "{question}{}: ",
        if default.is_empty() { String::new() } else { format!(" [{default}]") }
    );
    io::stdout().flush()?;
    let answer = read_line()?;
    match (answer.as_str(), default) {
        ("", "") => bail!("an answer is needed"),
        ("", _) => Ok(default.into()),
        _ => Ok(answer),
    }
}

fn ask_limit(question: &str, default: f64) -> Result<f64> {
    loop {
        match ask(question, &default.to_string())?.trim_end_matches('%').trim().parse::<f64>() {
            Ok(number) if (1.0..=100.0).contains(&number) => return Ok(number),
            _ => println!("  Please write a number from 1 to 100."),
        }
    }
}

fn read_line() -> Result<String> {
    let mut line = String::new();
    if io::stdin().read_line(&mut line)? == 0 {
        bail!("stopped, nothing was changed");
    }
    Ok(line.trim().to_string())
}

/// The terminal as it was before the password question.
static TERMINAL: OnceLock<libc::termios> = OnceLock::new();

/// Ctrl+C at the password question: the terminal must show what you type again.
extern "C" fn restore_and_end(signal: libc::c_int) {
    // SAFETY: all three calls are allowed in a signal handler.
    unsafe {
        if let Some(terminal) = TERMINAL.get() {
            libc::tcsetattr(0, libc::TCSANOW, terminal);
        }
        libc::signal(signal, libc::SIG_DFL);
        libc::raise(signal);
    }
}

/// Reads a line without showing it.
fn ask_hidden(question: &str) -> Result<String> {
    print!("{question}");
    io::stdout().flush()?;
    // SAFETY: `terminal` is plain data and filled in by `tcgetattr` before use.
    let mut terminal: libc::termios = unsafe { std::mem::zeroed() };
    // SAFETY: descriptor 0 is a terminal (checked in `init`).
    if unsafe { libc::tcgetattr(0, &mut terminal) } != 0 {
        bail!("could not hide the password");
    }
    let _ = TERMINAL.set(terminal);
    let restore = restore_and_end as extern "C" fn(libc::c_int) as libc::sighandler_t;
    for signal in [libc::SIGINT, libc::SIGQUIT, libc::SIGTERM] {
        // SAFETY: the handler has the right type and only makes allowed calls.
        unsafe { libc::signal(signal, restore) };
    }
    let hidden = libc::termios { c_lflag: terminal.c_lflag & !libc::ECHO, ..terminal };
    // SAFETY: as above.
    if unsafe { libc::tcsetattr(0, libc::TCSAFLUSH, &hidden) } != 0 {
        bail!("could not hide the password");
    }
    let answer = read_line();
    // SAFETY: as above; puts the old settings back.
    unsafe { libc::tcsetattr(0, libc::TCSAFLUSH, &terminal) };
    println!();
    answer
}

/// Changes `key` in `[section]`, and keeps all your other lines and comments.
fn set(text: &mut String, section: &str, key: &str, value: &str) {
    let mut lines: Vec<String> = text.lines().map(String::from).collect();
    let heading = format!("[{section}]");
    let Some(start) = lines.iter().position(|line| line.trim_start().starts_with(&heading)) else {
        lines.extend([String::new(), heading, format!("{key} = {value}")]);
        *text = lines.join("\n") + "\n";
        return;
    };
    let is_key = |line: &String| line.split_once('=').is_some_and(|(name, _)| name.trim() == key);
    let end = lines[start + 1..]
        .iter()
        .position(|line| line.trim_start().starts_with('['))
        .map_or(lines.len(), |length| start + 1 + length);
    match lines[start + 1..end].iter().position(is_key) {
        Some(found) => {
            let first = start + 1 + found;
            // A list may go over several lines.
            let whole = |last: &usize| lines[first..=*last].join("\n").parse::<Table>().is_ok();
            let last = (first..end).find(whole).unwrap_or(first);
            lines.drain(first..last); // the comment to keep is in the last one
            let line = &mut lines[first];
            // Keep a comment after the value (not a `#` inside quotes).
            let comment =
                line.rfind(" #").filter(|at| line[*at..].matches('"').count().is_multiple_of(2));
            let comment = comment.map_or(String::new(), |at| format!("  {}", line[at..].trim()));
            *line = format!("{key} = {value}{comment}");
        }
        None => lines.insert(start + 1, format!("{key} = {value}")),
    }
    *text = lines.join("\n") + "\n";
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changes_one_line() {
        let mut text =
            "[cpu] # x\nwarning = 5\ncritical = 90 # hot\n\n[disk]\ncritical = 1\n".into();
        set(&mut text, "cpu", "critical", "80");
        set(&mut text, "disk", "warning", "3");
        set(&mut text, "email", "to", "[\"a#b\"]");
        assert_eq!(
            text,
            "[cpu] # x\nwarning = 5\ncritical = 80  # hot\n\n[disk]\nwarning = 3\ncritical = 1\n\n\
             [email]\nto = [\"a#b\"]\n"
        );
    }

    #[test]
    fn replaces_a_list_over_several_lines() {
        let mut text =
            "[email]\nto = [\n    \"a\",  # me\n    \"b\",\n] # both\nport = 25\n".into();
        set(&mut text, "email", "to", "[\"c\"]");
        assert_eq!(text, "[email]\nto = [\"c\"]  # both\nport = 25\n");
    }

    #[test]
    fn the_default_file_stays_valid() {
        let mut text = config::DEFAULT_FILE.to_string();
        set(&mut text, "email", "to", "[\"me@example.com\"]");
        set(&mut text, "disk", "critical", "85");
        let config = Config::parse(&text).unwrap();
        assert_eq!(config.email.to, ["me@example.com"]);
        assert_eq!((config.disk.critical, config.cpu.critical), (85.0, 90.0));
        assert_eq!(text.lines().count(), config::DEFAULT_FILE.lines().count());
    }
}
