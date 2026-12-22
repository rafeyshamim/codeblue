//! `install.sh` with a made-up release in a local folder and an empty home folder.

use std::{
    fs,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::Command,
};

fn program(file: &Path, script: &str) {
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(file, format!("#!/bin/sh\n{script}\n")).unwrap();
    fs::set_permissions(file, fs::Permissions::from_mode(0o755)).unwrap();
}

/// An empty folder with an imitated `systemctl`.
fn folder(name: &str) -> PathBuf {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = fs::remove_dir_all(&folder);
    program(&folder.join("bin/systemctl"), &format!("echo \"$*\" >> {}/calls", folder.display()));
    folder
}

/// Packs `script` as the program of a release and installs it. Returns if it
/// worked and everything that was printed.
fn install(folder: &Path, script: &str, shell: &str) -> (bool, String) {
    program(&folder.join("release/codeblue"), script);
    let pack = "cd \"$0\" && tar -czf codeblue-$(uname -m)-linux.tar.gz codeblue && \
                sha256sum codeblue-*.tar.gz > SHA256SUMS";
    let packed = Command::new("sh").args(["-c", pack]).arg(folder.join("release")).status();
    assert!(packed.unwrap().success());
    let output = Command::new("sh")
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("install.sh"))
        .env_clear()
        .env("HOME", folder)
        .env("SHELL", shell)
        .env("PATH", format!("{}/bin:/usr/bin:/bin", folder.display()))
        .env("CODEBLUE_BASE_URL", format!("file://{}/release", folder.display()))
        .output()
        .unwrap();
    let text = [output.stdout, output.stderr].concat();
    (output.status.success(), String::from_utf8(text).unwrap())
}

#[test]
fn a_program_that_cannot_start_replaces_nothing() {
    let folder = folder("installer-broken");
    let (worked, text) = install(&folder, "echo codeblue 1.0.0", "/bin/sh");
    assert!(worked && text.contains("installed codeblue 1.0.0 to"), "{text}");
    fs::remove_file(folder.join("calls")).unwrap();
    let (worked, text) = install(&folder, "echo no GLIBC_2.34 >&2; exit 1", "/bin/sh");
    assert!(!worked && text.contains("cannot start on this system"), "{text}");
    let installed = fs::read_to_string(folder.join(".local/bin/codeblue")).unwrap();
    assert!(installed.contains("1.0.0"), "{installed}");
    assert_eq!(fs::read_dir(folder.join(".local/bin")).unwrap().count(), 1);
    assert!(!folder.join("calls").exists(), "the service was restarted");
}

#[test]
fn the_path_hint_fits_the_shell() {
    let folder = folder("installer-shells");
    for (shell, hint) in [
        ("/usr/bin/fish", "fish_add_path \""),
        ("/bin/zsh", ">> ~/.zshrc\n"),
        ("/bin/bash", ">> ~/.bashrc\n"),
        ("/bin/dash", ">> ~/.profile\n"),
    ] {
        let (worked, text) = install(&folder, "echo codeblue 1.0.0", shell);
        assert!(worked && text.contains(hint), "{shell}: {text}");
    }
}

#[test]
fn an_update_restarts_the_service_of_this_user_or_of_root() {
    for (id, scope) in [("1000", "--user"), ("0", "--system")] {
        let folder = folder(&format!("installer-service-{id}"));
        program(&folder.join("bin/id"), &format!("echo {id}"));
        let (worked, text) = install(&folder, "echo codeblue 1.0.0", "/bin/sh");
        assert!(worked && text.contains("restarted the background service"), "{text}");
        let calls = fs::read_to_string(folder.join("calls")).unwrap();
        assert!(calls.ends_with(&format!("{scope} restart codeblue\n")), "{calls}");
    }
}
