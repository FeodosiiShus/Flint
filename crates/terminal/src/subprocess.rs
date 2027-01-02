use std::{path::PathBuf, process::ExitStatus, sync::Arc, time::Duration};

use collections::HashMap;
use futures::channel::mpsc::UnboundedSender;
use futures::io::AsyncReadExt as _;
use gpui::{BackgroundExecutor, Task};
use parking_lot::Mutex;
use util::ResultExt as _;
use vte::ansi::{Processor, StdSyncHandler};

use super::{AlacrittyTermLock, PtyEvent, TerminalBackendEvent};

type BoxedReader = Box<dyn futures::io::AsyncRead + Unpin + Send>;

pub(super) struct SubprocessCommand {
    pub(super) program: String,
    pub(super) args: Vec<String>,
    pub(super) env: HashMap<String, String>,
    pub(super) working_directory: Option<PathBuf>,
}

pub(super) struct SubprocessIo<'a> {
    pub(super) term: Arc<AlacrittyTermLock>,
    pub(super) events_tx: UnboundedSender<PtyEvent>,
    pub(super) executor: &'a BackgroundExecutor,
}

/// Owns a non-PTY subprocess and the background task pumping its output
/// into the terminal emulator. Used by headless hosts (e.g. the eval CLI) where
/// PTY allocation fails with `ENOTTY`. Dropping this kills the child.
pub(super) struct SubprocessHandle {
    child: Arc<Mutex<Option<util::process::Child>>>,
    _reader: Task<()>,
}

impl SubprocessHandle {
    pub(super) fn kill(&self) {
        if let Some(child) = self.child.lock().as_mut() {
            child.kill().log_err();
        }
    }
}

/// Spawns `program`/`args` as a plain subprocess with piped stdout/stderr and
/// drives its output into `term`, mirroring what the Alacritty event loop does
/// for a PTY but without one. Used when [`HeadlessTerminal`] is enabled.
pub(super) fn spawn_subprocess(
    command: SubprocessCommand,
    io: SubprocessIo<'_>,
) -> anyhow::Result<SubprocessHandle> {
    use std::process::Stdio;

    let SubprocessCommand {
        program,
        args,
        env,
        working_directory,
    } = command;
    let SubprocessIo {
        term,
        events_tx,
        executor,
    } = io;

    let mut command = util::command::new_std_command(&program);
    command.args(&args);
    command.envs(&env);
    if let Some(directory) = &working_directory {
        command.current_dir(directory);
    }

    let mut child =
        util::process::Child::spawn(command, Stdio::null(), Stdio::piped(), Stdio::piped())?;
    let stdout = child
        .stdout
        .take()
        .map(|reader| Box::new(reader) as BoxedReader);
    let stderr = child
        .stderr
        .take()
        .map(|reader| Box::new(reader) as BoxedReader);
    let child = Arc::new(Mutex::new(Some(child)));

    let reader = executor.spawn({
        let child = child.clone();
        let executor = executor.clone();
        async move {
            // stdout and stderr are pumped concurrently, each through its own
            // parser; the shared term mutex serializes grid mutation.
            futures::future::join(
                pump_reader(stdout, term.clone(), events_tx.clone()),
                pump_reader(stderr, term, events_tx.clone()),
            )
            .await;

            // Both pipes are closed, so the child has exited or is about to.
            // Poll for its status without holding the lock across an await.
            let status = wait_for_child_status(child.clone(), &executor).await;
            child.lock().take();
            let event = status.map_or(TerminalBackendEvent::Exit, TerminalBackendEvent::ChildExit);
            events_tx.unbounded_send(PtyEvent::Event(event, 0)).ok();
        }
    });

    Ok(SubprocessHandle {
        child,
        _reader: reader,
    })
}

async fn pump_reader(
    reader: Option<BoxedReader>,
    term: Arc<AlacrittyTermLock>,
    events_tx: UnboundedSender<PtyEvent>,
) {
    let Some(mut reader) = reader else { return };
    let mut processor = Processor::<StdSyncHandler>::new();
    let mut buffer = [0u8; 8192];
    let mut previous_byte_was_cr = false;
    loop {
        match reader.read(&mut buffer).await {
            Ok(0) => return,
            Err(error) => {
                log::warn!("failed to read subprocess output: {error}");
                return;
            }
            Ok(count) => {
                let Some(bytes) = buffer.get(..count) else {
                    log::warn!(
                        "subprocess output reader reported {count} bytes for a {} byte buffer",
                        buffer.len()
                    );
                    return;
                };
                let converted = convert_lf_to_crlf(bytes, &mut previous_byte_was_cr);
                {
                    let mut term = term.lock();
                    processor.advance(&mut *term, &converted);
                }
                events_tx
                    .unbounded_send(PtyEvent::Event(TerminalBackendEvent::Wakeup, 0))
                    .ok();
            }
        }
    }
}

async fn wait_for_child_status(
    child: Arc<Mutex<Option<util::process::Child>>>,
    executor: &BackgroundExecutor,
) -> Option<ExitStatus> {
    loop {
        let status = match child.lock().as_mut() {
            Some(child) => match child.try_status() {
                Ok(status) => status,
                Err(error) => {
                    log::warn!("failed to get subprocess exit status: {error}");
                    break None;
                }
            },
            None => Some(ExitStatus::default()),
        };
        match status {
            Some(status) => break Some(status),
            None => executor.timer(Duration::from_millis(20)).await,
        }
    }
}

/// Converts bare LFs into CRLFs so output captured from a pipe (rather than a
/// PTY) wraps correctly in Alacritty. A PTY's line discipline performs this
/// `ONLCR` translation for us; piped output (e.g. `ls` run outside a PTY) only
/// emits `\n`, which moves Alacritty's cursor down without returning it to
/// column zero and makes the rendered output look misaligned. Alacritty has no
/// setting for this, so we insert a `\r` before each `\n` that lacks one.
pub(super) fn convert_lf_to_crlf(bytes: &[u8], previous_byte_was_cr: &mut bool) -> Vec<u8> {
    let mut converted = Vec::with_capacity(bytes.len());
    for &byte in bytes {
        if byte == b'\n' && !*previous_byte_was_cr {
            converted.push(b'\r');
        }
        converted.push(byte);
        *previous_byte_was_cr = byte == b'\r';
    }
    converted
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_convert_lf_to_crlf_preserves_split_crlf() {
        let mut previous_byte_was_cr = false;
        assert_eq!(
            convert_lf_to_crlf(b"one\n", &mut previous_byte_was_cr),
            b"one\r\n"
        );
        assert!(!previous_byte_was_cr);

        let mut previous_byte_was_cr = false;
        assert_eq!(
            convert_lf_to_crlf(b"two\r", &mut previous_byte_was_cr),
            b"two\r"
        );
        assert!(previous_byte_was_cr);
        assert_eq!(
            convert_lf_to_crlf(b"\nthree", &mut previous_byte_was_cr),
            b"\nthree"
        );
        assert!(!previous_byte_was_cr);
    }
}
