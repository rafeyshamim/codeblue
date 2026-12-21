//! Does a website answer, and how long is its certificate valid?

use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use ureq::Agent;

use super::{Level, Reading, certificate, days, state};
use crate::config::{Days, Url};

/// One reading for the website, and one more for the certificate (https).
pub fn measure(config: &Url, limits: Days) -> Vec<Reading> {
    let label = label(&config.address);
    let (level, detail) = match visit(config) {
        Ok(detail) => (Level::Ok, detail),
        Err(error) => (Level::Critical, format!("{error:#}")),
    };
    let mut all = vec![state(&format!("url:{label}"), label, *config.hold, level, detail)];
    if let Some(rest) = config.address.strip_prefix("https://") {
        let host = host(rest);
        let left = certificate::days_left(host, *config.timeout)
            .map(|left| (left, if left > 0.0 { "until it ends" } else { "it has ended" }.into()));
        all.push(days(&format!("certificate:{host}"), &format!("SSL {host}"), limits, left));
    }
    all
}

fn visit(config: &Url) -> Result<String> {
    let start = Instant::now();
    // Errors may repeat the address, with its password or `?key=`.
    let hide = |error: anyhow::Error| {
        anyhow::anyhow!(format!("{error:#}").replace(&config.address, label(&config.address)))
    };
    let status = get(&config.address, *config.timeout).map_err(hide)?;
    if status != config.status {
        bail!("answers {status} instead of {}", config.status);
    }
    Ok(format!("{status} in {} ms", start.elapsed().as_millis()))
}

/// Opens a web address and returns the status code (after redirects).
pub fn get(address: &str, timeout: Duration) -> Result<u16> {
    let agent: Agent = Agent::config_builder()
        .timeout_global(Some(timeout))
        .http_status_as_error(false)
        .user_agent(concat!("codeblue/", env!("CARGO_PKG_VERSION")))
        .build()
        .into();
    match agent.get(address).call() {
        Ok(answer) => Ok(answer.status().as_u16()),
        Err(ureq::Error::Timeout(_)) => bail!("no answer in {} s", timeout.as_secs()),
        // The full text is long: "… certificate expired: verification time …".
        Err(error) if error.to_string().contains("certificate expired") => {
            bail!("the certificate has expired")
        }
        Err(error) => Err(error).context("no answer"),
    }
}

/// The address without `https://`, password and `?key=…`: those can be secret,
/// and this text is in emails.
fn label(address: &str) -> &str {
    let rest = address.split_once("://").map_or(address, |(_, rest)| rest);
    let rest = rest.split(['?', '#']).next().unwrap_or(rest);
    let slash = rest.find('/').unwrap_or(rest.len());
    let start = rest[..slash].rfind('@').map_or(0, |at| at + 1);
    rest[start..].trim_end_matches('/')
}

/// `example.com:8443` from `user@example.com:8443/path?x`.
fn host(rest: &str) -> &str {
    label(rest).split('/').next().unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use std::{io::Write, net::TcpListener, thread};

    use super::*;
    use crate::config::{Config, span::Span};

    #[test]
    fn hides_secrets_in_names() {
        assert_eq!(label("https://example.com/"), "example.com");
        assert_eq!(label("https://me:pw@example.com:8443/a@b?token=1"), "example.com:8443/a@b");
        assert_eq!(host("me:pw@example.com:8443/a@b?token=1"), "example.com:8443");
    }

    #[test]
    fn checks_the_status() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        thread::spawn(move || {
            for stream in listener.incoming() {
                let answer = b"HTTP/1.1 503 Busy\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
                stream.unwrap().write_all(answer).unwrap();
            }
        });
        let check = |settings: &str| {
            let text = format!("[[url]]\naddress = \"http://127.0.0.1:{port}/x\"\n{settings}");
            let config = Config::parse(&text).unwrap();
            measure(&config.url[0], config.certificate).remove(0)
        };
        let down = check("");
        assert_eq!(
            (down.level, down.detail.as_str()),
            (Level::Critical, "answers 503 instead of 200")
        );
        assert_eq!(check("status = 503").level, Level::Ok);
        // A secret in the address must not show up in an error.
        let site = Url {
            address: "http://me:pw@127.0.0.1:1/?key=secret".into(),
            status: 200,
            timeout: Span(Duration::from_secs(2)),
            hold: Span(Duration::ZERO),
        };
        let down = measure(&site, Config::parse("").unwrap().certificate).remove(0);
        assert_eq!(down.level, Level::Critical);
        assert!(!down.detail.contains("secret") && !down.detail.contains("pw"), "{}", down.detail);
    }
}
