//! What a page could reach: a web server and a STUN port that write down who came.

use std::{
    io::{Read as _, Write as _},
    net::{TcpListener, UdpSocket},
    sync::{Arc, Mutex},
    thread,
    time::Duration,
};

use anyhow::{Context as _, Result};

pub struct Server {
    pub address: String,
    pub stun_port: u16,
    arrivals: Arc<Mutex<Vec<String>>>,
}

impl Server {
    pub fn start() -> Result<Self> {
        let listener = TcpListener::bind("127.0.0.1:0")?;
        let stun = UdpSocket::bind("127.0.0.1:0")?;
        let server = Self {
            address: format!("http://{}", listener.local_addr()?),
            stun_port: stun.local_addr()?.port(),
            arrivals: Arc::default(),
        };
        let arrivals = server.arrivals.clone();
        thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let arrivals = arrivals.clone();
                thread::spawn(move || {
                    if let Err(error) = answer(stream, &arrivals) {
                        eprintln!("the server could not answer: {error:#}");
                    }
                });
            }
        });
        let arrivals = server.arrivals.clone();
        thread::spawn(move || {
            let mut buffer = [0; 1500];
            while stun.recv_from(&mut buffer).is_ok() {
                if let Ok(mut arrivals) = arrivals.lock() {
                    arrivals.push("stun".to_string());
                }
            }
        });
        Ok(server)
    }

    /// The path of every request that came, and `connection` for one that said nothing.
    pub fn arrivals(&self) -> Result<Vec<String>> {
        let arrivals = self.arrivals.lock().ok().context("the server panicked")?;
        Ok(arrivals.clone())
    }
}

fn answer(mut stream: std::net::TcpStream, arrivals: &Mutex<Vec<String>>) -> Result<()> {
    stream.set_read_timeout(Some(Duration::from_secs(2)))?;
    let mut buffer = [0; 4096];
    let read = stream.read(&mut buffer).unwrap_or(0);
    let request = String::from_utf8_lossy(&buffer[..read]).into_owned();
    let path = request.split_whitespace().nth(1).unwrap_or("connection");
    if let Ok(mut arrivals) = arrivals.lock() {
        arrivals.push(path.to_string());
    }
    stream.write_all(
        b"HTTP/1.1 200 OK\r\nAccess-Control-Allow-Origin: *\r\nContent-Type: text/plain\r\n\
          Content-Length: 2\r\nConnection: close\r\n\r\nok",
    )?;
    Ok(())
}
