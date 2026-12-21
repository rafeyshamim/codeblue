//! Does something answer on this port? Good for databases and other servers.

use std::{
    net::{TcpStream, ToSocketAddrs},
    time::Instant,
};

use anyhow::{Context, Result};

use super::{Level, Reading, state};
use crate::config::Tcp;

pub fn measure(config: &Tcp) -> Reading {
    let (level, detail) = match connect(config) {
        Ok(detail) => (Level::Ok, detail),
        Err(error) => (Level::Critical, format!("{error:#}")),
    };
    let address = &config.address;
    state(&format!("tcp:{address}"), &format!("Port {address}"), *config.hold, level, detail)
}

fn connect(config: &Tcp) -> Result<String> {
    let start = Instant::now();
    let mut last = None;
    for address in config.address.to_socket_addrs().context("address not found")? {
        match TcpStream::connect_timeout(&address, *config.timeout) {
            Ok(_) => return Ok(format!("answers in {} ms", start.elapsed().as_millis())),
            Err(error) => last = Some(error),
        }
    }
    Err(last.context("address not found")?.into())
}
