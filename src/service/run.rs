//! `codeblue run`: check, decide, send; again and again.

use std::{
    fs::{self, File},
    path::Path,
    thread,
    time::{Duration, Instant},
};

use anyhow::{Context, Result, bail};

use crate::{
    alerts::{
        Notice, mute,
        rules::Now,
        state::{self, State},
        system::System,
        trend::FAR,
    },
    checks::{
        self, Checker, Level, Reading,
        processes::{Process, Processes},
        url,
    },
    config::Config,
    email::{
        message,
        smtp::{Mailer, password_file},
    },
    output::format::{local, now},
    service::report::{self, History},
};

/// The state is saved at every change, and at least this often (seconds).
const SAVE_EVERY: u64 = 300;
const HEARTBEAT_TIMEOUT: Duration = Duration::from_secs(10);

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
    std::os::unix::fs::DirBuilderExt::mode(fs::DirBuilder::new().recursive(true), 0o700)
        .create(folder)
        .with_context(|| format!("could not create {}", folder.display()))?;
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
        let mut readings = self.checker.run(self.config);
        let processes = self.processes.measure();
        let wall = now();
        self.look_ahead(&mut readings, wall);
        let muted = mute::until(self.folder, wall).is_some();
        let clock = local(wall);
        let quiet = self.config.alerts.quiet.contains((clock.tm_hour * 60 + clock.tm_min) as u32);
        let may_tell = |level| !muted && (level == Level::Critical || !quiet);

        let times = Now { steady: Instant::now(), wall };
        let mut notices = self.state.rules.step(&readings, times, &self.config.alerts, may_tell);
        let restart = self.config.alerts.restart;
        notices.extend(self.state.system.update(System::read(), wall, restart));
        self.state.history.add(wall, &readings, &notices);
        let mut changed = !notices.is_empty();
        for notice in &notices {
            log(notice);
        }
        self.state.outbox.add(notices);
        // A restart is a warning too: it waits for the end of the quiet hours.
        let only_warnings = self.state.outbox.waiting.iter().all(|n| n.level == Level::Warning);
        let held = muted || (quiet && only_warnings);
        if !held && self.state.outbox.ready(wall, self.config.alerts.max_per_hour) {
            self.send(&readings, &processes, wall);
            changed = true;
        }
        let report = &self.config.report;
        if !muted
            && report::is_due(report.schedule, report.minute(), self.state.history.since, wall)
            && self.state.outbox.may_try(wall)
        {
            self.send_report(&readings, &processes, wall);
            changed = true;
        }
        let heartbeat = &self.config.heartbeat.url;
        if !heartbeat.is_empty() {
            // The address is a secret, so it is not in the message.
            match url::get(heartbeat, HEARTBEAT_TIMEOUT) {
                Ok(200..=299) => {}
                Ok(status) => eprintln!("codeblue: the heartbeat address answers {status}"),
                Err(_) => eprintln!("codeblue: the heartbeat address does not answer"),
            }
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

    /// Adds "full in … days" for every disk with enough history.
    fn look_ahead(&mut self, readings: &mut Vec<Reading>, wall: u64) {
        let disks: Vec<(String, String, f64)> = readings
            .iter()
            .filter(|reading| reading.id.starts_with("disk:"))
            .filter_map(|disk| Some((disk.id.clone(), disk.label.clone(), disk.value?)))
            .collect();
        for (id, label, percent) in disks {
            let trend = self.state.trends.entry(id.clone()).or_default();
            trend.add(wall, percent);
            let Some(left) = trend.days_left() else { continue };
            let detail = if left < FAR { "until it is full" } else { "not growing" };
            let (id, label) = (format!("full:{id}"), format!("{label} full"));
            readings.push(checks::days(
                &id,
                &label,
                self.config.disk_full,
                Ok((left, detail.into())),
            ));
        }
    }

    fn send_report(&mut self, readings: &[Reading], processes: &[Process], wall: u64) {
        let history = &self.state.history;
        let email = message::report(&self.server, history, wall, readings, processes);
        match self.mailer.send(&email) {
            Ok(()) => {
                println!("report sent: {}", email.subject);
                self.state.outbox.worked();
                self.state.history = History { since: wall, ..History::default() };
            }
            Err(error) => {
                eprintln!("codeblue: {error:#}");
                self.state.outbox.failed(wall, format!("{error:#}"));
            }
        }
    }

    fn send(&mut self, readings: &[Reading], processes: &[Process], wall: u64) {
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
    use super::*;
    use crate::alerts::Kind;
    use crate::email::smtp::tests::{fake_server, settings};

    #[test]
    fn a_restart_waits_for_the_end_of_the_quiet_hours() {
        let (port, emails) = fake_server("250 ok");
        // Quiet hours around the current time.
        let clock = local(now());
        let minute = (clock.tm_hour * 60 + clock.tm_min + 1440) as u32;
        let time = |minute: u32| format!("{:02}:{:02}", minute / 60 % 24, minute % 60);
        let quiet = format!("{}-{}", time(minute - 5), time(minute + 5));
        let text = format!("[alerts]\nquiet = \"{quiet}\"\n{}", settings(port));
        let config = Config::parse(&text).unwrap();
        let folder = std::env::temp_dir().join(format!("codeblue-quiet-{}", std::process::id()));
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
        let mut happens = |level, title: &str| {
            let (title, detail) = (title.to_string(), String::new());
            let notice = Notice { kind: Kind::Event, level, title, detail, at: now() };
            watcher.state.outbox.add(vec![notice]);
            watcher.round();
            emails.try_recv().ok()
        };
        assert_eq!(happens(Level::Warning, "the server was restarted"), None);
        let email = happens(Level::Critical, "memory was full").unwrap();
        assert!(email.contains("Subject: [CRITICAL] web: memory was full and 1 more"), "{email}");
        fs::remove_dir_all(&folder).unwrap();
    }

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
