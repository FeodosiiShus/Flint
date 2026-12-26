#![forbid(
    clippy::excessive_nesting,
    clippy::let_underscore_must_use,
    clippy::mod_module_files,
    clippy::too_many_lines
)]
#![cfg_attr(dylint_lib = "lints", forbid(file_too_long))]
#![expect(
    clippy::unwrap_used,
    reason = "Older code, has to return errors instead"
)]
#![cfg(unix)]
#![allow(
    clippy::disallowed_methods,
    reason = "nothing here is async, so std::process::Command is fine"
)]

use std::{
    fs,
    os::unix::fs::PermissionsExt as _,
    path::{Path, PathBuf},
    process::Command,
    thread,
    time::Duration,
};

fn write_executable(path: &Path, contents: &str) {
    fs::write(path, contents).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

/// Creates a program to start in place of Flint, which records its environment in a file.
fn fake_flint(directory: &Path) -> (PathBuf, PathBuf) {
    let program = directory.join("fake-flint");
    let recorded = directory.join("environment");
    write_executable(
        &program,
        &format!(
            "#!/bin/sh\nenv > '{path}.part'\nmv '{path}.part' '{path}'\n",
            path = recorded.display()
        ),
    );
    (program, recorded)
}

#[track_caller]
fn assert_free_of_git_command(environment: &str) {
    assert!(environment.contains("KEPT=yes"), "{environment}");
    for variable in ["GIT_INDEX_FILE=", "GIT_DIR=", "GIT_PREFIX=", "GIT_AUTHOR_"] {
        assert!(
            !environment.lines().any(|line| line.starts_with(variable)),
            "Flint started with {variable}:\n{environment}"
        );
    }
}

#[test]
fn flint_started_as_the_editor_of_a_commit_does_not_inherit_its_index() {
    let directory = tempfile::tempdir().unwrap();
    let (program, recorded) = fake_flint(directory.path());
    let main = directory.path().join("main");
    let linked = directory.path().join("linked");
    fs::create_dir(&main).unwrap();
    // A linked worktree, because Git sets GIT_DIR only there.
    let editor = directory.path().join("editor");
    write_executable(
        &editor,
        &format!(
            "#!/bin/sh\nexec '{}' --foreground --user-data-dir '{}' --flint '{}' \"$1\"\n",
            env!("CARGO_BIN_EXE_cli"),
            directory.path().join("data").display(),
            program.display(),
        ),
    );
    let git = |folder: &Path, arguments: &[&str]| {
        let output = Command::new("git")
            .args(arguments)
            .current_dir(folder)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_SYSTEM", "/dev/null")
            .env("GIT_EDITOR", &editor)
            .env("ZED_ALLOW_ROOT", "true")
            .env("KEPT", "yes")
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "git {arguments:?} failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    };
    git(&main, &["init", "-b", "main"]);
    git(&main, &["config", "user.name", "Me"]);
    git(&main, &["config", "user.email", "me@example.com"]);
    fs::write(main.join("file.txt"), "one").unwrap();
    git(&main, &["add", "."]);
    git(&main, &["commit", "-m", "first"]);
    git(&main, &["worktree", "add", linked.to_str().unwrap()]);
    fs::write(linked.join("file.txt"), "two").unwrap();

    git(&linked, &["commit", "--amend", "--all"]);

    assert_free_of_git_command(&fs::read_to_string(recorded).unwrap());
}

#[test]
fn flint_started_in_the_background_does_not_inherit_the_index_of_a_commit() {
    let directory = tempfile::tempdir().unwrap();
    let (program, recorded) = fake_flint(directory.path());
    let mut cli = Command::new(env!("CARGO_BIN_EXE_cli"))
        .arg("--user-data-dir")
        .arg(directory.path().join("data"))
        .arg("--flint")
        .arg(&program)
        .env("ZED_ALLOW_ROOT", "true")
        .env("KEPT", "yes")
        .env("GIT_PREFIX", "")
        .env("GIT_INDEX_FILE", "/repository/.git/index.lock")
        .env("GIT_DIR", "/repository/.git")
        .spawn()
        .unwrap();
    for _ in 0..100 {
        if recorded.exists() {
            break;
        }
        thread::sleep(Duration::from_millis(100));
    }
    // It waits for an answer that the fake never gives.
    cli.kill().unwrap();
    cli.wait().unwrap();

    assert_free_of_git_command(&fs::read_to_string(recorded).unwrap());
}
