#![forbid(
    clippy::excessive_nesting,
    clippy::let_underscore_must_use,
    clippy::mod_module_files,
    clippy::too_many_lines
)]
#![cfg_attr(dylint_lib = "lints", forbid(file_too_long))]
#![cfg(unix)]
#![allow(
    clippy::disallowed_methods,
    reason = "nothing here is async, so std::process::Command is fine"
)]

use std::{
    fs,
    os::unix::{
        fs::PermissionsExt as _,
        net::{UnixDatagram, UnixListener},
    },
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant},
};

use cli::{CliRequest, CliResponse, IpcHandshake, ipc};

const DEADLINE: Duration = Duration::from_secs(20);

/// `cli` waits 30s for Flint to answer before it reports that nobody did;
/// a test for that wait has to outlast it.
const HANDSHAKE_DEADLINE: Duration = Duration::from_secs(45);

struct CliProcess {
    child: Child,
    stopped: bool,
}

impl CliProcess {
    fn stop(&mut self) -> std::io::Result<()> {
        if self.stopped {
            return Ok(());
        }
        if self.child.try_wait()?.is_none() {
            self.child.kill()?;
            self.child.wait()?;
        }
        self.stopped = true;
        Ok(())
    }
}

impl Drop for CliProcess {
    fn drop(&mut self) {
        match self.stop() {
            Ok(()) => {}
            Err(error) if thread::panicking() => {
                eprintln!("failed to stop the cli process: {error}");
            }
            Err(error) => panic!("failed to stop the cli process: {error}"),
        }
    }
}

#[expect(clippy::unwrap_used, reason = "Has to return an error")]
fn write_executable(path: &Path, contents: &str) {
    fs::write(path, contents).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

/// A program standing in for Flint, recording every time it is started.
fn fake_flint(directory: &Path) -> (PathBuf, PathBuf) {
    let program = directory.join("fake-flint");
    let recorded = directory.join("flint-started");
    write_executable(
        &program,
        &format!(
            "#!/bin/sh\nprintf 'started\\n' >> '{path}'",
            path = recorded.display()
        ),
    );
    (program, recorded)
}

fn socket_path(data_dir: &Path) -> PathBuf {
    data_dir.join(format!(
        "zed-{}.sock",
        *release_channel::RELEASE_CHANNEL_NAME
    ))
}

/// The user's second call: `cli --user-data-dir <dir> --flint <fake> <project>`.
#[expect(clippy::unwrap_used, reason = "Has to return an error")]
fn run_cli(directory: &Path, data_dir: &Path, flint: &Path) -> CliProcess {
    let project = directory.join("project-b");
    fs::create_dir_all(&project).unwrap();
    let child = Command::new(env!("CARGO_BIN_EXE_cli"))
        .arg("--user-data-dir")
        .arg(data_dir)
        .arg("--flint")
        .arg(flint)
        .arg(&project)
        .env("ZED_ALLOW_ROOT", "true")
        .env_remove("ZED_ASKPASS_SOCKET")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    CliProcess {
        child,
        stopped: false,
    }
}

/// What a running Flint answers a `cli` call with: connects back to the
/// one-shot server named in the delivered url and reports the project.
#[expect(clippy::unwrap_used, reason = "Has to return an error")]
fn answer_cli(url: &str) -> Vec<String> {
    let server_name = url
        .strip_prefix("zed-cli://")
        .expect("the delivered url names the cli server");
    let handshake = ipc::IpcSender::<IpcHandshake>::connect(server_name.to_string()).unwrap();
    let (request_tx, request_rx) = ipc::channel::<CliRequest>().unwrap();
    let (response_tx, response_rx) = ipc::channel::<CliResponse>().unwrap();
    handshake
        .send(IpcHandshake {
            requests: request_tx,
            responses: response_rx,
        })
        .unwrap();
    let request = request_rx.recv().unwrap();
    let CliRequest::Open { paths, .. } = request else {
        panic!("the running Flint got something other than an open request");
    };
    response_tx.send(CliResponse::Exit { status: 0 }).unwrap();
    paths
}

#[track_caller]
fn wait_for_exit(process: &mut CliProcess) -> i32 {
    let deadline = Instant::now() + DEADLINE;
    loop {
        if let Some(status) = process
            .child
            .try_wait()
            .expect("can wait for the cli process")
        {
            process.stopped = true;
            return status.code().unwrap_or(-1);
        }
        assert!(
            Instant::now() < deadline,
            "cli did not finish: it waits for a Flint that nobody started, or for one that never answers"
        );
        thread::sleep(Duration::from_millis(50));
    }
}

/// A Flint already running with this data folder opens the project the user
/// named, and no second process is started. This is #603.
#[test]
fn cli_with_a_data_dir_opens_the_project_in_the_flint_that_uses_it() {
    let directory = tempfile::tempdir().unwrap();
    let data_dir = directory.path().join("data");
    fs::create_dir(&data_dir).unwrap();
    let (flint, flint_started) = fake_flint(directory.path());
    let project_b = directory.path().join("project-b");
    fs::create_dir(&project_b).unwrap();

    // The Flint that is already running: reachable on the socket of its data folder.
    let listener = UnixDatagram::bind(socket_path(&data_dir)).unwrap();
    listener
        .set_read_timeout(Some(Duration::from_millis(200)))
        .unwrap();

    let mut cli = run_cli(directory.path(), &data_dir, &flint);

    // The url the running Flint receives from this call, whenever it arrives.
    let mut delivered = Vec::new();
    let mut buf = [0u8; 4096];
    let deadline = Instant::now() + DEADLINE;
    while delivered.is_empty() {
        match listener.recv_from(&mut buf) {
            Ok((len, sender)) => {
                delivered.extend_from_slice(&buf[..len]);
                let Some(sender_path) = sender.as_pathname() else {
                    panic!("the cli call did not arrive from a socket");
                };
                listener
                    .send_to(b"ok", sender_path)
                    .expect("the cli call can be answered");
            }
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                assert!(
                    !flint_started.exists(),
                    "a second Flint was started although one runs with this data folder"
                );
                assert!(
                    Instant::now() < deadline,
                    "the project was never handed to the running Flint"
                );
                assert!(
                    cli.child.try_wait().unwrap().is_none(),
                    "cli ended before the running Flint could open the project"
                );
            }
            Err(error) => panic!("receiving on the running Flint's socket: {error}"),
        }
    }
    let url = String::from_utf8(delivered).unwrap();
    let paths = answer_cli(&url);
    assert_eq!(paths.len(), 1, "one project was handed over: {paths:?}");
    assert!(
        Path::new(&paths[0]).ends_with("project-b"),
        "the running Flint was asked to open something else: {paths:?}"
    );

    assert_eq!(wait_for_exit(&mut cli), 0, "cli reports the opening");
    assert!(
        !flint_started.exists(),
        "a second Flint was started beside the running one"
    );
}

/// A Flint running with another data folder does not receive the call: this
/// one starts its own, as the user asked with `--user-data-dir`.
#[test]
fn cli_with_a_data_dir_starts_its_own_flint_when_another_one_runs() {
    let directory = tempfile::tempdir().unwrap();
    let other_data_dir = directory.path().join("other-data");
    let data_dir = directory.path().join("data");
    fs::create_dir(&other_data_dir).unwrap();
    fs::create_dir(&data_dir).unwrap();
    let (flint, flint_started) = fake_flint(directory.path());

    // A Flint runs, but with another data folder: nothing listens on ours.
    let _other = UnixListener::bind(socket_path(&other_data_dir)).unwrap();

    let mut cli = run_cli(directory.path(), &data_dir, &flint);

    let deadline = Instant::now() + DEADLINE;
    while !flint_started.exists() {
        assert!(
            Instant::now() < deadline,
            "no Flint was started for this data folder"
        );
        assert!(
            cli.child.try_wait().unwrap().is_none(),
            "cli ended without starting a Flint for this data folder"
        );
        thread::sleep(Duration::from_millis(50));
    }
    cli.stop().unwrap();
}

/// A socket file left behind by a crashed Flint must not stop the start:
/// this call starts its own Flint instead of waiting for a dead one.
#[test]
fn cli_with_a_data_dir_starts_when_the_socket_is_left_behind_by_a_crashed_flint() {
    let directory = tempfile::tempdir().unwrap();
    let data_dir = directory.path().join("data");
    fs::create_dir(&data_dir).unwrap();
    let (flint, flint_started) = fake_flint(directory.path());

    // Bound once, then dropped without removing the file: the crash's remains.
    drop(UnixDatagram::bind(socket_path(&data_dir)).unwrap());

    let mut cli = run_cli(directory.path(), &data_dir, &flint);

    let deadline = Instant::now() + DEADLINE;
    while !flint_started.exists() {
        assert!(
            Instant::now() < deadline,
            "cli waits for the crashed Flint instead of starting a new one"
        );
        assert!(
            cli.child.try_wait().unwrap().is_none(),
            "cli ended without starting a Flint after the crash"
        );
        thread::sleep(Duration::from_millis(50));
    }
    cli.stop().unwrap();
}

/// Something holds the socket of this data folder but never answers: the
/// call must not wait for it forever. `cli` starts its own Flint instead.
#[test]
fn cli_with_a_data_dir_does_not_wait_for_a_socket_that_never_answers() {
    let directory = tempfile::tempdir().unwrap();
    let data_dir = directory.path().join("data");
    fs::create_dir(&data_dir).unwrap();
    let (flint, flint_started) = fake_flint(directory.path());

    // Bound and held, but never read from and never answered.
    let _silent = UnixDatagram::bind(socket_path(&data_dir)).unwrap();

    let mut cli = run_cli(directory.path(), &data_dir, &flint);

    let deadline = Instant::now() + DEADLINE;
    while !flint_started.exists() {
        assert!(
            Instant::now() < deadline,
            "cli waits for a socket that never answers instead of starting its own Flint"
        );
        assert!(
            cli.child.try_wait().unwrap().is_none(),
            "cli ended without starting a Flint for this data folder"
        );
        thread::sleep(Duration::from_millis(50));
    }
    cli.stop().unwrap();
}

/// The Flint this call starts ends at once without ever connecting back —
/// on the published app that is the second copy the single-instance check
/// ends. `cli` must report that instead of waiting for it forever.
#[test]
fn cli_ends_when_the_flint_it_started_never_answers() {
    let directory = tempfile::tempdir().unwrap();
    let data_dir = directory.path().join("data");
    fs::create_dir(&data_dir).unwrap();
    let (flint, _flint_started) = fake_flint(directory.path());

    let mut cli = run_cli(directory.path(), &data_dir, &flint);

    // `cli` gives Flint 30s to answer before it reports the failure.
    let deadline = Instant::now() + HANDSHAKE_DEADLINE;
    let status = loop {
        if let Some(status) = cli.child.try_wait().unwrap() {
            cli.stopped = true;
            break status.code().unwrap_or(-1);
        }
        assert!(
            Instant::now() < deadline,
            "cli did not finish: it waits for a Flint that never answers"
        );
        thread::sleep(Duration::from_millis(50));
    };
    assert_ne!(
        status, 0,
        "cli reported success although no Flint ever answered its call"
    );
}
