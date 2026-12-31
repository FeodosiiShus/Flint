//! Handing a `cli` call to the Flint that already runs with this data folder.

use std::{
    io,
    path::{Path, PathBuf},
    time::Duration,
};

/// How long a running Flint may take to confirm a call. The confirmation
/// comes as soon as the call is received, so this only bounds a socket
/// whose owner never answers.
const ANSWER_TIMEOUT: Duration = Duration::from_secs(5);

/// The socket a running Flint listens on for `cli` calls in its data folder.
pub(crate) fn running_instance_socket(data_dir: &Path) -> PathBuf {
    data_dir.join(format!(
        "zed-{}.sock",
        *release_channel::RELEASE_CHANNEL_NAME
    ))
}

/// Hands the url to the Flint already running with this data folder, if one
/// confirms that it received the call. A socket left behind by a crashed
/// Flint, or none at all, answers nobody: the caller then starts its own.
pub(crate) fn deliver_to_running_instance(ipc_url: &str) -> bool {
    deliver_to(paths::data_dir(), ipc_url)
}

/// The message for a connect error worth showing the user, or `None` when
/// nobody is there: "nobody is there" is the ordinary case on a cold start
/// — no socket file, or the file a crashed Flint left behind — and needs
/// no message. Every other error is worth seeing, including a data folder
/// whose path is too long for a Unix socket.
fn cannot_reach_message(target: &Path, error: &io::Error) -> Option<String> {
    if matches!(
        error.kind(),
        io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused
    ) {
        None
    } else {
        Some(format!(
            "cannot reach a running Flint on {}: {error}",
            target.display()
        ))
    }
}

fn deliver_to(data_dir: &Path, ipc_url: &str) -> bool {
    let socket = match answer_socket() {
        Ok(socket) => socket,
        Err(error) => {
            eprintln!("cannot make a socket for the running Flint: {error}");
            return false;
        }
    };
    let target = running_instance_socket(data_dir);
    if let Err(error) = socket.connect(&target) {
        if let Some(message) = cannot_reach_message(&target, &error) {
            eprintln!("{message}");
        }
        return false;
    }
    if let Err(error) = socket.send(ipc_url.as_bytes()) {
        eprintln!("cannot hand the project to the running Flint: {error}");
        return false;
    }
    // A `send` only proves something is bound to the socket, not that a
    // Flint received the call: whatever holds the socket may never read
    // it. Only the answer of the running Flint proves the hand-off, so
    // wait for it, but bounded: nobody answering means nobody took the
    // project, and the caller starts its own copy instead of waiting.
    let mut answer = [0u8; 2];
    match socket.recv(&mut answer) {
        Ok(2) if &answer == b"ok" => true,
        Ok(len) => {
            eprintln!(
                "the socket in {} answered something else: {} bytes",
                data_dir.display(),
                len
            );
            false
        }
        Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
            eprintln!(
                "the running Flint in {} did not answer: {error}",
                data_dir.display()
            );
            false
        }
        Err(error) => {
            eprintln!("cannot hear from the running Flint: {error}");
            false
        }
    }
}

/// Binds the socket a `cli` call comes from, so the running Flint can
/// answer it. It stands in the system temp directory: a long data folder
/// path may not fit a socket path there, and two calls naming the same
/// folder must not share one answer socket.
fn answer_socket() -> io::Result<AnswerSocket> {
    use std::os::unix::net::UnixDatagram;
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT: AtomicU64 = AtomicU64::new(0);
    let path = std::env::temp_dir().join(format!(
        "flint-cli-{}-{}.sock",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let socket = UnixDatagram::bind(&path)?;
    socket.set_read_timeout(Some(ANSWER_TIMEOUT))?;
    Ok(AnswerSocket { socket, path })
}

/// A bound socket whose file is removed when it is dropped.
struct AnswerSocket {
    socket: std::os::unix::net::UnixDatagram,
    path: PathBuf,
}

impl std::ops::Deref for AnswerSocket {
    type Target = std::os::unix::net::UnixDatagram;

    fn deref(&self) -> &Self::Target {
        &self.socket
    }
}

impl Drop for AnswerSocket {
    fn drop(&mut self) {
        match std::fs::remove_file(&self.path) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => eprintln!("cannot remove {}: {error}", self.path.display()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::net::UnixDatagram;

    /// A call with `--user-data-dir` looks for the running Flint in that
    /// folder, none with another folder or the default one answers there.
    #[test]
    fn test_a_call_with_a_data_folder_finds_only_the_flint_that_uses_it() {
        let directory = tempfile::tempdir().unwrap();
        let data_dir = directory.path().join("data");
        std::fs::create_dir(&data_dir).unwrap();
        let other_data_dir = directory.path().join("other-data");
        std::fs::create_dir(&other_data_dir).unwrap();

        // A Flint runs with another data folder: nothing answers on ours.
        let _other = UnixDatagram::bind(running_instance_socket(&other_data_dir)).unwrap();
        assert!(!deliver_to(&data_dir, "zed-cli://nowhere"));

        // A Flint runs with this data folder: it receives the call and
        // answers it, which alone proves the hand-off.
        let listener = UnixDatagram::bind(running_instance_socket(&data_dir)).unwrap();
        listener
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        let answer = std::thread::spawn({
            let listener = listener.try_clone().unwrap();
            move || {
                let mut buf = [0u8; 64];
                let (len, sender) = listener.recv_from(&mut buf).unwrap();
                assert_eq!(&buf[..len], b"zed-cli://nowhere");
                let Some(sender_path) = sender.as_pathname() else {
                    panic!("the call came from an unnamed socket");
                };
                listener.send_to(b"ok", sender_path).unwrap();
            }
        });
        assert!(deliver_to(&data_dir, "zed-cli://nowhere"));
        answer.join().unwrap();

        // A socket left behind by a crashed Flint answers nobody. Its file
        // has to go first, or the silent socket below cannot take its place.
        drop(listener);
        std::fs::remove_file(running_instance_socket(&data_dir)).unwrap();
        assert!(!deliver_to(&data_dir, "zed-cli://nowhere"));

        // Something bound to the socket that never reads or answers must
        // not keep the caller waiting: the call falls back to starting
        // its own Flint. This goes through the production `deliver_to`,
        // so it waits the full `ANSWER_TIMEOUT`; the proof that the real
        // `cli` binary falls back after that wait is
        // `cli_with_a_data_dir_does_not_wait_for_a_socket_that_never_answers`
        // in `crates/cli/tests/launch_running_instance.rs`.
        let _silent = UnixDatagram::bind(running_instance_socket(&data_dir)).unwrap();
        assert!(
            !deliver_to(&data_dir, "zed-cli://nowhere"),
            "a socket that never answers cannot be trusted with the project"
        );
    }

    /// A cold start is silent — no socket file, or the file a crashed
    /// Flint left behind — while every other connect error reaches the
    /// user, including a data folder whose path is too long for a Unix
    /// socket. The decision is table-tested here; the long path goes
    /// through a real connect, the ordinary cases through the errors
    /// they produce, so a regression that prints the cold-start noise
    /// again or swallows the too-long path fails this test.
    #[test]
    fn only_errors_other_than_nobody_there_are_reported_to_the_user() {
        // The errors a cold start and a crashed Flint produce: silent.
        for kind in [io::ErrorKind::NotFound, io::ErrorKind::ConnectionRefused] {
            let error = io::Error::from(kind);
            assert_eq!(
                cannot_reach_message(Path::new("/data"), &error),
                None,
                "kind {kind:?} is the ordinary cold start and needs no message"
            );
        }

        // Any other error is shown, naming the socket it could not reach.
        for kind in [
            io::ErrorKind::InvalidInput,
            io::ErrorKind::PermissionDenied,
            io::ErrorKind::AddrInUse,
        ] {
            let error = io::Error::from(kind);
            let message = cannot_reach_message(Path::new("/data/zed-dev.sock"), &error)
                .expect("an error other than nobody-there reaches the user");
            assert!(
                message.starts_with("cannot reach a running Flint on /data/zed-dev.sock: "),
                "the message names the socket: {message}"
            );
        }

        // A data folder whose socket path is too long for a Unix socket:
        // reaches nobody, falls back to starting its own copy, and the
        // error is reported. Cyrillic letters take two bytes each and the
        // emoji four, so the byte limit arrives early; each part stays
        // short enough for the file system.
        let directory = tempfile::tempdir().unwrap();
        let mut long_data_dir = directory.path().to_path_buf();
        for _ in 0..30 {
            long_data_dir = long_data_dir.join("данные🙂");
            std::fs::create_dir(&long_data_dir).unwrap();
        }
        let target = running_instance_socket(&long_data_dir);
        let probe = UnixDatagram::unbound().unwrap();
        let error = probe
            .connect(&target)
            .err()
            .expect("a path too long for a Unix socket cannot be connected to");
        let message = cannot_reach_message(&target, &error)
            .expect("the too-long path is reported, not swallowed");
        assert!(
            message.contains("cannot reach a running Flint"),
            "the user sees why the running Flint was not reached: {message}"
        );
        assert!(
            !deliver_to(&long_data_dir, "zed-cli://nowhere"),
            "a folder no socket can be bound in starts its own Flint"
        );
    }
}
