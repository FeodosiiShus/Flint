#![forbid(
    clippy::excessive_nesting,
    clippy::let_underscore_must_use,
    clippy::mod_module_files,
    clippy::too_many_lines
)]
#![cfg_attr(dylint_lib = "lints", forbid(file_too_long))]
#![cfg(target_os = "macos")]
#![allow(
    clippy::disallowed_methods,
    reason = "nothing here is async, so std::process::Command is fine"
)]

use std::{
    fs, io,
    os::unix::fs::PermissionsExt as _,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::atomic::{AtomicU64, Ordering},
    thread,
    time::{Duration, Instant},
};

static NEXT_BUNDLE_ID: AtomicU64 = AtomicU64::new(0);

struct CliProcess {
    child: Child,
    stopped: bool,
}

impl CliProcess {
    fn stop(&mut self) -> io::Result<()> {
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
fn write_bundle(directory: &Path) -> (PathBuf, PathBuf) {
    let app = directory.join("FakeFlint.app");
    let contents = app.join("Contents");
    let executable = contents.join("MacOS/flint");
    let cli = contents.join("MacOS/cli");
    let recorded = directory.join("launch-record");
    fs::create_dir_all(executable.parent().unwrap()).unwrap();
    let identifier = format!(
        "dev.flint.test.fake-flint.{}.{}",
        std::process::id(),
        NEXT_BUNDLE_ID.fetch_add(1, Ordering::Relaxed)
    );
    fs::write(
        contents.join("Info.plist"),
        format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleExecutable</key><string>flint</string>
  <key>CFBundleIdentifier</key><string>{identifier}</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>0.0.1</string>
  <key>CFBundleVersion</key><string>1</string>
  <key>LSUIElement</key><true/>
</dict>
</plist>
"#
        ),
    )
    .unwrap();
    fs::write(
        &executable,
        format!(
            "#!/bin/sh\n{{\n  printf 'PPID=%s\\n' \"$PPID\"\n  for arg in \"$@\"; do printf 'ARG=%s\\n' \"$arg\"; done\n}} > '{recorded}.part'\nmv '{recorded}.part' '{recorded}'\n",
            recorded = recorded.display()
        ),
    )
    .unwrap();
    fs::copy(env!("CARGO_BIN_EXE_cli"), &cli).unwrap();
    fs::set_permissions(&executable, fs::Permissions::from_mode(0o755)).unwrap();
    fs::set_permissions(&cli, fs::Permissions::from_mode(0o755)).unwrap();
    (cli, recorded)
}

#[expect(clippy::unwrap_used, reason = "Has to return an error")]
fn launch_and_record(user_data_dir: Option<&Path>) -> (u32, Vec<String>) {
    let directory = tempfile::tempdir().unwrap();
    let (cli, recorded) = write_bundle(directory.path());
    let project = directory.path().join("project");
    fs::create_dir(&project).unwrap();
    let mut command = Command::new(&cli);
    if let Some(directory) = user_data_dir {
        command.arg("--user-data-dir").arg(directory);
    }
    command
        .arg(&project)
        .env("ZED_ALLOW_ROOT", "true")
        .env_remove("ZED_ASKPASS_SOCKET")
        .stdout(Stdio::null());
    let child = command.spawn().unwrap();
    let cli_pid = child.id();
    let mut process = CliProcess {
        child,
        stopped: false,
    };
    let deadline = Instant::now() + Duration::from_secs(20);
    while !recorded.exists() {
        if let Some(status) = process.child.try_wait().unwrap() {
            panic!("cli exited with {status} before launching the app");
        }
        assert!(
            Instant::now() < deadline,
            "timed out waiting for the app to launch"
        );
        thread::sleep(Duration::from_millis(100));
    }
    let lines = fs::read_to_string(&recorded)
        .unwrap()
        .lines()
        .map(str::to_owned)
        .collect();
    process.stop().unwrap();
    (cli_pid, lines)
}

fn user_data_dir_argument<'a>(lines: &'a [String]) -> Option<&'a str> {
    let mut arguments = lines.iter().filter_map(|line| line.strip_prefix("ARG="));
    while let Some(argument) = arguments.next() {
        if argument == "--user-data-dir" {
            return arguments.next();
        }
        if let Some(directory) = argument.strip_prefix("--user-data-dir=") {
            return Some(directory);
        }
    }
    None
}

#[test]
fn bundled_app_forwards_user_data_dir() {
    let directory = tempfile::tempdir().unwrap();
    let data_dir = directory.path().join("flint-test");
    let (_, lines) = launch_and_record(Some(&data_dir));
    let expected = data_dir.to_str().unwrap();
    assert_eq!(
        user_data_dir_argument(&lines),
        Some(expected),
        "launched arguments: {lines:?}"
    );
}

#[test]
fn bundled_app_forwards_user_data_dir_with_spaces() {
    let directory = tempfile::tempdir().unwrap();
    let data_dir = directory.path().join("flint test data");
    let (_, lines) = launch_and_record(Some(&data_dir));
    let expected = data_dir.to_str().unwrap();
    assert_eq!(
        user_data_dir_argument(&lines),
        Some(expected),
        "launched arguments: {lines:?}"
    );
}

#[test]
fn bundled_app_without_user_data_dir_keeps_default_launch() {
    let (cli_pid, lines) = launch_and_record(None);
    assert_eq!(
        user_data_dir_argument(&lines),
        None,
        "launched arguments: {lines:?}"
    );
    let parent = lines
        .iter()
        .find_map(|line| line.strip_prefix("PPID="))
        .and_then(|pid| pid.parse::<u32>().ok())
        .unwrap();
    assert_ne!(
        parent, cli_pid,
        "the default launch spawned the app directly instead of through LaunchServices"
    );
}
