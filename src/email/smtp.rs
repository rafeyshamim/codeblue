//! Sending one email over an encrypted connection.

use std::{fs, io, os::unix::fs::PermissionsExt, path::Path, time::Duration};

use anyhow::{Context, Result, bail};
use lettre::{
    SmtpTransport, Transport,
    message::{Mailbox, MultiPart},
    transport::smtp::authentication::Credentials,
};

use super::Message;
use crate::config::{Config, Email, Security};

pub const PASSWORD_VARIABLE: &str = "CODEBLUE_SMTP_PASSWORD";
/// For each step of the connection.
const TIMEOUT: Duration = Duration::from_secs(20);

/// A mail server that is ready to use. Everything that can be wrong in the
/// settings is found when this is made, not at the first alert.
pub struct Mailer {
    transport: SmtpTransport,
    from: Mailbox,
    to: Vec<Mailbox>,
}

impl Mailer {
    /// `password_file`: see [`password_file`].
    pub fn new(config: &Config, password_file: &Path) -> Result<Self> {
        let email = &config.email;
        if email.to.is_empty() {
            bail!("no email address yet: run `codeblue init`");
        }
        let address = |text: &str| -> Result<Mailbox> {
            text.parse().with_context(|| format!("[email]: \"{text}\" is not an email address"))
        };
        let from = if email.from.is_empty() { &email.username } else { &email.from };
        Ok(Self {
            from: address(from)?,
            to: email.to.iter().map(|to| address(to)).collect::<Result<_>>()?,
            transport: transport(email, password_file)?,
        })
    }

    pub fn send(&self, message: &Message) -> Result<()> {
        let mut email = lettre::Message::builder().from(self.from.clone());
        for to in &self.to {
            email = email.to(to.clone());
        }
        let email = email
            .subject(&message.subject)
            .multipart(MultiPart::alternative_plain_html(
                message.text.clone(),
                message.html.clone(),
            ))
            .context("could not build the email")?;
        self.transport.send(&email).map(drop).map_err(explain)
    }
}

/// The password file: next to the settings file.
pub fn password_file(config: &Path) -> std::path::PathBuf {
    config.with_file_name("password")
}

fn transport(email: &Email, password_file: &Path) -> Result<SmtpTransport> {
    let host = email.host.as_str();
    let builder = match email.security {
        Security::Tls => SmtpTransport::relay(host)?,
        Security::StartTls => SmtpTransport::starttls_relay(host)?,
        // `Config::validate` allows this only on this machine.
        Security::None => SmtpTransport::builder_dangerous(host),
    };
    let builder = builder.port(email.port).timeout(Some(TIMEOUT));
    if email.username.is_empty() {
        return Ok(builder.build());
    }
    let mut password = password(password_file)?;
    if host.ends_with("gmail.com") {
        // Google shows app passwords in groups: "abcd efgh ijkl mnop".
        password.retain(|c| !c.is_whitespace());
    }
    Ok(builder.credentials(Credentials::new(email.username.clone(), password)).build())
}

fn password(file: &Path) -> Result<String> {
    if let Ok(password) = std::env::var(PASSWORD_VARIABLE) {
        return Ok(password);
    }
    let text = match fs::read_to_string(file) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            bail!("no email password yet: run `codeblue init` (or set {PASSWORD_VARIABLE})")
        }
        Err(error) => {
            return Err(error).with_context(|| format!("could not read {}", file.display()));
        }
    };
    if fs::metadata(file)?.permissions().mode() & 0o077 != 0 {
        bail!("other users can read {0}: run `chmod 600 {0}`", file.display());
    }
    Ok(text.trim_end_matches(['\n', '\r']).to_string())
}

/// Adds the usual reason to the error of the mail server.
fn explain(error: lettre::transport::smtp::Error) -> anyhow::Error {
    let code = error.status().map(|code| code.to_string());
    let hint = match code.as_deref() {
        Some("534" | "535") => {
            " (wrong username or password; Gmail needs an app password: \
             https://myaccount.google.com/apppasswords)"
        }
        _ => "",
    };
    // The text of the error already contains its cause.
    anyhow::anyhow!("the email was not sent{hint}: {error}")
}

#[cfg(test)]
pub mod tests {
    use std::{
        io::{BufRead, BufReader, Write},
        net::TcpListener,
        sync::mpsc::{self, Receiver},
        thread,
    };

    use super::*;

    /// A tiny mail server on this machine. Returns its port and the emails it
    /// gets. `answer` is its answer to the finished email.
    pub fn fake_server(answer: &'static str) -> (u16, Receiver<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let (sender, emails) = mpsc::channel();
        thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = stream.unwrap();
                let mut lines = BufReader::new(stream.try_clone().unwrap()).lines();
                stream.write_all(b"220 test\r\n").unwrap();
                while let Some(Ok(line)) = lines.next() {
                    let reply = match line.split([' ', ':']).next().unwrap_or_default() {
                        "DATA" => {
                            stream.write_all(b"354 go on\r\n").unwrap();
                            let body: Vec<String> = lines
                                .by_ref()
                                .map_while(Result::ok)
                                .take_while(|l| l != ".")
                                .collect();
                            sender.send(body.join("\n")).ok();
                            answer
                        }
                        "QUIT" => break,
                        _ => "250 ok",
                    };
                    stream.write_all(format!("{reply}\r\n").as_bytes()).unwrap();
                }
            }
        });
        (port, emails)
    }

    pub fn settings(port: u16) -> String {
        format!(
            "[email]\nhost = \"127.0.0.1\"\nport = {port}\nsecurity = \"none\"\n\
             from = \"server@example.com\"\nto = [\"me@example.com\", \"you@example.com\"]"
        )
    }

    fn message() -> Message {
        Message {
            subject: "Tëst\nBcc: evil@example.com".into(),
            text: "a\n.\nb".into(),
            html: "<b>hi</b>".into(),
        }
    }

    #[test]
    fn sends_an_email() {
        let (port, emails) = fake_server("250 ok");
        let config = Config::parse(&settings(port)).unwrap();
        Mailer::new(&config, Path::new("/none")).unwrap().send(&message()).unwrap();
        let email = emails.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(email.contains("To: me@example.com, you@example.com"), "{email}");
        assert!(email.contains("multipart/alternative") && email.contains("<b>hi</b>"));
        // A line break in the subject must not become a new header.
        assert!(!email.lines().any(|line| line.starts_with("Bcc:")), "{email}");
    }

    #[test]
    fn explains_problems() {
        let (port, _emails) = fake_server("535 refused");
        let config = Config::parse(&settings(port)).unwrap();
        let error = Mailer::new(&config, Path::new("/none")).unwrap().send(&message()).unwrap_err();
        assert!(format!("{error:#}").contains("app password"), "{error:#}");
        assert_eq!(format!("{error:#}").matches("refused").count(), 1, "{error:#}");
        let missing =
            |text: &str| match Mailer::new(&Config::parse(text).unwrap(), Path::new("/none")) {
                Ok(_) => panic!("worked"),
                Err(error) => format!("{error:#}"),
            };
        assert!(missing("").contains("codeblue init"));
        assert!(
            missing("[email]\nto = [\"me@x.de\"]\nusername = \"me@x.de\"").contains("password")
        );
        assert!(
            missing("[email]\nto = [\"me\"]\nusername = \"me@x.de\"").contains("\"me\" is not")
        );
    }

    #[test]
    fn the_password_file_must_be_private() {
        let file = std::env::temp_dir().join(format!("codeblue-password-{}", std::process::id()));
        fs::write(&file, "se cret\n").unwrap();
        fs::set_permissions(&file, fs::Permissions::from_mode(0o644)).unwrap();
        assert!(password(&file).unwrap_err().to_string().contains("chmod 600"));
        fs::set_permissions(&file, fs::Permissions::from_mode(0o600)).unwrap();
        assert_eq!(password(&file).unwrap(), "se cret");
        fs::remove_file(&file).unwrap();
    }
}
