use std::{
    fs::{File, OpenOptions, TryLockError},
    io::{ErrorKind, Write},
    net::{Ipv4Addr, SocketAddr, SocketAddrV4, TcpListener, TcpStream},
    path::Path,
    sync::OnceLock,
    thread,
    time::Duration,
};

use release_channel::ReleaseChannel;

const LOCALHOST: Ipv4Addr = Ipv4Addr::new(127, 0, 0, 1);
const CONNECT_TIMEOUT: Duration = Duration::from_millis(10);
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
    let mut lock = match lock_data_dir(data_dir) {
        Ok(lock) => Some(lock),
        Err(TryLockError::WouldBlock) => return None,
        Err(TryLockError::Error(error)) => {
            log::error!("Failed to lock the data directory: {error}");
            None
        }
    };

    // Without a lock this copy shares a database with any Flint that holds
    // one, and the port cannot tell the folders apart. Something already
    // listening on the port there is a Flint of this user running somewhere
    // — busy or not — or another program there by chance, which nobody can
    // tell from the outside. The port being held is therefore the only
    // signal left: it keeps this copy off every database, at the cost of a
    // start when the holder is no Flint, never of a shared database.
    let listener = match TcpListener::bind(address) {
        Ok(listener) => listener,

        Err(err) => {
            log::warn!("Error binding to single instance port: {err}");
            if lock.is_none() && port_is_held(address) {
                return None;
            }
            // The lock above is what keeps two copies off one database, so
            // it alone decides here when this copy holds it.
            return Some(InstanceClaim { _lock: lock.take() });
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

/// Whether something holds `address_where`, or the probe cannot prove
/// that nothing does. Only asked when this copy holds no lock of its data
/// folder: a Flint too busy to answer the handshake still holds the port,
/// and this copy must not write beside it. A silent holder that is no
/// Flint — another program there by chance — also holds it, which keeps
/// this copy out; that costs a start, never a database. Nothing outside
/// can tell the two apart: a busy Flint answers no handshake either.
///
/// Only a refused connection proves the port free. A probe that times out
/// proves nothing — a live holder's backlog may merely be full for a
/// moment — so it is retried a bounded number of times, and a port still
/// undetermined after that counts as held: refusing a start costs a
/// start, freeing the port beside a live holder would share a database.
fn port_is_held(address_where: SocketAddr) -> bool {
    for _ in 0..3 {
        match TcpStream::connect_timeout(&address_where, CONNECT_TIMEOUT) {
            Ok(_) => return true,
            Err(error) if error.kind() == ErrorKind::ConnectionRefused => return false,
            Err(error) => {
                log::warn!(
                    "Probing the single instance port at {address_where} did not decide: {error}"
                );
            }
        }
    }
    true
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

    /// A data folder whose lock file cannot be created — a directory of
    /// that name stands in its place — leaves nothing that keeps a second
    /// copy off the database of the running one but the port it holds. A
    /// Flint running there, busy or answering, holds the port, so the
    /// second copy does not start. Nothing is held there, and the copy
    /// starts on its own folder: the lock failure alone keeps it off
    /// nothing.
    #[test]
    fn a_second_flint_does_not_start_when_the_lock_failed_and_a_flint_holds_the_port() {
        let data_dir = tempfile::tempdir().expect("a temporary directory can be made");
        let lock_name = format!(
            "instance-{}.lock",
            release_channel::RELEASE_CHANNEL.dev_name()
        );
        std::fs::create_dir(data_dir.path().join(lock_name))
            .expect("a directory can be made in place of the lock file");

        let (_busy_flint, address) = silent_listener();
        assert!(
            claim_instance(address, data_dir.path()).is_none(),
            "the running Flint holds the port, so this copy must not use its database"
        );

        let (listener, free) = silent_listener();
        drop(listener);
        assert!(
            claim_instance(free, data_dir.path()).is_some(),
            "nothing holds the port, so this copy starts on its own folder"
        );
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
