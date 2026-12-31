//! Listening for `cli` calls on the socket of this data folder.

use std::{path::Path, thread};

use anyhow::Result;

use crate::zed::open_listener::{OpenListener, RawOpenRequest};

/// Each data folder has a socket of its own, so a `cli` call with
/// `--user-data-dir` reaches the Flint that uses that folder.
pub fn listen_for_cli_connections_in(opener: OpenListener, data_dir: &Path) -> Result<()> {
    use release_channel::RELEASE_CHANNEL_NAME;
    use std::os::unix::net::UnixDatagram;

    let sock_path = data_dir.join(format!("zed-{}.sock", *RELEASE_CHANNEL_NAME));
    // remove the socket if the process listening on it has died
    if let Err(e) = UnixDatagram::unbound()?.connect(&sock_path)
        && e.kind() == std::io::ErrorKind::ConnectionRefused
    {
        // Another Flint may have removed it first.
        match std::fs::remove_file(&sock_path) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
    }
    let listener = UnixDatagram::bind(&sock_path)?;
    thread::spawn(move || {
        let mut buf = [0u8; 4096];
        loop {
            match listener.recv_from(&mut buf) {
                Ok((len, sender)) => {
                    let Some(call) = buf.get(..len) else {
                        log::error!("a cli call over the socket has an impossible length: {len}");
                        continue;
                    };
                    opener.open(RawOpenRequest {
                        urls: vec![String::from_utf8_lossy(call).to_string()],
                        ..Default::default()
                    });
                    // The call is delivered only once it is answered: a
                    // datagram `send` alone proves nothing, so the caller
                    // waits for this before it trusts the hand-off.
                    if let Some(sender_path) = sender.as_pathname()
                        && let Err(error) = listener.send_to(b"ok", sender_path)
                    {
                        log::warn!("cannot answer a cli call over the socket: {error}");
                    }
                }
                Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(error) => {
                    log::error!("listening for cli calls over the socket has ended: {error}");
                    return;
                }
            }
        }
    });
    Ok(())
}

pub fn listen_for_cli_connections(opener: OpenListener) -> Result<()> {
    listen_for_cli_connections_in(opener, paths::data_dir())
}
