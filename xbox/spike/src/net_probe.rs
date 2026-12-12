//! Sockets: the LAN ports Horizon uses, the port range Xbox drops, loopback inside the process,
//! mio's AFD polling (Horizon's server network threads and Open to LAN), and one outbound HTTPS
//! connection to show the internetClient capability works.

use std::io::{Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream, ToSocketAddrs, UdpSocket};
use std::time::{Duration, Instant};

use crate::{Res, report};

/// Xbox drops traffic on these ports (UWP known issues page); Horizon must stay below.
fn dropped_range(port: u16) -> &'static str {
    if (57344..=65535).contains(&port) { "  <- in 57344-65535, which Xbox drops" } else { "" }
}

pub fn run() -> Res {
    // LAN discovery: UDP 4445, multicast group 224.0.2.60 (vanilla's LAN broadcast).
    match UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 4445)) {
        Ok(socket) => {
            report::kv("UDP bind 0.0.0.0:4445", "ok");
            let group = Ipv4Addr::new(224, 0, 2, 60);
            report::kv("join multicast 224.0.2.60", format!("{:?}", socket.join_multicast_v4(&group, &Ipv4Addr::UNSPECIFIED)));
            let _ = socket.set_multicast_loop_v4(true);
            report::kv("send to 224.0.2.60:4445", format!("{:?}", socket.send_to(b"spike", (group, 4445))));
            let _ = socket.set_read_timeout(Some(Duration::from_millis(500)));
            let mut buf = [0u8; 64];
            report::kv("receive own multicast (0.5 s)", format!("{:?}", socket.recv_from(&mut buf).map(|(n, from)| format!("{n} bytes from {from}"))));
        }
        Err(e) => report::kv("UDP bind 0.0.0.0:4445", e),
    }

    // Listening ports: the default server port, an OS-chosen one, and the edges of the range.
    for port in [25565u16, 0, 49151, 50000] {
        match TcpListener::bind((Ipv4Addr::UNSPECIFIED, port)) {
            Ok(listener) => {
                let got = listener.local_addr().map(|a| a.port()).unwrap_or(0);
                report::kv(&format!("TCP listen 0.0.0.0:{port}"), format!("ok, port {got}{}", dropped_range(got)));
            }
            Err(e) => report::kv(&format!("TCP listen 0.0.0.0:{port}"), e),
        }
    }

    // Loopback within this process (UWP blocks loopback between processes, not within one).
    report::kv("loopback inside the process", format!("{:?}", loopback()));

    // mio: Poll::new opens \Device\Afd; a readable event on a listener proves AFD polling works.
    report::kv("mio AFD polling", format!("{:?}", mio_poll()));

    // Outbound: DNS and a TCP connection to port 443 (no data is sent).
    let start = Instant::now();
    match ("example.com", 443).to_socket_addrs() {
        Ok(addrs) => {
            let addrs: Vec<_> = addrs.collect();
            report::kv("DNS example.com", format!("{} addresses in {:?}", addrs.len(), start.elapsed()));
            if let Some(addr) = addrs.iter().find(|a| a.is_ipv4()).or(addrs.first()) {
                let start = Instant::now();
                let result = TcpStream::connect_timeout(addr, Duration::from_secs(3));
                report::kv("TCP connect example.com:443", format!("{:?} in {:?}", result.map(|_| "ok"), start.elapsed()));
            }
        }
        Err(e) => report::kv("DNS example.com", e),
    }
    Ok(())
}

fn loopback() -> std::io::Result<&'static str> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    let addr = listener.local_addr()?;
    let mut client = TcpStream::connect_timeout(&addr, Duration::from_secs(2))?;
    let (mut server, _) = listener.accept()?;
    client.write_all(b"ping")?;
    let mut buf = [0u8; 4];
    server.set_read_timeout(Some(Duration::from_secs(2)))?;
    server.read_exact(&mut buf)?;
    Ok(if &buf == b"ping" { "works" } else { "connected, wrong data" })
}

fn mio_poll() -> std::io::Result<String> {
    use mio::net::TcpListener as MioListener;
    use mio::{Events, Interest, Poll, Token};

    let mut poll = Poll::new()?;
    let mut listener = MioListener::bind((Ipv4Addr::LOCALHOST, 0).into())?;
    let addr = listener.local_addr()?;
    poll.registry().register(&mut listener, Token(1), Interest::READABLE)?;
    let _client = TcpStream::connect_timeout(&addr, Duration::from_secs(2))?;
    let mut events = Events::with_capacity(8);
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(2) {
        poll.poll(&mut events, Some(Duration::from_millis(200)))?;
        if events.iter().any(|e| e.token() == Token(1) && e.is_readable()) {
            let accepted = listener.accept().map(|_| "accepted");
            return Ok(format!("works: readable event after {:?}, {accepted:?}", start.elapsed()));
        }
    }
    Ok("Poll::new worked, but no readable event within 2 s".into())
}
