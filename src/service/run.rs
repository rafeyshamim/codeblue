//! `codeblue run`: check, decide, send; again and again.

use std::{
    fs::{self, File},
    path::Path,
    thread,
    time::Instant,
};

use anyhow::{Context, Result, bail};

use crate::{
    alerts::{
        Notice, mute,
        rules::Now,
        state::{self, State},
    },
    checks::{Checker, Level, Reading, processes::Processes},
    config::Config,
    email::{
        message,
        smtp::{Mailer, password_file},
    },
    output::format::{local, now},
};

/// The state is saved at every change, and at least this often (seconds).
const SAVE_EVERY: u64 = 300;

pub fn run(config: &Config, config_path: &Path) -> Result<()> {
    let folder = state::folder()?;
    let mailer = Mailer::new(config, &password_file(config_path))?;
    let _lock = lock(&folder)?;
    let mut watcher = Watcher {
        config,
        mailer,
        server: crate::server_name(config),
        state: State::load(&folder)?,
        folder: &folder,
        checker: Checker::default(),
        processes: Processes::default(),
        saved_at: 0,
    };
    watcher.processes.measure(); // the first values to compare with
    println!("codeblue watches {} every {} s", watcher.server, config.interval.as_secs());
    loop {
        let started = Instant::now();
        watcher.round();
        thread::sleep(config.interval.saturating_sub(started.elapsed()));
    }
}

/// Two services would send every email twice. The lock ends with the program.
fn lock(folder: &Path) -> Result<File> {
    state::write_private(&folder.join("folder"), "").ok(); // makes the folder
    let path = folder.join("lock");
    let file = File::create(&path).with_context(|| format!("could not use {}", path.display()))?;
    match file.try_lock() {
        Ok(()) => Ok(file),
        Err(fs::TryLockError::WouldBlock) => bail!("codeblue is already running"),
        Err(fs::TryLockError::Error(error)) => Err(error).context("could not lock"),
    }
}

struct Watcher<'a> {
    config: &'a Config,
    mailer: Mailer,
    server: String,
    state: State,
    folder: &'a Path,
    checker: Checker,
    processes: Processes,
    saved_at: u64,
}

impl Watcher<'_> {
    fn round(&mut self) {
        let readings = self.checker.run(self.config);
        let processes = self.processes.measure();
        let wall = now();
        let muted = mute::until(self.folder, wall).is_some();
        let clock = local(wall);
        let quiet = self.config.alerts.quiet.contains((clock.tm_hour * 60 + clock.tm_min) as u32);
        let may_tell = |level| !muted && (level == Level::Critical || !quiet);

        let times = Now { steady: Instant::now(), wall };
        let notices = self.state.rules.step(&readings, times, &self.config.alerts, may_tell);
        let mut changed = !notices.is_empty();
        for notice in &notices {
            log(notice);
        }
        self.state.outbox.add(notices);
        if !muted && self.state.outbox.ready(wall, self.config.alerts.max_per_hour) {
            self.send(&readings, &processes, wall);
            changed = true;
        }

        self.state.last_check = wall;
        if changed || wall.abs_diff(self.saved_at) >= SAVE_EVERY {
            // A full disk is a reason to send emails, not to stop.
            match self.state.save(self.folder) {
                Ok(()) => self.saved_at = wall,
                Err(error) => eprintln!("codeblue: {error:#}"),
            }
        }
    }

    fn send(
        &mut self,
        readings: &[Reading],
        processes: &[crate::checks::processes::Process],
        wall: u64,
    ) {
        let waiting = &self.state.outbox.waiting;
        let email = message::alert(&self.server, waiting, readings, processes);
        match self.mailer.send(&email) {
            Ok(()) => {
                println!("email sent: {}", email.subject);
                self.state.outbox.sent(wall);
            }
            Err(error) => {
                eprintln!("codeblue: {error:#}");
                self.state.outbox.failed(wall, format!("{error:#}"));
            }
        }
    }
}

fn log(notice: &Notice) {
    println!("{:?}: {} ({})", notice.kind, notice.title, notice.detail);
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::email::smtp::tests::{fake_server, settings};

    /// Real checks, real rules and a real (local) mail server.
    #[test]
    fn a_full_disk_sends_one_email_and_a_mute_none() {
        let (port, emails) = fake_server("250 ok");
        let text = format!(
            "[disk]\nwarning = 0.0001\ncritical = 0.0002\nfor = \"0s\"\n{}",
            settings(port)
        );
        let config = Config::parse(&text).unwrap();
        let folder = std::env::temp_dir().join(format!("codeblue-run-{}", std::process::id()));
        let mut watcher = Watcher {
            config: &config,
            mailer: Mailer::new(&config, Path::new("/none")).unwrap(),
            server: "web".into(),
            state: State::default(),
            folder: &folder,
            checker: Checker::default(),
            processes: Processes::default(),
            saved_at: 0,
        };
        let muted_until = folder.join("muted-until");
        state::write_private(&muted_until, &(now() + 100).to_string()).unwrap();
        watcher.round();
        assert!(emails.try_recv().is_err());
        fs::remove_file(&muted_until).unwrap();
        watcher.round();
        let email = emails.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(email.contains("Subject: [CRITICAL] web: Disk /"), "{email}");
        // A restart: the state comes from the file.
        watcher.state = State::load(&folder).unwrap();
        watcher.round();
        assert!(emails.try_recv().is_err());
        let _first = lock(&folder).unwrap();
        assert!(lock(&folder).is_err());
        fs::remove_dir_all(&folder).unwrap();
    }
}
