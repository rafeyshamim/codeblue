//! `codeblue install`: runs codeblue in the background, also after a restart.
//!
//! As a normal user this is a systemd user service, as root a system service.

use std::{
    fs, io,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::Command,
    thread,
    time::Duration,
};

use anyhow::{Context, Result, bail};

use crate::{
    alerts::state,
    config::{Config, home_folder, is_root},
    email::smtp::{Mailer, PASSWORD_VARIABLE, password_file},
};

const NAME: &str = "codeblue.service";

fn unit_path() -> Result<PathBuf> {
    if is_root() {
        return Ok(Path::new("/etc/systemd/system").join(NAME));
    }
    Ok(home_folder("XDG_CONFIG_HOME", ".config")?.join("systemd/user").join(NAME))
}

pub fn install(config: &Config, config_path: &Path) -> Result<()> {
    // Find mistakes now, not in the background where nobody sees them.
    Mailer::new(config, &password_file(config_path))?;
    let program = std::env::current_exe()?;
    let config_path = std::path::absolute(config_path)?;
    if is_root() {
        // The service runs as root: whoever can change these files could run
        // anything as root.
        only_root(&program).with_context(|| {
            format!(
                "copy codeblue to a root folder first: sudo install -m755 {} /usr/local/bin/",
                program.display()
            )
        })?;
        only_root(&config_path)?;
    }
    let folder = state::folder()?;
    // Must exist before the service starts with a read-only file system.
    fs::create_dir_all(&folder)?;
    // Whoever can open the lock file could keep the service from starting.
    fs::set_permissions(&folder, fs::Permissions::from_mode(0o700))?;
    let unit = unit(&program, &config_path, &folder, is_root())?;
    let path = unit_path()?;
    fs::create_dir_all(path.parent().context("no folder")?)?;
    fs::write(&path, unit).with_context(|| format!("could not write {}", path.display()))?;
    systemctl(&["daemon-reload"])?;
    systemctl(&["enable", NAME])?;
    systemctl(&["restart", NAME])?; // also takes over a new version or settings
    let journal = format!("journalctl {}-u codeblue", if is_root() { "" } else { "--user " });
    // A service that finds a mistake ends at once, and systemd says nothing.
    thread::sleep(Duration::from_secs(1));
    if systemctl(&["is-active", NAME]).is_err() {
        let password = password_file(&config_path);
        if !config.email.username.is_empty() && !password.exists() {
            bail!(
                "the service does not see the password in {PASSWORD_VARIABLE}: \
                 save it with `codeblue init`, then run `codeblue install` again"
            );
        }
        bail!("the service does not stay on. See why: {journal}");
    }
    println!("codeblue now runs in the background and starts by itself.");
    if program.components().any(|part| part.as_os_str() == "target") {
        println!("Note: it runs from the build folder {}", program.display());
    }
    if !is_root() {
        // Without "linger", user services stop when you log out.
        let linger = Command::new("loginctl").arg("enable-linger").output();
        if !linger.is_ok_and(|output| output.status.success()) {
            println!(
                "Note: it stops when you log out. To change that: sudo loginctl enable-linger $USER"
            );
        }
    }
    println!("See: codeblue status, or: {journal}");
    Ok(())
}

pub fn uninstall() -> Result<()> {
    let path = unit_path()?;
    if !path.exists() {
        bail!("codeblue is not installed as a service");
    }
    systemctl(&["disable", "--now", NAME])?;
    match fs::remove_file(&path) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => {
            return Err(error).with_context(|| format!("could not delete {}", path.display()));
        }
        _ => {}
    }
    systemctl(&["daemon-reload"])?;
    println!("The service is gone. Your settings are still there.");
    Ok(())
}

/// The file and all folders above it belong to root, and nobody else may write.
fn only_root(path: &Path) -> Result<()> {
    use std::os::unix::fs::MetadataExt;
    let path = fs::canonicalize(path)?;
    for part in path.ancestors() {
        let info = fs::metadata(part)?;
        // Group or others may write, and it is not a sticky folder like /tmp.
        let writable = info.mode() & 0o022 != 0 && info.mode() & 0o1000 == 0;
        if info.uid() != 0 || writable {
            bail!("{} can be changed by other users than root", part.display());
        }
    }
    Ok(())
}

fn systemctl(arguments: &[&str]) -> Result<()> {
    let mut command = Command::new("systemctl");
    if !is_root() {
        command.arg("--user");
    }
    let output = command.args(arguments).output().context("this needs systemd")?;
    if !output.status.success() {
        let error = String::from_utf8_lossy(&output.stderr);
        bail!("systemctl {}: {}", arguments.join(" "), error.trim());
    }
    Ok(())
}

fn unit(program: &Path, config: &Path, folder: &Path, root: bool) -> Result<String> {
    let quote = |path: &Path| -> Result<String> {
        let text = path.to_str().context("a path is not plain text")?;
        if text.chars().any(char::is_control) {
            bail!("a path has a line break in it");
        }
        // `%` and `$` have a meaning in unit files.
        let text = text.replace('\\', "\\\\").replace('"', "\\\"").replace('%', "%%");
        Ok(format!("\"{}\"", text.replace('$', "$$")))
    };
    let state_home = folder.parent().context("no folder")?;
    // `$` is a normal character in Environment=.
    let state_home = quote(state_home)?.replace("$$", "$").replacen('"', "\"XDG_STATE_HOME=", 1);
    let mut text = format!(
        "[Unit]\nDescription=codeblue server health alerts\n\n[Service]\n\
         ExecStart={} run --config {}\nEnvironment={state_home}\n\
         Restart=on-failure\nRestartSec=30\nNice=5\nMemoryMax=200M\nNoNewPrivileges=yes\n",
        quote(program)?.replace("$$", "$"), // a normal character here too
        quote(config)?
    );
    if root {
        let writable = quote(folder)?.replace("$$", "$");
        text += &format!(
            "ProtectSystem=strict\nProtectHome=read-only\nReadWritePaths={writable}\nPrivateTmp=yes\n"
        );
    }
    let target = if root { "multi-user.target" } else { "default.target" };
    Ok(text + &format!("\n[Install]\nWantedBy={target}\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn root_runs_only_root_files() {
        assert!(only_root(Path::new("/usr/bin/sh")).is_ok());
        let mine = std::env::temp_dir().join(format!("codeblue-root-{}", std::process::id()));
        fs::write(&mine, "").unwrap();
        assert!(only_root(&mine).unwrap_err().to_string().contains("other users than root"));
        fs::remove_file(&mine).unwrap();
    }

    #[test]
    fn writes_the_unit() {
        let paths =
            [Path::new("/opt/$my apps/code%blue"), Path::new("/$c.toml"), Path::new("/s/codeblue")];
        let text = unit(paths[0], paths[1], paths[2], true).unwrap();
        assert!(
            text.contains("ExecStart=\"/opt/$my apps/code%%blue\" run --config \"/$$c.toml\"\n")
        );
        assert!(text.contains("Environment=\"XDG_STATE_HOME=/s\"\n"));
        assert!(text.contains("ReadWritePaths=\"/s/codeblue\"\n"));
        assert!(!unit(paths[0], paths[1], paths[2], false).unwrap().contains("ProtectSystem"));
        assert!(unit(Path::new("/a\nb"), paths[1], paths[2], false).is_err());
    }
}
