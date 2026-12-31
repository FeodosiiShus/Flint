//! Waiting for the Flint that a `cli` call was handed to.

use std::{
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

/// How long `cli` waits for the Flint it handed the project to before it
/// reports that nobody answered. A starting Flint connects back once its
/// window exists, which takes seconds, never minutes.
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(30);

/// Waits until the receiver thread heard from Flint. Without a bound, a
/// Flint that ended at once — a second copy on a data folder a Flint
/// already uses — would leave `cli` waiting for a handshake that never
/// comes. `sender` is the receiver thread itself; dropping it at the
/// deadline ends the process, which is the report the user gets.
pub(crate) fn wait_for_flint(
    sender: &JoinHandle<anyhow::Result<()>>,
    flint_answered: &AtomicBool,
    data_dir: &Path,
) -> anyhow::Result<()> {
    let deadline = Instant::now() + HANDSHAKE_TIMEOUT;
    while !flint_answered.load(Ordering::Acquire) && !sender.is_finished() {
        if Instant::now() >= deadline {
            anyhow::bail!(
                "Flint did not answer this call within {}s: \
                 no Flint opened the project in {}. \
                 Another Flint may already use that data folder.",
                HANDSHAKE_TIMEOUT.as_secs(),
                data_dir.display()
            );
        }
        thread::sleep(Duration::from_millis(25));
    }
    Ok(())
}
