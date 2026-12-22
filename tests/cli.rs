//! The finished program, used like a person uses it: in an empty home folder, in
//! a terminal, and with an imitated `systemctl` that is found first.

use std::{
    fs::{self, File},
    io::{Read, Write},
    os::{
        fd::{AsRawFd, FromRawFd},
        unix::{
            fs::PermissionsExt,
            process::{CommandExt, ExitStatusExt},
        },
    },
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::mpsc::{self, Receiver},
    thread,
    time::Duration,
};

/// An empty home folder. `None` for root: root always uses `/etc/codeblue`.
fn home(name: &str) -> Option<PathBuf> {
    // SAFETY: plain call without arguments.
    if unsafe { libc::geteuid() } == 0 {
        return None;
    }
    let home = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = fs::remove_dir_all(&home);
    fs::create_dir_all(home.join(".config/codeblue")).unwrap();
    fs::create_dir_all(home.join("bin")).unwrap();
    Some(home)
}

fn settings(home: &Path) -> PathBuf {
    home.join(".config/codeblue/config.toml")
}

fn codeblue(home: &Path, words: &[&str]) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_codeblue"));
    let path = format!("{}:/usr/bin:/bin", home.join("bin").display());
    command.args(words).env_clear().env("HOME", home).env("PATH", path);
    command
}

/// Writes programs that only imitate systemd. `is-active` starts the service for
/// one second, without the variables of the caller, and tells if it stayed on.
fn fake_systemd(home: &Path) {
    let service = home.join(".config/systemd/user/codeblue.service");
    let script = format!(
        "#!/bin/sh\necho \"$*\" >> {0}/calls\n\
         case \"$*\" in *is-active*) ;; *) exit 0 ;; esac\n\
         start=$(sed -n 's/^ExecStart=//p' {1})\n\
         env -i HOME={0} PATH=/usr/bin:/bin timeout 1 sh -c \"exec $start\" >/dev/null 2>&1\n\
         [ $? = 124 ]\n",
        home.display(),
        service.display()
    );
    for (name, text) in [("systemctl", script.as_str()), ("loginctl", "#!/bin/sh\nexit 0\n")] {
        let file = home.join("bin").join(name);
        fs::write(&file, text).unwrap();
        fs::set_permissions(&file, fs::Permissions::from_mode(0o755)).unwrap();
    }
}

fn rights(path: &Path) -> u32 {
    fs::metadata(path).unwrap().permissions().mode() & 0o777
}

/// (worked, everything it printed)
fn output(command: &mut Command) -> (bool, String) {
    let output = command.stdin(Stdio::null()).output().unwrap();
    let text = [output.stdout, output.stderr].concat();
    (output.status.success(), String::from_utf8(text).unwrap())
}

/// `codeblue init` in a terminal of its own.
struct Init {
    child: Child,
    keyboard: File,
    screen: Receiver<Vec<u8>>,
    seen: String,
}

impl Init {
    fn start(home: &Path) -> Self {
        let (mut ours, mut theirs) = (0, 0);
        let none = std::ptr::null_mut();
        // SAFETY: both numbers are valid places to write to, the rest may be null.
        let opened =
            unsafe { libc::openpty(&mut ours, &mut theirs, none, none.cast(), none.cast()) };
        assert_eq!(opened, 0);
        // SAFETY: `openpty` just opened both, nobody else uses them.
        let (keyboard, terminal) = unsafe { (File::from_raw_fd(ours), File::from_raw_fd(theirs)) };
        let mut command = codeblue(home, &["init"]);
        command.stdin(terminal.try_clone().unwrap()).stdout(terminal.try_clone().unwrap());
        command.stderr(terminal);
        // SAFETY: only calls that are allowed between fork and exec. The new
        // terminal belongs to the program, so Ctrl+C reaches it.
        unsafe {
            command.pre_exec(|| {
                libc::setsid();
                libc::ioctl(0, libc::TIOCSCTTY, 0);
                Ok(())
            })
        };
        let child = command.spawn().unwrap();
        let (sender, screen) = mpsc::channel();
        let mut output = keyboard.try_clone().unwrap();
        thread::spawn(move || {
            let mut bytes = [0; 4096];
            while let Ok(count @ 1..) = output.read(&mut bytes) {
                let _ = sender.send(bytes[..count].to_vec());
            }
        });
        Self { child, keyboard, screen, seen: String::new() }
    }

    /// Waits for the question, then types the answer.
    fn answer(&mut self, question: &str, keys: &str) {
        while !self.seen.contains(question) {
            let Ok(bytes) = self.screen.recv_timeout(Duration::from_secs(10)) else {
                panic!("no {question:?} in {}", self.seen);
            };
            self.seen += &String::from_utf8_lossy(&bytes);
        }
        self.seen.clear();
        thread::sleep(Duration::from_millis(50)); // the prompt is complete
        self.keyboard.write_all(keys.as_bytes()).unwrap();
    }

    /// All questions but the password; "" keeps the value.
    fn answer_first(&mut self, email: &str, disk: &str) {
        for (question, answer) in [
            ("Your email address", email),
            ("Send from", ""),
            ("Mail server", ""),
            ("CPU is", ""),
            ("Memory is", ""),
            ("Disk is", disk),
        ] {
            self.answer(question, &format!("{answer}\r"));
        }
    }

    fn answer_all(mut self, email: &str, disk: &str) -> bool {
        self.answer_first(email, disk);
        self.answer("Password", "new password\r");
        self.child.wait().unwrap().success()
    }

    /// Does the terminal show what is typed?
    fn echoes(&self) -> bool {
        // SAFETY: plain data, filled in by the call.
        let mut terminal: libc::termios = unsafe { std::mem::zeroed() };
        // SAFETY: the file is the terminal and `terminal` is valid.
        assert_eq!(unsafe { libc::tcgetattr(self.keyboard.as_raw_fd(), &mut terminal) }, 0);
        terminal.c_lflag & libc::ECHO != 0
    }
}

#[test]
fn init_again_keeps_all_receivers() {
    let Some(home) = home("init-again") else { return };
    let file = settings(&home);
    let email = "username = \"me@example.com\"\nhost = \"smtp.example.com\"\n";
    let old = format!("[email]\nto = [\"me@example.com\", \"team@example.com\"] # both\n{email}");
    fs::write(&file, &old).unwrap();
    assert!(Init::start(&home).answer_all("", ""));
    let text = fs::read_to_string(&file).unwrap();
    assert!(text.contains("\nto = [\"me@example.com\", \"team@example.com\"] # both\n"), "{text}");
    assert!(Init::start(&home).answer_all("new@example.com", ""));
    let text = fs::read_to_string(&file).unwrap();
    assert!(text.contains("to = [\"new@example.com\", \"team@example.com\"]  # both\n"), "{text}");
}

#[test]
fn install_tells_if_the_service_does_not_stay_on() {
    let Some(home) = home("install") else { return };
    fake_systemd(&home);
    // Nothing is sent: port 1 has no mail server.
    let email = "[email]\nto = [\"me@example.com\"]\nusername = \"me@example.com\"\n\
                 host = \"127.0.0.1\"\nport = 1\nsecurity = \"none\"\n";
    fs::write(settings(&home), email).unwrap();
    // The service does not get the variables of this terminal.
    let (worked, text) =
        output(codeblue(&home, &["install"]).env("CODEBLUE_SMTP_PASSWORD", "secret"));
    assert!(!worked && text.contains("does not see the password"), "{text}");
    assert!(!text.contains("secret") && !text.contains("now runs"), "{text}");

    let password = home.join(".config/codeblue/password");
    fs::write(&password, "secret\n").unwrap();
    fs::set_permissions(&password, fs::Permissions::from_mode(0o600)).unwrap();
    let (worked, text) = output(&mut codeblue(&home, &["install"]));
    assert!(worked && text.contains("now runs in the background"), "{text}");
    // Others must not reach the lock file.
    assert_eq!(rights(&home.join(".local/state/codeblue")), 0o700);
    let (worked, text) = output(&mut codeblue(&home, &["uninstall"]));
    assert!(worked && !home.join(".config/systemd/user/codeblue.service").exists(), "{text}");
    let calls = fs::read_to_string(home.join("calls")).unwrap();
    assert!(calls.ends_with("--user disable --now codeblue.service\n--user daemon-reload\n"));
}

#[test]
fn init_takes_a_very_low_limit() {
    // The easy way to try an alert: a disk limit that is always passed.
    for limit in ["1", "3", "50"] {
        let Some(home) = home(&format!("init-low-{limit}")) else { return };
        assert!(Init::start(&home).answer_all("me@example.com", limit), "{limit}");
        let (worked, text) = output(&mut codeblue(&home, &["config"]));
        assert!(worked, "{text}");
    }
}

#[test]
fn ctrl_c_at_the_password_gives_the_terminal_back() {
    let Some(home) = home("init-ctrl-c") else { return };
    let mut init = Init::start(&home);
    init.answer_first("me@example.com", "");
    init.answer("Password", "sec");
    assert!(!init.echoes());
    init.keyboard.write_all(b"\x03").unwrap();
    assert_eq!(init.child.wait().unwrap().signal(), Some(libc::SIGINT));
    assert!(init.echoes());
    assert!(!home.join(".config/codeblue/password").exists());
}

#[test]
fn only_you_can_read_the_settings() {
    let Some(home) = home("config") else { return };
    let (worked, text) = output(&mut codeblue(&home, &["config"]));
    assert!(worked && text.starts_with("Created "), "{text}");
    assert_eq!(rights(&settings(&home)), 0o600);
    let (worked, text) = output(&mut codeblue(&home, &["config"]));
    assert!(worked && text.starts_with("It is valid: "), "{text}");
}

#[test]
fn services_and_exit_codes() {
    let Some(home) = home("services") else { return };
    let systemctl = home.join("bin/systemctl");
    // One word per service, in the order of the settings.
    fs::write(&systemctl, "#!/bin/sh\nprintf 'active\\nfailed\\nactivating\\n'; exit 3\n").unwrap();
    fs::set_permissions(&systemctl, fs::Permissions::from_mode(0o755)).unwrap();
    let names = "[services]\nnames = [\"nginx\", \"postgresql\", \"redis\", \"cron\"]\n";
    fs::write(settings(&home), names).unwrap();
    let checked = codeblue(&home, &["check", "--json"]).output().unwrap();
    assert_eq!(checked.status.code(), Some(2));
    let json: serde_json::Value = serde_json::from_slice(&checked.stdout).unwrap();
    let levels: Vec<&str> = (json["checks"].as_array().unwrap().iter())
        .filter(|check| check["id"].as_str().unwrap().starts_with("service:"))
        .map(|check| check["level"].as_str().unwrap())
        .collect();
    assert_eq!(levels, ["ok", "critical", "warning", "unknown"]);
    assert_eq!(codeblue(&home, &["chekc"]).output().unwrap().status.code(), Some(3));
}

#[test]
fn mute_shows_in_status() {
    let Some(home) = home("mute") else { return };
    let run = |words: &[&str]| output(&mut codeblue(&home, words));
    assert!(run(&["mute", "2h"]).1.starts_with("No emails until "));
    let (worked, text) = run(&["status"]);
    assert!(worked && text.starts_with("Service     not running\nMuted       until "), "{text}");
    assert_eq!(rights(&home.join(".local/state/codeblue/muted-until")), 0o600);
    assert_eq!(run(&["unmute"]).1, "Emails are on again.\n");
    assert!(!run(&["status"]).1.contains("Muted"));
    assert!(!run(&["mute", "10s"]).0 && !run(&["mute"]).0);
}
