use std::{
    fs::{File, OpenOptions, TryLockError},
    io::{Read, Write},
    net::{Ipv4Addr, SocketAddr, SocketAddrV4, TcpListener, TcpStream},
    path::Path,
    sync::OnceLock,
    thread,
    time::Duration,
};

use release_channel::ReleaseChannel;

const LOCALHOST: Ipv4Addr = Ipv4Addr::new(127, 0, 0, 1);
const CONNECT_TIMEOUT: Duration = Duration::from_millis(10);
const RECEIVE_TIMEOUT: Duration = Duration::from_millis(35);
const SEND_TIMEOUT: Duration = Duration::from_millis(20);
const USER_BLOCK: u16 = 100;

fn address() -> SocketAddr {
    // SAFETY: `getuid` has no preconditions and always succeeds.
    let user_id = unsafe { libc::getuid() };
    let port = port(*release_channel::RELEASE_CHANNEL, user_id);
    SocketAddr::V4(SocketAddrV4::new(LOCALHOST, port))
}

fn port(channel: ReleaseChannel, user_id: u32) -> u16 {
    // These port numbers are offset by the user ID to avoid conflicts between
    // different users on the same machine. In addition to that the ports for each
    // release channel are spaced out by 100 to avoid conflicts between different
    // users running different release channels on the same machine. This ends up
    // interleaving the ports between different users and different release channels.
    //
    // On macOS user IDs start at 501 and on Linux they start at 1000. The first user
    // on a Mac with ID 501 running a dev channel build will use port 44238, and the
    // second user with ID 502 will use port 44239, and so on. User 501 will use ports
    // 44338, 44438, and 44538 for the preview, stable, and nightly channels,
    // respectively. User 502 will use ports 44339, 44439, and 44539 for the preview,
    // stable, and nightly channels, respectively.
    let port = match channel {
        ReleaseChannel::Dev => 43737,
        ReleaseChannel::Preview => 43737 + USER_BLOCK,
        ReleaseChannel::Stable => 43737 + (2 * USER_BLOCK),
        ReleaseChannel::Nightly => 43737 + (3 * USER_BLOCK),
    };
    // Ensure that the user ID is not too large to avoid overflow when
    // calculating the port number. This seems unlikely but it doesn't
    // hurt to be safe.
    let max_user_id = u32::from(u16::MAX - port);
    port + (user_id % max_user_id) as u16
}

fn instance_handshake() -> &'static str {
    match *release_channel::RELEASE_CHANNEL {
        ReleaseChannel::Dev => "Flint Editor Dev Instance Running",
        ReleaseChannel::Nightly => "Flint Editor Nightly Instance Running",
        ReleaseChannel::Preview => "Flint Editor Preview Instance Running",
        ReleaseChannel::Stable => "Flint Editor Stable Instance Running",
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IsOnlyInstance {
    Yes,
    No,
}

/// Runs the check `main` asks for: the published app always, a development
/// build that is not bundled never, a stateless run never.
pub fn ensure_only_instance_for_current_build() -> IsOnlyInstance {
    if !should_be_the_only_instance(
        *release_channel::RELEASE_CHANNEL,
        option_env!("ZED_BUNDLE").as_deref() == Some("true"),
        *zed_env_vars::ZED_STATELESS,
    ) {
        return IsOnlyInstance::Yes;
    }
    ensure_only_instance()
}

pub fn ensure_only_instance() -> IsOnlyInstance {
    static CLAIM: OnceLock<InstanceClaim> = OnceLock::new();
    match claim_instance(address(), paths::data_dir()) {
        Some(claim) => {
            // Held until the process ends.
            CLAIM.get_or_init(|| claim);
            IsOnlyInstance::Yes
        }
        None => IsOnlyInstance::No,
    }
}

/// What makes this process the one Flint that runs.
pub(crate) struct InstanceClaim {
    /// Locked until it is closed, so also when the process crashes.
    _lock: Option<File>,
}

/// Whether this copy must be the only one on its data folder.
///
/// The published app is built with the `dev` channel, so it is told apart from a
/// development build by being bundled. A stateless run writes to no shared
/// database and never checks.
pub(crate) fn should_be_the_only_instance(
    channel: ReleaseChannel,
    bundled: bool,
    stateless: bool,
) -> bool {
    !stateless && (bundled || channel != ReleaseChannel::Dev)
}

/// Returns `None` if another Flint runs on this data folder.
///
/// The lock of the data folder decides, because every copy asks on the same
/// port: a copy with another data folder has a database of its own and may
/// start beside the running one.
pub(crate) fn claim_instance(address: SocketAddr, data_dir: &Path) -> Option<InstanceClaim> {
    // A busy Flint doesn't answer in time, but it keeps its lock.
    let lock = match lock_data_dir(data_dir) {
        Ok(lock) => Some(lock),
        Err(TryLockError::WouldBlock) => return None,
        Err(TryLockError::Error(error)) => {
            log::error!("Failed to lock the data directory: {error}");
            None
        }
    };

    let listener = match TcpListener::bind(address) {
        Ok(listener) => listener,

        Err(err) => {
            log::warn!("Error binding to single instance port: {err}");
            // The port may be held by a Flint with another data folder, or by
            // another program by chance. The lock above is what keeps two
            // copies off one database, so it alone decides here — unless
            // there is no lock: then only a Flint answering the handshake
            // on this folder's port keeps this copy off its database.
            if lock.is_none() && check_got_handshake(address) {
                return None;
            }
            return Some(InstanceClaim { _lock: lock });
        }
    };

    let answering = thread::Builder::new()
        .name("EnsureSingleton".to_string())
        .spawn(move || {
            for stream in listener.incoming() {
                let mut stream = match stream {
                    Ok(stream) => stream,
                    Err(_) => return,
                };

                _ = stream.set_nodelay(true);
                _ = stream.set_read_timeout(Some(SEND_TIMEOUT));
                _ = stream.write_all(instance_handshake().as_bytes());
            }
        });
    if let Err(error) = answering {
        log::error!("Failed to answer later launches: {error}");
    }

    Some(InstanceClaim { _lock: lock })
}

/// Each release channel has a database of its own, so also a lock of its own.
fn lock_data_dir(data_dir: &Path) -> Result<File, TryLockError> {
    let name = format!(
        "instance-{}.lock",
        release_channel::RELEASE_CHANNEL.dev_name()
    );
    let file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(data_dir.join(name))
        .map_err(TryLockError::Error)?;
    file.try_lock()?;
    Ok(file)
}

/// Whether a Flint answers the handshake on `address_where`. Only asked
/// when this copy holds no lock of its data folder, so it cannot tell the
/// folders apart by the lock.
fn check_got_handshake(address_where: SocketAddr) -> bool {
    let mut stream = match TcpStream::connect_timeout(&address_where, CONNECT_TIMEOUT) {
        Ok(stream) => stream,
        Err(_) => return false,
    };
    if let Err(error) = stream.set_read_timeout(Some(RECEIVE_TIMEOUT)) {
        log::warn!("Connected to single instance port but no read timeout: {error}");
        return false;
    }
    let mut buf = vec![0u8; instance_handshake().len()];
    if let Err(err) = stream.read_exact(&mut buf) {
        log::warn!("Connected to single instance port but failed to read: {err}");
        return false;
    }
    if buf == instance_handshake().as_bytes() {
        log::info!("Got instance handshake");
        return true;
    }
    log::warn!("Got wrong instance handshake value");
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};

    /// A port that was free a moment ago.
    fn free_address() -> SocketAddr {
        SocketAddr::V4(SocketAddrV4::new(LOCALHOST, 0))
    }

    /// Takes connections and never answers, like a Flint that is busy or another program.
    fn silent_listener() -> (TcpListener, SocketAddr) {
        let listener = TcpListener::bind(free_address()).expect("a port is free");
        let address = listener.local_addr().expect("the listener has an address");
        (listener, address)
    }

    #[test]
    fn a_second_flint_does_not_start_beside_a_busy_one() {
        let data_dir = tempfile::tempdir().expect("a temporary directory can be made");
        let _first = claim_instance(free_address(), data_dir.path()).expect("nothing runs yet");
        let (_busy, address) = silent_listener();
        assert!(claim_instance(address, data_dir.path()).is_none());
    }

    /// When the lock of the data folder itself could not be taken, the
    /// handshake is the only thing left that can keep a second copy off the
    /// database of the running one.
    #[test]
    fn a_second_flint_does_not_start_when_the_lock_failed_and_a_flint_answers() {
        let data_dir = tempfile::tempdir().expect("a temporary directory can be made");
        // A data folder whose lock file cannot be created: a directory of
        // that name stands in its place.
        let lock_name = format!(
            "instance-{}.lock",
            release_channel::RELEASE_CHANNEL.dev_name()
        );
        std::fs::create_dir(data_dir.path().join(lock_name))
            .expect("a directory can be made in place of the lock file");

        let listener = TcpListener::bind(free_address()).expect("a port is free");
        let address = listener.local_addr().expect("the listener has an address");
        let answer = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("a copy asks");
            stream
                .write_all(instance_handshake().as_bytes())
                .expect("the handshake can be answered");
        });

        assert!(
            claim_instance(address, data_dir.path()).is_none(),
            "the running Flint answered, so this copy must not use its database"
        );
        answer.join().expect("the answering thread ends");
    }

    #[test]
    fn another_program_on_the_port_does_not_keep_flint_from_starting() {
        let data_dir = tempfile::tempdir().expect("a temporary directory can be made");
        let (_other_program, address) = silent_listener();
        assert!(claim_instance(address, data_dir.path()).is_some());
    }

    /// Every copy asks on the same port, so the copies differ only in their data folder:
    /// the one in use keeps the second copy out, a free folder lets a copy start, and
    /// once the running copy is gone – as after a crash, when its lock goes with the
    /// process – the next copy starts on the folder it used.
    #[test]
    fn a_second_flint_starts_on_a_free_data_folder_but_not_on_one_in_use() {
        let data_dir = tempfile::tempdir().expect("a temporary directory can be made");
        let other_data_dir = tempfile::tempdir().expect("a temporary directory can be made");
        let (listener, address) = silent_listener();
        drop(listener);

        let first = claim_instance(address, data_dir.path()).expect("nothing runs yet");
        assert!(
            claim_instance(address, data_dir.path()).is_none(),
            "a second copy on the same data folder writes to the database of the running one"
        );
        assert!(
            claim_instance(address, other_data_dir.path()).is_some(),
            "a copy with another data folder has a database of its own"
        );

        drop(first);
        assert!(
            claim_instance(address, data_dir.path()).is_some(),
            "the next copy starts on the folder once the running one is gone"
        );
    }

    /// The published app is built with the `dev` channel and bundled
    /// (`ZED_BUNDLE=true` in `script/bundle-mac`), and must be checked all the
    /// same. A development build that is not bundled stays excepted, and a
    /// stateless run never checks, because it writes to no shared database.
    #[test]
    fn the_published_app_must_be_the_only_instance_on_its_data_folder() {
        for (channel, bundled, stateless, checked) in [
            (ReleaseChannel::Dev, true, false, true),
            (ReleaseChannel::Dev, false, false, false),
            (ReleaseChannel::Dev, true, true, false),
            (ReleaseChannel::Preview, false, false, true),
            (ReleaseChannel::Stable, false, false, true),
            (ReleaseChannel::Nightly, false, false, true),
            (ReleaseChannel::Stable, true, true, false),
        ] {
            assert_eq!(
                should_be_the_only_instance(channel, bundled, stateless),
                checked,
                "channel {channel:?}, bundled {bundled}, stateless {stateless}"
            );
        }
    }

    /// Copies of different versions only find each other if they agree on the port.
    #[test]
    fn a_user_keeps_the_port_of_earlier_versions() {
        assert_eq!(port(ReleaseChannel::Dev, 501), 44238);
        assert_eq!(port(ReleaseChannel::Preview, 501), 44338);
        assert_eq!(port(ReleaseChannel::Stable, 501), 44438);
        assert_eq!(port(ReleaseChannel::Nightly, 501), 44538);
        assert_eq!(port(ReleaseChannel::Stable, 502), 44439);
        assert_eq!(port(ReleaseChannel::Stable, 0), 43937);
        assert_eq!(port(ReleaseChannel::Stable, 21597), 65534);
        assert_eq!(port(ReleaseChannel::Stable, 21598), 43937);
        assert_eq!(port(ReleaseChannel::Stable, u32::MAX), 54550);
    }

    /// Earlier versions took the user from the list of processes.
    #[test]
    fn the_user_is_the_one_that_the_process_list_names() {
        let process_id = sysinfo::get_current_pid().unwrap();
        let mut system = System::new();
        system.refresh_processes_specifics(
            ProcessesToUpdate::Some(&[process_id]),
            false,
            ProcessRefreshKind::nothing().with_user(UpdateKind::Always),
        );
        let user_id = **system.process(process_id).unwrap().user_id().unwrap();
        assert_eq!(
            address().port(),
            port(*release_channel::RELEASE_CHANNEL, user_id)
        );
    }
}
