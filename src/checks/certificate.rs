//! How many days until the certificate of a website ends.

use std::{
    net::{TcpStream, ToSocketAddrs},
    sync::Arc,
    time::Duration,
};

use anyhow::{Context, Result, bail};
use rustls::{
    ClientConfig, ClientConnection, RootCertStore, crypto::CryptoProvider, pki_types::ServerName,
};

use crate::output::format::now;

/// The library that does the encryption. `ring` is marked as old because it has
/// no protection against future quantum computers yet; the replacement needs a
/// C compiler and makes the program much bigger.
#[allow(deprecated)]
pub fn encryption() -> CryptoProvider {
    rustls::crypto::ring::default_provider()
}

/// `host` may end with a port, like `example.com:8443`.
pub fn days_left(host: &str, timeout: Duration) -> Result<f64> {
    let (name, port) = match host.rsplit_once(':') {
        Some((name, port)) if port.parse::<u16>().is_ok() => (name, port.parse()?),
        _ => (host, 443),
    };
    let name = name.trim_start_matches('[').trim_end_matches(']'); // [::1]
    let address = (name, port).to_socket_addrs()?.next().context("address not found")?;
    let mut stream = TcpStream::connect_timeout(&address, timeout)?;
    stream.set_read_timeout(Some(timeout))?;
    stream.set_write_timeout(Some(timeout))?;

    let roots = RootCertStore { roots: webpki_roots::TLS_SERVER_ROOTS.to_vec() };
    let config = ClientConfig::builder_with_provider(Arc::new(encryption()))
        .with_safe_default_protocol_versions()?
        .with_root_certificates(roots)
        .with_no_client_auth();
    let mut connection =
        ClientConnection::new(Arc::new(config), ServerName::try_from(name.to_string())?)?;
    while connection.is_handshaking() {
        match connection.complete_io(&mut stream) {
            Err(error) if is_expired(&error) => return Ok(0.0),
            result => result?,
        };
    }
    let certificate = connection.peer_certificates().and_then(|all| all.first());
    let end = end_of(certificate.context("no certificate")?).context("certificate not readable")?;
    Ok((end - now() as i64) as f64 / 86400.0)
}

fn is_expired(error: &std::io::Error) -> bool {
    use rustls::{CertificateError, Error};
    let inner = error.get_ref().and_then(|error| error.downcast_ref::<Error>());
    matches!(
        inner,
        Some(Error::InvalidCertificate(
            CertificateError::Expired | CertificateError::ExpiredContext { .. }
        ))
    )
}

/// Reads "valid until" (seconds since 1970) out of a certificate.
///
/// A certificate is made of nested boxes: a type byte, a length, the content.
/// The way to the date is: certificate → its first box → the fifth box
/// ("validity", after version, number, algorithm and issuer) → the second date.
fn end_of(certificate: &[u8]) -> Option<i64> {
    let (_, certificate, _) = open(certificate)?;
    let (_, content, _) = open(certificate)?;
    let (kind, _, after_version) = open(content)?;
    // The version is left out in very old certificates.
    let mut rest = if kind == 0xa0 { after_version } else { content };
    for _ in 0..3 {
        rest = open(rest)?.2;
    }
    let (_, validity, _) = open(rest)?;
    let (_, _, second) = open(validity)?;
    let (kind, date, _) = open(second)?;
    date_of(kind, std::str::from_utf8(date).ok()?).ok()
}

/// Opens the first box: (type, content, everything after it).
fn open(bytes: &[u8]) -> Option<(u8, &[u8], &[u8])> {
    let (&kind, rest) = bytes.split_first()?;
    let (&first, mut rest) = rest.split_first()?;
    let mut length = usize::from(first);
    if first >= 0x80 {
        // The length itself needs more than one byte.
        let count = usize::from(first & 0x7f);
        if count > 4 {
            return None;
        }
        let (digits, after) = rest.split_at_checked(count)?;
        length = digits.iter().fold(0, |sum, byte| sum << 8 | usize::from(*byte));
        rest = after;
    }
    let (content, rest) = rest.split_at_checked(length)?;
    Some((kind, content, rest))
}

/// `271231235959Z` (type 0x17, two digit year) or `20271231235959Z`.
fn date_of(kind: u8, text: &str) -> Result<i64> {
    let digits = text.strip_suffix('Z').context("no Z")?;
    let full = match (kind, digits.len()) {
        (0x17, 12) => format!("{}{digits}", if digits < "50" { "20" } else { "19" }),
        (0x18, 14) => digits.to_string(),
        _ => bail!("unknown date"),
    };
    let part = |from: usize, to: usize| {
        full.get(from..to).context("bad date")?.parse::<i64>().context("bad date")
    };
    let (year, month, day) = (part(0, 4)?, part(4, 6)?, part(6, 8)?);
    let seconds = part(8, 10)? * 3600 + part(10, 12)? * 60 + part(12, 14)?;
    // Days since 1970; the year starts in March, so the leap day comes last.
    let (year, month) = if month > 2 { (year, month - 3) } else { (year - 1, month + 9) };
    let days =
        year * 365 + year / 4 - year / 100 + year / 400 + (month * 153 + 2) / 5 + day - 719_469;
    Ok(days * 86400 + seconds)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pack(kind: u8, content: &[u8]) -> Vec<u8> {
        let mut bytes = vec![kind, 0x82, (content.len() >> 8) as u8, content.len() as u8];
        bytes.extend(content);
        bytes
    }

    #[test]
    fn reads_dates() {
        assert_eq!(date_of(0x17, "700101000000Z").unwrap(), 0);
        assert_eq!(date_of(0x17, "240229120000Z").unwrap(), 1_709_208_000);
        assert_eq!(date_of(0x18, "20271231235959Z").unwrap(), 1_830_297_599);
        assert!(date_of(0x17, "2402291200Z").is_err() && date_of(0x17, "24022912000éZ").is_err());
    }

    #[test]
    fn finds_the_end_date() {
        let dates = [pack(0x17, b"240101000000Z"), pack(0x17, b"240229120000Z")].concat();
        let old = [pack(2, b"1"), pack(0x30, b""), pack(0x30, b"x"), pack(0x30, &dates)].concat();
        let new = [pack(0xa0, b"v"), old.clone()].concat();
        for content in [old, new] {
            let certificate = pack(0x30, &pack(0x30, &content));
            assert_eq!(end_of(&certificate), Some(1_709_208_000));
            // Damaged ones must not crash.
            for length in 0..certificate.len() {
                let _ = end_of(&certificate[..length]);
            }
        }
    }
}
