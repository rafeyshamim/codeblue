//! Does something answer on this port? Good for databases and other servers.

use std::{
    net::{TcpStream, ToSocketAddrs},
    time::{Duration, Instant},
};

use anyhow::{Context, Result};

use super::{Level, Reading, state};
use crate::config::Tcp;

pub fn measure(config: &Tcp) -> Reading {
    let (level, detail) = match answers(config) {
        Ok(detail) => (Level::Ok, detail),
        Err(error) => (Level::Critical, format!("{error:#}")),
    };
    let address = &config.address;
    state(&format!("tcp:{address}"), &format!("Port {address}"), *config.hold, level, detail)
}

fn answers(config: &Tcp) -> Result<String> {
    let start = Instant::now();
    connect(config.address.as_str(), *config.timeout)?;
    Ok(format!("answers in {} ms", start.elapsed().as_millis()))
}

/// A name can have several addresses, and not all of them may work from here
/// (IPv6): tries one after the other.
pub fn connect(name: impl ToSocketAddrs, timeout: Duration) -> Result<TcpStream> {
    let mut last = None;
    for address in name.to_socket_addrs().context("address not found")? {
        match TcpStream::connect_timeout(&address, timeout) {
            Ok(stream) => return Ok(stream),
            Err(error) => last = Some(error),
        }
    }
    Err(last.context("address not found")?.into())
}

#[cfg(test)]
mod tests {
    use std::net::{SocketAddr, TcpListener};

    use super::*;
    use crate::config::Config;

    #[test]
    fn tries_every_address() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let works = listener.local_addr().unwrap();
        let broken = SocketAddr::from(([127, 0, 0, 1], 1));
        let second = Duration::from_secs(1);
        assert!(connect(&[broken, works][..], second).is_ok());
        assert!(connect(&[broken][..], second).is_err());
        assert!(connect(&[][..], second).unwrap_err().to_string().contains("not found"));
    }

    #[test]
    fn a_closed_port_is_critical() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let text = format!("[[tcp]]\naddress = \"127.0.0.1:{port}\"");
        let config = Config::parse(&text).unwrap();
        let open = measure(&config.tcp[0]);
        assert_eq!((open.level, open.id), (Level::Ok, format!("tcp:127.0.0.1:{port}")));
        drop(listener);
        assert_eq!(measure(&config.tcp[0]).level, Level::Critical);
    }
}
