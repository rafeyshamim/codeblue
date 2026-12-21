//! Your own checks: any program. Its exit code is the level (0 ok, 1 warning,
//! 2 critical, like Nagios plugins), its first line of output is the detail.

use std::{
    io::{self, Read},
    os::unix::process::CommandExt,
    process::{Command, Stdio},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

use anyhow::{Context, Result, bail};

use super::{Level, Reading, state};
use crate::{config::Own, output::format::clean};

/// Output that is kept. The rest is read and thrown away.
const KEEP: u64 = 16 * 1024;

pub fn measure(config: &Own) -> Reading {
    let (level, detail) = match output(&config.run, *config.timeout) {
        Ok((code, text)) => {
            let line: String = text.lines().next().unwrap_or_default().chars().take(200).collect();
            let level = match code {
                Some(0) => Level::Ok,
                Some(1) => Level::Warning,
                Some(2) => Level::Critical,
                _ => Level::Unknown,
            };
            let code =
                code.map_or("stopped by a signal".into(), |code| format!("exit code {code}"));
            (level, if line.is_empty() { code } else { clean(&line) })
        }
        Err(error) => (Level::Unknown, format!("{error:#}")),
    };
    state(&format!("command:{}", config.name), &config.name, *config.hold, level, detail)
}

/// Runs a program without a shell. Returns its exit code and output. After
/// `timeout` it is ended, together with everything it started.
pub fn output(words: &[String], timeout: Duration) -> Result<(Option<i32>, String)> {
    let (program, arguments) = words.split_first().context("no program given")?;
    let mut child = Command::new(program)
        .args(arguments)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn()
        .with_context(|| format!("could not run {program}"))?;
    let mut pipe = child.stdout.take().context("no output")?;
    let (sender, text) = mpsc::channel();
    thread::spawn(move || {
        let mut bytes = Vec::new();
        let _ = pipe.by_ref().take(KEEP).read_to_end(&mut bytes);
        let _ = sender.send(String::from_utf8_lossy(&bytes).into_owned());
        // A program that writes more must not get stuck.
        let _ = io::copy(&mut pipe, &mut io::sink());
    });
    let start = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if start.elapsed() >= timeout {
            // SAFETY: plain call; the negative number means the whole group.
            unsafe { libc::kill(-(child.id() as i32), libc::SIGKILL) };
            child.wait()?;
            bail!("no answer after {} s", timeout.as_secs());
        }
        thread::sleep(Duration::from_millis(10));
    };
    // Something it left running may keep the pipe open: do not wait for that.
    let text = text.recv_timeout(Duration::from_secs(1)).unwrap_or_default();
    Ok((status.code(), text))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::span::Span;

    fn run(script: &str) -> Reading {
        let run = ["sh", "-c", script].map(String::from).to_vec();
        let (timeout, hold) = (Span(Duration::from_secs(1)), Span(Duration::ZERO));
        measure(&Own { name: "mine".into(), run, timeout, hold })
    }

    #[test]
    fn exit_codes_and_output() {
        for (code, level) in
            [(0, Level::Ok), (1, Level::Warning), (2, Level::Critical), (3, Level::Unknown)]
        {
            let reading = run(&format!("echo 'queue: 5'; echo more; exit {code}"));
            assert_eq!((reading.level, reading.detail.as_str()), (level, "queue: 5"));
        }
        assert_eq!(run("exit 2").detail, "exit code 2");
        // More output than is kept must not block or fail.
        assert_eq!(run("head -c 300000 /dev/zero | tr '\\0' x").level, Level::Ok);
    }

    #[test]
    fn a_stuck_program_is_ended() {
        let start = Instant::now();
        let reading = run("sleep 30 & sleep 30");
        assert_eq!(
            (reading.level, reading.detail.as_str()),
            (Level::Unknown, "no answer after 1 s")
        );
        assert!(start.elapsed() < Duration::from_secs(5));
        let missing = output(&["/no/such".into()], Duration::from_secs(1)).unwrap_err();
        assert!(missing.to_string().contains("could not run /no/such"));
    }
}
