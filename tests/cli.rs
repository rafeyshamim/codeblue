//! The finished program, used like a person uses it: in an empty home folder, in
//! a terminal, and with an imitated `systemctl` that is found first.

use std::{
    fs::{self, File},
    io::{Read, Write},
    os::{fd::FromRawFd, unix::process::CommandExt},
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

    /// All questions in order; "" keeps the value.
    fn answer_all(mut self, email: &str, disk: &str) -> bool {
        for (question, answer) in [
            ("Your email address", email),
            ("Send from", ""),
            ("Mail server", ""),
            ("CPU is", ""),
            ("Memory is", ""),
            ("Disk is", disk),
            ("Password", "new password"),
        ] {
            self.answer(question, &format!("{answer}\r"));
        }
        self.child.wait().unwrap().success()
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
