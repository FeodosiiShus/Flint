#![forbid(
    clippy::excessive_nesting,
    clippy::mod_module_files,
    clippy::too_many_lines
)]
#![cfg_attr(
    dylint_lib = "lints",
    expect(file_too_long, reason = "at most 3479 lines")
)]
mod fake_fs_contract_tests;
mod fake_git_contract_tests;
mod fake_git_repo_tests;

use std::{
    collections::BTreeSet,
    io::Write,
    path::{Path, PathBuf},
    pin::Pin,
    sync::Arc,
    time::Duration,
};

use futures::{FutureExt, StreamExt};

use fs::*;
use gpui::{BackgroundExecutor, TestAppContext};
use rope::Rope;
use serde_json::json;
use tempfile::TempDir;
use text::LineEnding;
use util::path;

#[gpui::test]
async fn test_watcher_diagnostics_do_not_change_event_delivery(executor: BackgroundExecutor) {
    let fs = FakeFs::new(executor);
    let root = Path::new(path!("/root"));
    let file = root.join("file");
    fs.create_dir(root).await.unwrap();
    let (mut events, watcher) = fs.watch(root, Duration::ZERO).await;
    let recording = fs.record_watcher_diagnostics().unwrap();
    assert_eq!(
        recording.snapshot().watchers[0].roots[0].path,
        root.to_string_lossy()
    );
    assert!(recording.snapshot().events.is_empty());

    fs.write(&file, b"first").await.unwrap();
    let batch = events.next().await.unwrap();
    assert!(batch.iter().any(|event| event.path == file));
    assert!(recording.snapshot().events.iter().any(|event| {
        event.operation == "event" && event.paths.contains(&file.to_string_lossy().into_owned())
    }));

    fs.simulate_watcher_overflow(root);
    let batch = events.next().await.unwrap();
    assert!(
        batch
            .iter()
            .any(|event| event.kind == Some(PathEventKind::Rescan))
    );
    assert!(recording.snapshot().events.iter().any(|event| event.rescan));

    drop(recording);
    fs.write(&file, b"second").await.unwrap();
    let batch = events.next().await.unwrap();
    assert!(batch.iter().any(|event| event.path == file));
    assert!(
        fs.record_watcher_diagnostics()
            .unwrap()
            .snapshot()
            .events
            .is_empty()
    );
    drop(events);
    drop(watcher);
    assert!(
        fs.record_watcher_diagnostics().unwrap().snapshot().watchers[0]
            .roots
            .is_empty()
    );
}

#[gpui::test]
async fn test_fake_fs(executor: BackgroundExecutor) {
    let fs = FakeFs::new(executor.clone());
    fs.insert_tree(
        path!("/root"),
        json!({
            "dir1": {
                "a": "A",
                "b": "B"
            },
            "dir2": {
                "c": "C",
                "dir3": {
                    "d": "D"
                }
            }
        }),
    )
    .await;

    assert_eq!(
        fs.files(),
        vec![
            PathBuf::from(path!("/root/dir1/a")),
            PathBuf::from(path!("/root/dir1/b")),
            PathBuf::from(path!("/root/dir2/c")),
            PathBuf::from(path!("/root/dir2/dir3/d")),
        ]
    );

    fs.create_symlink(path!("/root/dir2/link-to-dir3").as_ref(), "./dir3".into())
        .await
        .unwrap();

    assert_eq!(
        fs.canonicalize(path!("/root/dir2/link-to-dir3").as_ref())
            .await
            .unwrap(),
        PathBuf::from(path!("/root/dir2/dir3")),
    );
    assert_eq!(
        fs.canonicalize(path!("/root/dir2/link-to-dir3/d").as_ref())
            .await
            .unwrap(),
        PathBuf::from(path!("/root/dir2/dir3/d")),
    );
    assert_eq!(
        fs.load(path!("/root/dir2/link-to-dir3/d").as_ref())
            .await
            .unwrap(),
        "D",
    );
}

#[gpui::test]
async fn test_copy_recursive_with_single_file(executor: BackgroundExecutor) {
    let fs = FakeFs::new(executor.clone());
    fs.insert_tree(
        path!("/outer"),
        json!({
            "a": "A",
            "b": "B",
            "inner": {}
        }),
    )
    .await;

    assert_eq!(
        fs.files(),
        vec![
            PathBuf::from(path!("/outer/a")),
            PathBuf::from(path!("/outer/b")),
        ]
    );

    let source = Path::new(path!("/outer/a"));
    let target = Path::new(path!("/outer/a copy"));
    copy_recursive(fs.as_ref(), source, target, Default::default())
        .await
        .unwrap();

    assert_eq!(
        fs.files(),
        vec![
            PathBuf::from(path!("/outer/a")),
            PathBuf::from(path!("/outer/a copy")),
            PathBuf::from(path!("/outer/b")),
        ]
    );

    let source = Path::new(path!("/outer/a"));
    let target = Path::new(path!("/outer/inner/a copy"));
    copy_recursive(fs.as_ref(), source, target, Default::default())
        .await
        .unwrap();

    assert_eq!(
        fs.files(),
        vec![
            PathBuf::from(path!("/outer/a")),
            PathBuf::from(path!("/outer/a copy")),
            PathBuf::from(path!("/outer/b")),
            PathBuf::from(path!("/outer/inner/a copy")),
        ]
    );
}

#[gpui::test]
async fn test_copy_recursive_with_single_dir(executor: BackgroundExecutor) {
    let fs = FakeFs::new(executor.clone());
    fs.insert_tree(
        path!("/outer"),
        json!({
            "a": "A",
            "empty": {},
            "non-empty": {
                "b": "B",
            }
        }),
    )
    .await;

    assert_eq!(
        fs.files(),
        vec![
            PathBuf::from(path!("/outer/a")),
            PathBuf::from(path!("/outer/non-empty/b")),
        ]
    );
    assert_eq!(
        fs.directories(false),
        vec![
            PathBuf::from(path!("/")),
            PathBuf::from(path!("/outer")),
            PathBuf::from(path!("/outer/empty")),
            PathBuf::from(path!("/outer/non-empty")),
        ]
    );

    let source = Path::new(path!("/outer/empty"));
    let target = Path::new(path!("/outer/empty copy"));
    copy_recursive(fs.as_ref(), source, target, Default::default())
        .await
        .unwrap();

    assert_eq!(
        fs.files(),
        vec![
            PathBuf::from(path!("/outer/a")),
            PathBuf::from(path!("/outer/non-empty/b")),
        ]
    );
    assert_eq!(
        fs.directories(false),
        vec![
            PathBuf::from(path!("/")),
            PathBuf::from(path!("/outer")),
            PathBuf::from(path!("/outer/empty")),
            PathBuf::from(path!("/outer/empty copy")),
            PathBuf::from(path!("/outer/non-empty")),
        ]
    );

    let source = Path::new(path!("/outer/non-empty"));
    let target = Path::new(path!("/outer/non-empty copy"));
    copy_recursive(fs.as_ref(), source, target, Default::default())
        .await
        .unwrap();

    assert_eq!(
        fs.files(),
        vec![
            PathBuf::from(path!("/outer/a")),
            PathBuf::from(path!("/outer/non-empty/b")),
            PathBuf::from(path!("/outer/non-empty copy/b")),
        ]
    );
    assert_eq!(
        fs.directories(false),
        vec![
            PathBuf::from(path!("/")),
            PathBuf::from(path!("/outer")),
            PathBuf::from(path!("/outer/empty")),
            PathBuf::from(path!("/outer/empty copy")),
            PathBuf::from(path!("/outer/non-empty")),
            PathBuf::from(path!("/outer/non-empty copy")),
        ]
    );
}

#[gpui::test]
async fn test_copy_recursive(executor: BackgroundExecutor) {
    let fs = FakeFs::new(executor.clone());
    fs.insert_tree(
        path!("/outer"),
        json!({
            "inner1": {
                "a": "A",
                "b": "B",
                "inner3": {
                    "d": "D",
                },
                "inner4": {}
            },
            "inner2": {
                "c": "C",
            }
        }),
    )
    .await;

    assert_eq!(
        fs.files(),
        vec![
            PathBuf::from(path!("/outer/inner1/a")),
            PathBuf::from(path!("/outer/inner1/b")),
            PathBuf::from(path!("/outer/inner2/c")),
            PathBuf::from(path!("/outer/inner1/inner3/d")),
        ]
    );
    assert_eq!(
        fs.directories(false),
        vec![
            PathBuf::from(path!("/")),
            PathBuf::from(path!("/outer")),
            PathBuf::from(path!("/outer/inner1")),
            PathBuf::from(path!("/outer/inner2")),
            PathBuf::from(path!("/outer/inner1/inner3")),
            PathBuf::from(path!("/outer/inner1/inner4")),
        ]
    );

    let source = Path::new(path!("/outer"));
    let target = Path::new(path!("/outer/inner1/outer"));
    copy_recursive(fs.as_ref(), source, target, Default::default())
        .await
        .unwrap();

    assert_eq!(
        fs.files(),
        vec![
            PathBuf::from(path!("/outer/inner1/a")),
            PathBuf::from(path!("/outer/inner1/b")),
            PathBuf::from(path!("/outer/inner2/c")),
            PathBuf::from(path!("/outer/inner1/inner3/d")),
            PathBuf::from(path!("/outer/inner1/outer/inner1/a")),
            PathBuf::from(path!("/outer/inner1/outer/inner1/b")),
            PathBuf::from(path!("/outer/inner1/outer/inner2/c")),
            PathBuf::from(path!("/outer/inner1/outer/inner1/inner3/d")),
        ]
    );
    assert_eq!(
        fs.directories(false),
        vec![
            PathBuf::from(path!("/")),
            PathBuf::from(path!("/outer")),
            PathBuf::from(path!("/outer/inner1")),
            PathBuf::from(path!("/outer/inner2")),
            PathBuf::from(path!("/outer/inner1/inner3")),
            PathBuf::from(path!("/outer/inner1/inner4")),
            PathBuf::from(path!("/outer/inner1/outer")),
            PathBuf::from(path!("/outer/inner1/outer/inner1")),
            PathBuf::from(path!("/outer/inner1/outer/inner2")),
            PathBuf::from(path!("/outer/inner1/outer/inner1/inner3")),
            PathBuf::from(path!("/outer/inner1/outer/inner1/inner4")),
        ]
    );
}

#[gpui::test]
async fn test_copy_recursive_with_overwriting(executor: BackgroundExecutor) {
    let fs = FakeFs::new(executor.clone());
    fs.insert_tree(
        path!("/outer"),
        json!({
            "inner1": {
                "a": "A",
                "b": "B",
                "outer": {
                    "inner1": {
                        "a": "B"
                    }
                }
            },
            "inner2": {
                "c": "C",
            }
        }),
    )
    .await;

    assert_eq!(
        fs.files(),
        vec![
            PathBuf::from(path!("/outer/inner1/a")),
            PathBuf::from(path!("/outer/inner1/b")),
            PathBuf::from(path!("/outer/inner2/c")),
            PathBuf::from(path!("/outer/inner1/outer/inner1/a")),
        ]
    );
    assert_eq!(
        fs.load(path!("/outer/inner1/outer/inner1/a").as_ref())
            .await
            .unwrap(),
        "B",
    );

    let source = Path::new(path!("/outer"));
    let target = Path::new(path!("/outer/inner1/outer"));
    copy_recursive(
        fs.as_ref(),
        source,
        target,
        CopyOptions {
            overwrite: true,
            ..Default::default()
        },
    )
    .await
    .unwrap();

    assert_eq!(
        fs.files(),
        vec![
            PathBuf::from(path!("/outer/inner1/a")),
            PathBuf::from(path!("/outer/inner1/b")),
            PathBuf::from(path!("/outer/inner2/c")),
            PathBuf::from(path!("/outer/inner1/outer/inner1/a")),
            PathBuf::from(path!("/outer/inner1/outer/inner1/b")),
            PathBuf::from(path!("/outer/inner1/outer/inner2/c")),
            PathBuf::from(path!("/outer/inner1/outer/inner1/outer/inner1/a")),
        ]
    );
    assert_eq!(
        fs.load(path!("/outer/inner1/outer/inner1/a").as_ref())
            .await
            .unwrap(),
        "A"
    );
}

#[gpui::test]
async fn test_realfs_copying_a_file_onto_itself_keeps_its_content(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let directory = TempDir::new().unwrap();
    let file = directory.path().join("file.txt");
    let symbolic_link = directory.path().join("symbolic.txt");
    let hard_link = directory.path().join("hard.txt");
    std::fs::write(&file, "content").unwrap();
    std::os::unix::fs::symlink(&file, &symbolic_link).unwrap();
    std::fs::hard_link(&file, &hard_link).unwrap();

    let fs = RealFs::new(None, cx.executor());
    for target in [&file, &symbolic_link, &hard_link] {
        let options = CopyOptions {
            overwrite: true,
            ..Default::default()
        };
        fs.copy_file(&file, target, options).await.unwrap();
        assert_eq!(
            std::fs::read_to_string(&file).unwrap(),
            "content",
            "{target:?}"
        );
    }
}

/// Runs `save` while no file may grow past `size`. That stands in for a full disk: writing
/// further fails in the same way, after the part that still fits.
#[cfg(unix)]
async fn with_file_size_limit<T>(size: u64, save: impl Future<Output = T>) -> T {
    let mut previous = libc::rlimit {
        rlim_cur: 0,
        rlim_max: 0,
    };
    // SAFETY: `previous` is valid for writes, and ignoring a signal installs no handler.
    unsafe {
        assert_eq!(libc::getrlimit(libc::RLIMIT_FSIZE, &mut previous), 0);
        libc::signal(libc::SIGXFSZ, libc::SIG_IGN);
    }
    let limit = libc::rlimit {
        rlim_cur: size as libc::rlim_t,
        ..previous
    };
    // SAFETY: `limit` is valid for reads.
    assert_eq!(unsafe { libc::setrlimit(libc::RLIMIT_FSIZE, &limit) }, 0);
    let result = save.await;
    // SAFETY: `previous` is valid for reads.
    assert_eq!(unsafe { libc::setrlimit(libc::RLIMIT_FSIZE, &previous) }, 0);
    result
}

#[cfg(unix)]
#[gpui::test]
async fn test_realfs_save_without_enough_space_keeps_the_file(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let directory = TempDir::new().unwrap();
    let file = directory.path().join("file.txt");
    let old_content = "old\n".repeat(150_000);
    let new_content = "new\n".repeat(500_000);
    let new_text = Rope::from(new_content.as_str());
    std::fs::write(&file, &old_content).unwrap();
    let fs = RealFs::new(None, cx.executor());

    let saved = with_file_size_limit(1_000_000, fs.save(&file, &new_text, LineEnding::Unix)).await;
    let content = std::fs::read_to_string(&file).unwrap();
    assert!(
        content == old_content,
        "a failed save left {} of {} bytes",
        content.len(),
        old_content.len()
    );
    let error = saved.unwrap_err().to_string();
    assert!(error.contains("The file was not changed"), "{error}");

    let written = with_file_size_limit(1_000_000, fs.write(&file, new_content.as_bytes())).await;
    assert!(written.is_err());
    assert!(std::fs::read_to_string(&file).unwrap() == old_content);
}

#[cfg(unix)]
#[gpui::test]
async fn test_realfs_save_can_be_repeated_after_failing_halfway(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let directory = TempDir::new().unwrap();
    let file = directory.path().join("file.txt");
    std::fs::write(&file, "old\n".repeat(150_000)).unwrap();
    let new_content = "new\n".repeat(150_000);
    let new_text = Rope::from(new_content.as_str());
    let fs = RealFs::new(None, cx.executor());

    // The file needs no more space, so writing fails in the middle of the old content. That
    // happens where the file shares its blocks with a snapshot or a clone.
    let saved = with_file_size_limit(300_000, fs.save(&file, &new_text, LineEnding::Unix)).await;
    let error = saved.unwrap_err().to_string();
    assert!(error.contains("damaged, save it again"), "{error}");

    fs.save(&file, &new_text, LineEnding::Unix).await.unwrap();
    assert!(std::fs::read_to_string(&file).unwrap() == new_content);
}

#[cfg(unix)]
#[gpui::test]
async fn test_realfs_writes_to_pipes_and_devices(cx: &mut TestAppContext) {
    use std::os::unix::ffi::OsStrExt as _;

    cx.executor().allow_parking();
    let directory = TempDir::new().unwrap();
    let pipe = directory.path().join("pipe");
    let c_path = std::ffi::CString::new(pipe.as_os_str().as_bytes()).unwrap();
    // SAFETY: `c_path` is a NUL-terminated string that outlives the call.
    assert_eq!(unsafe { libc::mkfifo(c_path.as_ptr(), 0o600) }, 0);
    let reader = std::thread::spawn({
        let pipe = pipe.clone();
        move || std::fs::read_to_string(pipe).unwrap()
    });

    let fs = RealFs::new(None, cx.executor());
    fs.save(&pipe, &Rope::from("through the pipe"), LineEnding::Unix)
        .await
        .unwrap();
    assert_eq!(reader.join().unwrap(), "through the pipe");
    fs.write(Path::new("/dev/null"), b"nothing").await.unwrap();
}

#[gpui::test]
async fn test_realfs_save_replaces_the_whole_content(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let directory = TempDir::new().unwrap();
    let file = directory.path().join("file.txt");
    let fs = RealFs::new(None, cx.executor());

    let long_text = "a line of text\n".repeat(10_000);
    for text in ["first\n", &long_text, "é\nshorter\n", "", "again\n"] {
        for line_ending in [LineEnding::Unix, LineEnding::Windows] {
            let expected = text.replace('\n', line_ending.as_str());
            fs.save(&file, &Rope::from(text), line_ending)
                .await
                .unwrap();
            assert!(std::fs::read_to_string(&file).unwrap() == expected);
            fs.write(&file, text.as_bytes()).await.unwrap();
            assert!(std::fs::read_to_string(&file).unwrap() == text);
        }
    }
}

#[cfg(unix)]
#[gpui::test]
async fn test_realfs_save_keeps_permissions_and_links(cx: &mut TestAppContext) {
    use std::os::unix::fs::{MetadataExt as _, PermissionsExt as _};

    cx.executor().allow_parking();
    let directory = TempDir::new().unwrap();
    let file = directory.path().join("file.sh");
    let symbolic_link = directory.path().join("symbolic.sh");
    let hard_link = directory.path().join("hard.sh");
    std::fs::write(&file, "old").unwrap();
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o750)).unwrap();
    std::os::unix::fs::symlink("file.sh", &symbolic_link).unwrap();
    std::fs::hard_link(&file, &hard_link).unwrap();
    let before = std::fs::metadata(&file).unwrap();

    let fs = RealFs::new(None, cx.executor());
    for text in ["longer than before", "short"] {
        fs.save(&symbolic_link, &Rope::from(text), LineEnding::Unix)
            .await
            .unwrap();
        assert_eq!(std::fs::read_to_string(&hard_link).unwrap(), text);
        let after = std::fs::metadata(&file).unwrap();
        assert_eq!((after.ino(), after.mode()), (before.ino(), before.mode()));
        assert_eq!(
            std::fs::read_link(&symbolic_link).unwrap(),
            Path::new("file.sh")
        );
    }

    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o444)).unwrap();
    // Root may write to read-only files.
    if std::fs::OpenOptions::new().write(true).open(&file).is_err() {
        let saved = fs
            .save(&file, &Rope::from("refused"), LineEnding::Unix)
            .await;
        assert!(saved.is_err());
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "short");
    }
}

#[expect(clippy::unwrap_used, reason = "Has to return an error")]
async fn assert_folder_survives_being_replaced_by_itself(fs: &dyn Fs, root: &Path, alias: &Path) {
    let options = CopyOptions {
        overwrite: true,
        ..Default::default()
    };
    let result = copy_recursive(fs, &root.join("project/folder"), alias, options).await;

    assert!(result.is_err(), "{alias:?} is the folder itself");
    assert_eq!(
        fs.load(&root.join("project/folder/file.txt"))
            .await
            .unwrap(),
        "content"
    );
}

#[gpui::test]
async fn test_copy_recursive_keeps_a_folder_reached_through_a_link(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let directory = TempDir::new().unwrap();
    let root = directory.path().canonicalize().unwrap();
    let real_fs = RealFs::new(None, cx.executor()) as Arc<dyn Fs>;
    let fake_fs = FakeFs::new(cx.executor()) as Arc<dyn Fs>;
    for fs in [real_fs, fake_fs] {
        fs.create_dir(&root.join("project/folder")).await.unwrap();
        fs.write(&root.join("project/folder/file.txt"), b"content")
            .await
            .unwrap();
        fs.create_symlink(&root.join("link"), root.join("project"))
            .await
            .unwrap();
        let alias = root.join("link/folder");
        assert_folder_survives_being_replaced_by_itself(fs.as_ref(), &root, &alias).await;
    }
}

#[gpui::test]
async fn test_copy_recursive_keeps_a_folder_spelled_differently(executor: BackgroundExecutor) {
    let fs = FakeFs::new(executor);
    fs.set_case_sensitive(false);
    let root = Path::new(path!("/root"));
    fs.insert_tree(
        root,
        json!({"project": {"folder": {"file.txt": "content"}}}),
    )
    .await;
    let alias = root.join("project/FOLDER");
    assert_folder_survives_being_replaced_by_itself(fs.as_ref(), root, &alias).await;
}

#[expect(clippy::unwrap_used, reason = "Has to return an error")]
fn names_in(folder: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(folder)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

#[gpui::test]
async fn test_copy_recursive_keeps_what_it_replaces_when_the_copy_fails(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let directory = TempDir::new().unwrap();
    let root = directory.path();
    let (source, target) = (root.join("new"), root.join("old"));
    std::fs::create_dir_all(target.join("nested")).unwrap();
    std::fs::write(target.join("nested/file.txt"), "old").unwrap();
    std::fs::create_dir(&source).unwrap();
    std::fs::write(source.join("file.txt"), "new").unwrap();
    // Copying a socket fails.
    let _socket = std::os::unix::net::UnixListener::bind(source.join("socket")).unwrap();

    let fs = RealFs::new(None, cx.executor());
    let options = CopyOptions {
        overwrite: true,
        ..Default::default()
    };
    assert!(
        copy_recursive(fs.as_ref(), &source, &target, options)
            .await
            .is_err()
    );
    assert_eq!(
        std::fs::read_to_string(target.join("nested/file.txt")).unwrap(),
        "old"
    );
    assert_eq!(names_in(root), ["new", "old"]);

    std::fs::remove_file(source.join("socket")).unwrap();
    copy_recursive(fs.as_ref(), &source, &target, options)
        .await
        .unwrap();
    assert_eq!(names_in(&target), ["file.txt"]);
    assert_eq!(names_in(root), ["new", "old"]);
}

#[gpui::test]
async fn test_copy_recursive_replaces_a_folder_inside_the_source(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let directory = TempDir::new().unwrap();
    let root = directory.path();
    std::fs::create_dir_all(root.join("a/b")).unwrap();
    std::fs::write(root.join("a/file.txt"), "outer").unwrap();
    std::fs::write(root.join("a/b/inner.txt"), "inner").unwrap();

    let fs = RealFs::new(None, cx.executor());
    let options = CopyOptions {
        overwrite: true,
        ..Default::default()
    };
    copy_recursive(fs.as_ref(), &root.join("a"), &root.join("a/b"), options)
        .await
        .unwrap();

    assert_eq!(names_in(&root.join("a")), ["b", "file.txt"]);
    assert_eq!(names_in(&root.join("a/b")), ["b", "file.txt"]);
    assert_eq!(
        std::fs::read_to_string(root.join("a/b/b/inner.txt")).unwrap(),
        "inner"
    );
}

#[gpui::test]
async fn test_copy_recursive_keeps_a_folder_whose_link_replaces_it(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let directory = TempDir::new().unwrap();
    let root = directory.path().canonicalize().unwrap();
    std::fs::create_dir(root.join("folder")).unwrap();
    std::fs::write(root.join("folder/file.txt"), "content").unwrap();
    std::os::unix::fs::symlink(root.join("folder"), root.join("link")).unwrap();

    let fs = RealFs::new(None, cx.executor());
    let options = CopyOptions {
        overwrite: true,
        ..Default::default()
    };
    let result = copy_recursive(
        fs.as_ref(),
        &root.join("link"),
        &root.join("folder"),
        options,
    )
    .await;

    assert!(result.is_err());
    assert_eq!(names_in(&root.join("folder")), ["file.txt"]);
}

#[cfg(target_os = "macos")]
#[gpui::test]
async fn test_realfs_copying_onto_another_spelling_keeps_the_source(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let directory = TempDir::new().unwrap();
    let root = directory.path();
    std::fs::write(root.join("README"), "content").unwrap();
    std::fs::create_dir(root.join("folder")).unwrap();
    std::fs::write(root.join("folder/file.txt"), "content").unwrap();
    assert!(
        root.join("readme").exists(),
        "this test needs a volume that ignores the case of names"
    );

    let fs = RealFs::new(None, cx.executor());
    let options = CopyOptions {
        overwrite: true,
        ..Default::default()
    };
    fs.copy_file(&root.join("README"), &root.join("readme"), options)
        .await
        .unwrap();
    assert_eq!(
        std::fs::read_to_string(root.join("README")).unwrap(),
        "content"
    );

    let result = copy_recursive(
        fs.as_ref(),
        &root.join("folder"),
        &root.join("FOLDER"),
        options,
    )
    .await;
    assert!(result.is_err());
    assert_eq!(names_in(&root.join("folder")), ["file.txt"]);
}

#[gpui::test]
async fn test_copy_recursive_replaces_a_link_to_the_source(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let directory = TempDir::new().unwrap();
    let root = directory.path().canonicalize().unwrap();
    std::fs::create_dir(root.join("folder")).unwrap();
    std::fs::write(root.join("folder/file.txt"), "content").unwrap();
    std::os::unix::fs::symlink(root.join("folder"), root.join("link")).unwrap();

    let fs = RealFs::new(None, cx.executor());
    let options = CopyOptions {
        overwrite: true,
        ..Default::default()
    };
    copy_recursive(
        fs.as_ref(),
        &root.join("folder"),
        &root.join("link"),
        options,
    )
    .await
    .unwrap();

    assert!(!root.join("link").is_symlink());
    for folder in ["folder", "link"] {
        let file = root.join(folder).join("file.txt");
        assert_eq!(std::fs::read_to_string(file).unwrap(), "content");
    }
}

#[gpui::test]
async fn test_copy_recursive_never_deletes_the_source_to_overwrite_its_parent(
    executor: BackgroundExecutor,
) {
    let fs = FakeFs::new(executor.clone());
    fs.insert_tree(
        path!("/root"),
        json!({
            "a": {
                "keep.txt": "keep",
                "nested": { "a": { "x.txt": "x" } }
            }
        }),
    )
    .await;

    let result = copy_recursive(
        fs.as_ref(),
        Path::new(path!("/root/a/nested/a")),
        Path::new(path!("/root/a")),
        CopyOptions {
            overwrite: true,
            ..Default::default()
        },
    )
    .await;

    assert!(result.is_err(), "replacing a folder with its own subfolder");
    assert_eq!(
        fs.files(),
        vec![
            PathBuf::from(path!("/root/a/keep.txt")),
            PathBuf::from(path!("/root/a/nested/a/x.txt")),
        ]
    );
}

#[gpui::test]
async fn test_copy_recursive_with_ignoring(executor: BackgroundExecutor) {
    let fs = FakeFs::new(executor.clone());
    fs.insert_tree(
        path!("/outer"),
        json!({
            "inner1": {
                "a": "A",
                "b": "B",
                "outer": {
                    "inner1": {
                        "a": "B"
                    }
                }
            },
            "inner2": {
                "c": "C",
            }
        }),
    )
    .await;

    assert_eq!(
        fs.files(),
        vec![
            PathBuf::from(path!("/outer/inner1/a")),
            PathBuf::from(path!("/outer/inner1/b")),
            PathBuf::from(path!("/outer/inner2/c")),
            PathBuf::from(path!("/outer/inner1/outer/inner1/a")),
        ]
    );
    assert_eq!(
        fs.load(path!("/outer/inner1/outer/inner1/a").as_ref())
            .await
            .unwrap(),
        "B",
    );

    let source = Path::new(path!("/outer"));
    let target = Path::new(path!("/outer/inner1/outer"));
    copy_recursive(
        fs.as_ref(),
        source,
        target,
        CopyOptions {
            ignore_if_exists: true,
            ..Default::default()
        },
    )
    .await
    .unwrap();

    assert_eq!(
        fs.files(),
        vec![
            PathBuf::from(path!("/outer/inner1/a")),
            PathBuf::from(path!("/outer/inner1/b")),
            PathBuf::from(path!("/outer/inner2/c")),
            PathBuf::from(path!("/outer/inner1/outer/inner1/a")),
            PathBuf::from(path!("/outer/inner1/outer/inner1/b")),
            PathBuf::from(path!("/outer/inner1/outer/inner2/c")),
            PathBuf::from(path!("/outer/inner1/outer/inner1/outer/inner1/a")),
        ]
    );
    assert_eq!(
        fs.load(path!("/outer/inner1/outer/inner1/a").as_ref())
            .await
            .unwrap(),
        "B"
    );
}

#[gpui::test]
async fn test_realfs_atomic_write(executor: BackgroundExecutor) {
    // With the file handle still open, the file should be replaced
    // https://github.com/zed-industries/zed/issues/30054
    let fs = RealFs::new(None, executor);
    let temp_dir = TempDir::new().unwrap();
    let file_to_be_replaced = temp_dir.path().join("file.txt");
    let mut file = std::fs::File::create_new(&file_to_be_replaced).unwrap();
    file.write_all(b"Hello").unwrap();
    // drop(file);  // We still hold the file handle here
    let content = std::fs::read_to_string(&file_to_be_replaced).unwrap();
    assert_eq!(content, "Hello");
    gpui::block_on(fs.atomic_write(file_to_be_replaced.clone(), "World".into())).unwrap();
    let content = std::fs::read_to_string(&file_to_be_replaced).unwrap();
    assert_eq!(content, "World");
}

#[gpui::test]
async fn test_realfs_atomic_write_non_existing_file(executor: BackgroundExecutor) {
    let fs = RealFs::new(None, executor);
    let temp_dir = TempDir::new().unwrap();
    let file_to_be_replaced = temp_dir.path().join("file.txt");
    gpui::block_on(fs.atomic_write(file_to_be_replaced.clone(), "Hello".into())).unwrap();
    let content = std::fs::read_to_string(&file_to_be_replaced).unwrap();
    assert_eq!(content, "Hello");
}

#[gpui::test]
async fn test_rename(executor: BackgroundExecutor) {
    let fs = FakeFs::new(executor.clone());
    fs.insert_tree(
        path!("/root"),
        json!({
            "src": {
                "file_a.txt": "content a",
                "file_b.txt": "content b"
            }
        }),
    )
    .await;

    fs.rename(
        Path::new(path!("/root/src/file_a.txt")),
        Path::new(path!("/root/src/new/renamed_a.txt")),
        RenameOptions {
            create_parents: true,
            ..Default::default()
        },
    )
    .await
    .unwrap();

    // Assert that the `file_a.txt` file was being renamed and moved to a
    // different directory that did not exist before.
    assert_eq!(
        fs.files(),
        vec![
            PathBuf::from(path!("/root/src/file_b.txt")),
            PathBuf::from(path!("/root/src/new/renamed_a.txt")),
        ]
    );

    let result = fs
        .rename(
            Path::new(path!("/root/src/file_b.txt")),
            Path::new(path!("/root/src/old/renamed_b.txt")),
            RenameOptions {
                create_parents: false,
                ..Default::default()
            },
        )
        .await;

    // Assert that the `file_b.txt` file was not renamed nor moved, as
    // `create_parents` was set to `false`.
    // different directory that did not exist before.
    assert!(result.is_err());
    assert_eq!(
        fs.files(),
        vec![
            PathBuf::from(path!("/root/src/file_b.txt")),
            PathBuf::from(path!("/root/src/new/renamed_a.txt")),
        ]
    );
}

#[gpui::test]
async fn test_realfs_parallel_rename_without_overwrite_preserves_losing_source(
    executor: BackgroundExecutor,
) {
    let temp_dir = TempDir::new().unwrap();
    let root = temp_dir.path();
    let source_a = root.join("dir_a/shared.txt");
    let source_b = root.join("dir_b/shared.txt");
    let target = root.join("shared.txt");

    std::fs::create_dir_all(source_a.parent().unwrap()).unwrap();
    std::fs::create_dir_all(source_b.parent().unwrap()).unwrap();
    std::fs::write(&source_a, "from a").unwrap();
    std::fs::write(&source_b, "from b").unwrap();

    let fs = RealFs::new(None, executor);
    let (first_result, second_result) = futures::future::join(
        fs.rename(&source_a, &target, RenameOptions::default()),
        fs.rename(&source_b, &target, RenameOptions::default()),
    )
    .await;

    assert_ne!(first_result.is_ok(), second_result.is_ok());
    assert!(target.exists());
    assert_eq!(source_a.exists() as u8 + source_b.exists() as u8, 1);
}

#[gpui::test]
async fn test_realfs_rename_ignore_if_exists_leaves_source_and_target_unchanged(
    executor: BackgroundExecutor,
) {
    let temp_dir = TempDir::new().unwrap();
    let root = temp_dir.path();
    let source = root.join("source.txt");
    let target = root.join("target.txt");

    std::fs::write(&source, "from source").unwrap();
    std::fs::write(&target, "from target").unwrap();

    let fs = RealFs::new(None, executor);
    let result = fs
        .rename(
            &source,
            &target,
            RenameOptions {
                ignore_if_exists: true,
                ..Default::default()
            },
        )
        .await;

    assert!(result.is_ok());

    assert_eq!(std::fs::read_to_string(&source).unwrap(), "from source");
    assert_eq!(std::fs::read_to_string(&target).unwrap(), "from target");
}

#[gpui::test]
async fn test_fake_fs_rename_ignore_if_exists_leaves_source_and_target_unchanged(
    executor: BackgroundExecutor,
) {
    let fs = FakeFs::new(executor);
    fs.insert_tree(
        path!("/root"),
        json!({
            "source.txt": "from source",
            "target.txt": "from target",
        }),
    )
    .await;

    let handle = fs
        .open_handle(Path::new(path!("/root/source.txt")))
        .await
        .unwrap();

    let result = fs
        .rename(
            Path::new(path!("/root/source.txt")),
            Path::new(path!("/root/target.txt")),
            RenameOptions {
                ignore_if_exists: true,
                ..Default::default()
            },
        )
        .await;

    assert!(result.is_ok());

    assert_eq!(
        fs.load(Path::new(path!("/root/source.txt"))).await.unwrap(),
        "from source"
    );
    assert_eq!(
        fs.load(Path::new(path!("/root/target.txt"))).await.unwrap(),
        "from target"
    );

    // A handle held across an ignored rename must keep reporting the path the
    // file is actually at, not the one it never went to.
    assert_eq!(
        handle.current_path(&(fs.clone() as Arc<dyn Fs>)).unwrap(),
        PathBuf::from(path!("/root/source.txt"))
    );
}

#[expect(clippy::unwrap_used, reason = "Has to return an error")]
async fn assert_copy_and_remove_semantics(root: &Path, fs: &dyn Fs) {
    let source = root.join("source.txt");
    let target = root.join("target.txt");
    let overwrite = CopyOptions {
        overwrite: true,
        ignore_if_exists: false,
    };

    let target_inode_before = fs.metadata(&target).await.unwrap().unwrap().inode;
    fs.copy_file(&source, &target, overwrite).await.unwrap();
    assert_eq!(fs.load(&target).await.unwrap(), "from source");

    cfg_select! {
        unix => assert_eq!(
            fs.metadata(&target).await.unwrap().unwrap().inode,
            target_inode_before
        ),
        _ => { let _ = target_inode_before; }
    }

    fs.copy_file(&source, &target, CopyOptions::default())
        .await
        .unwrap_err();
    fs.copy_file(
        &source,
        &target,
        CopyOptions {
            overwrite: false,
            ignore_if_exists: true,
        },
    )
    .await
    .unwrap();

    fs.copy_file(&source, &root.join("dir"), overwrite)
        .await
        .unwrap_err();
    assert!(fs.is_dir(&root.join("dir")).await);
}

/// Removing a symlink to a directory removes the link, not the directory.
#[expect(clippy::unwrap_used, reason = "Has to return an error")]
async fn assert_remove_file_unlinks_symlink(root: &Path, fs: &dyn Fs) {
    let link = root.join("link");
    fs.remove_file(&link, RemoveOptions::default())
        .await
        .unwrap();
    assert!(fs.metadata(&link).await.unwrap().is_none());
    assert!(fs.is_dir(&root.join("dir")).await);
    assert_eq!(
        fs.load(&root.join("dir").join("inner.txt")).await.unwrap(),
        "inner"
    );
}

#[gpui::test]
async fn test_realfs_copy_and_remove_semantics(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let executor = cx.executor();
    let temp_dir = TempDir::new().unwrap();
    let root = temp_dir.path();
    std::fs::write(root.join("source.txt"), "from source").unwrap();
    std::fs::write(root.join("target.txt"), "from target").unwrap();
    std::fs::create_dir(root.join("dir")).unwrap();
    std::fs::write(root.join("dir").join("inner.txt"), "inner").unwrap();

    let fs = RealFs::new(None, executor);
    assert_copy_and_remove_semantics(root, fs.as_ref()).await;

    // Creating symlinks requires elevated privileges on Windows, so like the
    // watcher tests above, skip that part when it is not possible.
    match make_dir_symlink(&root.join("dir"), &root.join("link")) {
        Ok(()) => assert_remove_file_unlinks_symlink(root, fs.as_ref()).await,
        Err(error) => eprintln!("skipping symlink removal check (cannot symlink: {error})"),
    }
}

#[gpui::test]
async fn test_fake_fs_copy_and_remove_semantics(executor: BackgroundExecutor) {
    let fs = FakeFs::new(executor);
    fs.insert_tree(
        path!("/root"),
        json!({
            "source.txt": "from source",
            "target.txt": "from target",
            "dir": { "inner.txt": "inner" },
        }),
    )
    .await;
    fs.insert_symlink(path!("/root/link"), PathBuf::from(path!("/root/dir")))
        .await;

    let root = Path::new(path!("/root"));
    assert_copy_and_remove_semantics(root, fs.as_ref()).await;
    assert_remove_file_unlinks_symlink(root, fs.as_ref()).await;
}

#[gpui::test]
async fn test_fake_fs_rename_onto_itself_keeps_the_file(executor: BackgroundExecutor) {
    let fs = FakeFs::new(executor);
    fs.insert_tree(
        path!("/root"),
        json!({
            "a.txt": "content",
        }),
    )
    .await;

    let path = Path::new(path!("/root/a.txt"));
    let result = fs
        .rename(
            path,
            path,
            RenameOptions {
                overwrite: true,
                ..Default::default()
            },
        )
        .await;

    assert!(result.is_ok());
    assert_eq!(fs.load(path).await.unwrap(), "content");
}

#[gpui::test]
#[cfg(unix)]
async fn test_realfs_executable_metadata(executor: BackgroundExecutor) {
    use std::os::unix::fs::PermissionsExt as _;

    let tempdir = TempDir::new().unwrap();
    let path = tempdir.path();
    let non_executable_path = path.join("non-executable.sh");
    let executable_path = path.join("executable.sh");
    let symlink_path = path.join("executable-symlink.sh");

    std::fs::write(&non_executable_path, "#!/bin/sh\n").unwrap();
    std::fs::write(&executable_path, "#!/bin/sh\n").unwrap();
    let mut permissions = std::fs::metadata(&executable_path).unwrap().permissions();
    permissions.set_mode(0o755);
    std::fs::set_permissions(&executable_path, permissions).unwrap();

    let fs = RealFs::new(None, executor);
    gpui::block_on(fs.create_symlink(&symlink_path, PathBuf::from("executable.sh"))).unwrap();

    let non_executable_metadata = fs
        .metadata(&non_executable_path)
        .await
        .expect("metadata call succeeds")
        .expect("metadata returned");
    assert!(!non_executable_metadata.is_executable);

    let executable_metadata = fs
        .metadata(&executable_path)
        .await
        .expect("metadata call succeeds")
        .expect("metadata returned");
    assert!(executable_metadata.is_executable);

    let symlink_metadata = fs
        .metadata(&symlink_path)
        .await
        .expect("metadata call succeeds")
        .expect("metadata returned");
    assert!(symlink_metadata.is_symlink);
    assert!(symlink_metadata.is_executable);
}

#[gpui::test]
#[cfg(unix)]
async fn test_realfs_broken_symlink_metadata(executor: BackgroundExecutor) {
    let tempdir = TempDir::new().unwrap();
    let path = tempdir.path();
    let fs = RealFs::new(None, executor);
    let symlink_path = path.join("symlink");
    gpui::block_on(fs.create_symlink(&symlink_path, PathBuf::from("file_a.txt"))).unwrap();
    let metadata = fs
        .metadata(&symlink_path)
        .await
        .expect("metadata call succeeds")
        .expect("metadata returned");
    assert!(metadata.is_symlink);
    assert!(!metadata.is_dir);
    assert!(!metadata.is_fifo);
    assert!(!metadata.is_executable);
    // don't care about len or mtime on symlinks?
}

#[gpui::test]
#[cfg(unix)]
async fn test_realfs_symlink_loop_metadata(executor: BackgroundExecutor) {
    let tempdir = TempDir::new().unwrap();
    let path = tempdir.path();
    let fs = RealFs::new(None, executor);
    let symlink_path = path.join("symlink");
    gpui::block_on(fs.create_symlink(&symlink_path, PathBuf::from("symlink"))).unwrap();
    let metadata = fs
        .metadata(&symlink_path)
        .await
        .expect("metadata call succeeds")
        .expect("metadata returned");
    assert!(metadata.is_symlink);
    assert!(!metadata.is_dir);
    assert!(!metadata.is_fifo);
    assert!(!metadata.is_executable);
    // don't care about len or mtime on symlinks?
}

#[gpui::test]
async fn test_fake_fs_trash(executor: BackgroundExecutor) {
    let fs = FakeFs::new(executor.clone());
    fs.insert_tree(
        path!("/root"),
        json!({
            "src": {
                "file_c.txt": "File C",
                "file_d.txt": "File D"
            },
            "file_a.txt": "File A",
            "file_b.txt": "File B",
        }),
    )
    .await;

    // Trashing a file.
    let path = path!("/root/file_a.txt").as_ref();
    fs.trash(path, Default::default())
        .await
        .expect("should be able to trash {path:?}");

    assert_eq!(
        fs.files(),
        vec![
            PathBuf::from(path!("/root/file_b.txt")),
            PathBuf::from(path!("/root/src/file_c.txt")),
            PathBuf::from(path!("/root/src/file_d.txt"))
        ]
    );

    // Trashing a directory.
    let path = path!("/root/src").as_ref();
    fs.trash(
        path,
        RemoveOptions {
            recursive: true,
            ..Default::default()
        },
    )
    .await
    .expect("should be able to trash {path:?}");

    assert_eq!(fs.files(), vec![PathBuf::from(path!("/root/file_b.txt"))]);
}

#[gpui::test]
async fn test_fake_fs_restore(executor: BackgroundExecutor) {
    let fs = FakeFs::new(executor.clone());
    fs.insert_tree(
        path!("/root"),
        json!({
            "src": {
                "file_a.txt": "File A",
                "file_b.txt": "File B",
            },
            "file_c.txt": "File C",
        }),
    )
    .await;

    // Attempt deleting a file, asserting that the filesystem no longer reports
    // it as part of its list of files, restore it and verify that the list of
    // files and trash has been updated accordingly.
    let path = path!("/root/src/file_a.txt").as_ref();
    let trashed_entry = fs.trash(path, Default::default()).await.unwrap();

    assert_eq!(
        fs.original_path_for_trash_id(trashed_entry),
        Some(path.to_path_buf())
    );

    fs.restore(trashed_entry).await.unwrap();
    assert_eq!(fs.original_path_for_trash_id(trashed_entry), None);

    assert_eq!(
        fs.files(),
        vec![
            PathBuf::from(path!("/root/file_c.txt")),
            PathBuf::from(path!("/root/src/file_a.txt")),
            PathBuf::from(path!("/root/src/file_b.txt"))
        ]
    );

    // Deleting and restoring a directory should also remove all of its files
    // but create a single trashed entry, which should be removed after
    // restoration.
    let options = RemoveOptions {
        recursive: true,
        ..Default::default()
    };
    let path = path!("/root/src/").as_ref();
    let trashed_entry = fs.trash(path, options).await.unwrap();

    assert_eq!(fs.files(), vec![PathBuf::from(path!("/root/file_c.txt"))]);

    fs.restore(trashed_entry).await.unwrap();

    assert_eq!(
        fs.files(),
        vec![
            PathBuf::from(path!("/root/file_c.txt")),
            PathBuf::from(path!("/root/src/file_a.txt")),
            PathBuf::from(path!("/root/src/file_b.txt"))
        ]
    );

    // A collision error should be returned in case a file is being restored to
    // a path where a file already exists.
    let path = path!("/root/src/file_a.txt").as_ref();
    let trashed_entry = fs.trash(path, Default::default()).await.unwrap();

    assert_eq!(
        fs.files(),
        vec![
            PathBuf::from(path!("/root/file_c.txt")),
            PathBuf::from(path!("/root/src/file_b.txt"))
        ]
    );

    fs.write(path, "New File A".as_bytes()).await.unwrap();

    assert_eq!(
        fs.files(),
        vec![
            PathBuf::from(path!("/root/file_c.txt")),
            PathBuf::from(path!("/root/src/file_a.txt")),
            PathBuf::from(path!("/root/src/file_b.txt"))
        ]
    );

    let file_contents = fs.files_with_contents(path);
    assert!(fs.restore(trashed_entry).await.is_err());
    assert_eq!(
        file_contents,
        vec![(PathBuf::from(path), b"New File A".to_vec())]
    );

    // A collision error should be returned in case a directory is being
    // restored to a path where a directory already exists.
    let options = RemoveOptions {
        recursive: true,
        ..Default::default()
    };
    let path = path!("/root/src/").as_ref();
    let trashed_entry = fs.trash(path, options).await.unwrap();

    assert_eq!(fs.files(), vec![PathBuf::from(path!("/root/file_c.txt"))]);

    fs.create_dir(path).await.unwrap();

    assert_eq!(fs.files(), vec![PathBuf::from(path!("/root/file_c.txt"))]);

    let result = fs.restore(trashed_entry).await;
    assert!(result.is_err());

    assert_eq!(fs.files(), vec![PathBuf::from(path!("/root/file_c.txt"))]);
}

/// Create a directory symlink (`link` -> `target`) in a cross-platform way.
///
/// Returns `Err` when the platform cannot create symlinks (e.g. Windows without
/// the create-symlink privilege), so callers can skip a scenario gracefully
/// rather than failing the whole test.
fn make_dir_symlink(target: &Path, link: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(target, link)
    }
    #[cfg(windows)]
    {
        std::os::windows::fs::symlink_dir(target, link)
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = (target, link);
        Err(std::io::Error::new(
            std::io::ErrorKind::Unsupported,
            "symlinks are not supported on this platform",
        ))
    }
}

/// Waits up to `timeout` for `events` to deliver something that covers the
/// written file: either a path event whose path satisfies `path_matches`, or a
/// `Rescan` (which tells the consumer to re-scan this watcher's whole tree, so
/// it would discover the file anyway). Returns `false` if nothing relevant
/// arrives before the timeout.
async fn watcher_delivered_event(
    events: &mut (impl futures::Stream<Item = Vec<PathEvent>> + Unpin),
    executor: &BackgroundExecutor,
    timeout: Duration,
    path_matches: &(dyn Fn(&Path) -> bool + Send + Sync),
) -> bool {
    let timeout = executor.timer(timeout).fuse();
    futures::pin_mut!(timeout);
    loop {
        futures::select_biased! {
            batch = events.next().fuse() => {
                let Some(batch) = batch else { return false };
                let covered = batch.iter().any(|event| {
                    path_matches(&event.path) || event.kind == Some(PathEventKind::Rescan)
                });
                if covered {
                    return true;
                }
            }
            _ = timeout => return false,
        }
    }
}

#[gpui::test]
async fn test_realfs_watcher_diagnostics(executor: BackgroundExecutor, cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let fs = RealFs::new(None, executor.clone());
    let directory = TempDir::new().unwrap();
    let root = std::fs::canonicalize(directory.path()).unwrap();
    // Windows canonicalization adds a verbatim prefix that watcher paths omit.
    let root = util::paths::SanitizedPath::new(&root)
        .as_path()
        .to_path_buf();
    let recording = fs.record_watcher_diagnostics().unwrap();
    let (mut events, watcher) = fs.watch(&root, Duration::from_millis(10)).await;
    let file = root.join("watcher-diagnostics.txt");
    fs.write(&file, b"first").await.unwrap();
    assert!(
        watcher_delivered_event(&mut events, &executor, Duration::from_secs(5), &|path| {
            path == file
        })
        .await,
        "no watcher event matched {file:?}: {:#?}",
        recording.snapshot()
    );
    let snapshot = recording.snapshot();
    assert!(
        snapshot
            .events
            .iter()
            .any(|event| event.operation == "watch")
    );
    assert!(snapshot.events.iter().any(|event| {
        event.operation == "event"
            && (event.rescan || event.paths.contains(&file.to_string_lossy().into_owned()))
    }));
    assert!(snapshot.watchers.iter().any(|watcher| {
        watcher
            .roots
            .iter()
            .any(|entry| entry.path == root.to_string_lossy())
    }));
    serde_json::to_string_pretty(&snapshot).unwrap();

    drop(recording);
    fs.write(&file, b"second").await.unwrap();
    assert!(
        watcher_delivered_event(&mut events, &executor, Duration::from_secs(5), &|path| {
            path == file
        })
        .await
    );
    drop(events);
    drop(watcher);
}

/// Exercises a spread of real watchers whose registered watch path is spelled
/// differently from the path the OS reports events under. Each scenario watches
/// some directory and then mutates the on-disk file; a correct watcher must
/// deliver an event (or a rescan) for every scenario.
///
/// This asserts the residual path-aliasing bugs that real-casing the watch root
/// at add-time does NOT fix. The headline failure is `symlink_ancestor`:
/// watching a path that traverses a symlinked ancestor. On macOS FSEvents
/// reports events under the resolved real path, which no longer has the
/// symlinked prefix the watch root was registered with, so the events are
/// filtered out and never delivered.
///
/// Platform notes (the test runs everywhere but scenarios self-skip when they
/// cannot apply):
/// - Case scenarios require a case-insensitive filesystem (macOS/Windows
///   default; case-sensitive Linux/APFS skip them).
/// - Symlink scenarios require symlink creation (skipped on Windows without the
///   privilege).
/// - `symlink_ancestor` fails on macOS (FSEvents canonicalizes) but is expected
///   to pass on Linux (notify reconstructs paths from the watch path you pass),
///   which is itself a useful demonstration that this is an FSEvents-specific
///   bug.
#[gpui::test]
async fn test_realfs_watch_aliased_watch_paths_deliver_events(
    executor: BackgroundExecutor,
    cx: &mut TestAppContext,
) {
    cx.executor().allow_parking();

    let fs = RealFs::new(None, executor.clone());
    let temp_dir = TempDir::new().expect("create temp dir");
    let root = temp_dir.path().to_path_buf();
    let latency = Duration::from_millis(10);

    // Probe the real filesystem for case sensitivity rather than guessing from
    // the platform.
    std::fs::create_dir_all(root.join("CaseProbe")).expect("create case probe dir");
    let case_insensitive = root.join("caseprobe").exists();
    eprintln!("filesystem is case-insensitive: {case_insensitive}");

    struct Scenario {
        name: &'static str,
        events: Pin<Box<dyn Send + futures::Stream<Item = Vec<PathEvent>>>>,
        _watcher: Arc<dyn Watcher>,
        path_matches: Box<dyn Fn(&Path) -> bool + Send + Sync>,
        action: Option<Box<dyn FnOnce() + Send>>,
    }

    let mut scenarios: Vec<Scenario> = Vec::new();
    let mut skipped: Vec<String> = Vec::new();

    // --- Headline residual bug: watch path traverses a symlinked ancestor. ---
    {
        let real = root.join("ancestor_real");
        let inner = real.join("inner");
        std::fs::create_dir_all(&inner).expect("create symlinked-ancestor target");
        let link = root.join("ancestor_link");
        match make_dir_symlink(&real, &link) {
            Ok(()) => {
                let (events, watcher) = fs.watch(&link.join("inner"), latency).await;
                let file = inner.join("symlink_ancestor.txt");
                scenarios.push(Scenario {
                    name: "symlink_ancestor",
                    events,
                    _watcher: watcher,
                    path_matches: Box::new(|path| {
                        path.ends_with(Path::new("inner/symlink_ancestor.txt"))
                    }),
                    action: Some(Box::new(move || {
                        std::fs::write(&file, b"x").expect("write symlink-ancestor file");
                    })),
                });
            }
            Err(error) => skipped.push(format!("symlink_ancestor (cannot symlink: {error})")),
        }
    }

    // --- Control: watching a symlinked root IS handled (RealFs::watch follows
    //     the root symlink and also watches the target). ---
    {
        let real = root.join("root_real");
        std::fs::create_dir_all(&real).expect("create symlinked-root target");
        let link = root.join("root_link");
        match make_dir_symlink(&real, &link) {
            Ok(()) => {
                let (events, watcher) = fs.watch(&link, latency).await;
                let file = real.join("symlink_root.txt");
                scenarios.push(Scenario {
                    name: "symlink_root",
                    events,
                    _watcher: watcher,
                    path_matches: Box::new(|path| path.ends_with(Path::new("symlink_root.txt"))),
                    action: Some(Box::new(move || {
                        std::fs::write(&file, b"x").expect("write symlink-root file");
                    })),
                });
            }
            Err(error) => skipped.push(format!("symlink_root (cannot symlink: {error})")),
        }
    }

    // --- Control: wrong-case watch root (the originally-reported bug, which the
    //     real-casing fix already addresses). ---
    if case_insensitive {
        let real = root.join("CaseAlpha");
        std::fs::create_dir_all(&real).expect("create wrong-case root");
        let lower = PathBuf::from(real.to_string_lossy().to_lowercase());
        let (events, watcher) = fs.watch(&lower, latency).await;
        let file = real.join("alpha.txt");
        scenarios.push(Scenario {
            name: "wrong_case_root",
            events,
            _watcher: watcher,
            path_matches: Box::new(|path| path.ends_with(Path::new("alpha.txt"))),
            action: Some(Box::new(move || {
                std::fs::write(&file, b"x").expect("write wrong-case-root file");
            })),
        });
    } else {
        skipped.push("wrong_case_root (case-sensitive fs)".to_owned());
    }

    // --- Control: wrong-case nested watch path. ---
    if case_insensitive {
        let real = root.join("CaseBravo").join("Inner");
        std::fs::create_dir_all(&real).expect("create wrong-case nested dir");
        let lower = PathBuf::from(real.to_string_lossy().to_lowercase());
        let (events, watcher) = fs.watch(&lower, latency).await;
        let file = real.join("bravo.txt");
        scenarios.push(Scenario {
            name: "nested_wrong_case",
            events,
            _watcher: watcher,
            path_matches: Box::new(|path| path.ends_with(Path::new("bravo.txt"))),
            action: Some(Box::new(move || {
                std::fs::write(&file, b"x").expect("write nested-wrong-case file");
            })),
        });
    } else {
        skipped.push("nested_wrong_case (case-sensitive fs)".to_owned());
    }

    // --- Residual bug: the watched root is renamed to a different casing after
    //     the watch is established, so later events arrive under a spelling the
    //     registered (old-case) root no longer matches. ---
    if case_insensitive {
        let real = root.join("CaseEcho");
        std::fs::create_dir_all(&real).expect("create case-rename dir");
        let (events, watcher) = fs.watch(&real, latency).await;
        let renamed = root.join("CASEECHO");
        let file = renamed.join("echo.txt");
        scenarios.push(Scenario {
            name: "case_rename_root",
            events,
            _watcher: watcher,
            path_matches: Box::new(|path| path.ends_with(Path::new("echo.txt"))),
            action: Some(Box::new(move || {
                std::fs::rename(&real, &renamed).expect("case-only rename of watched root");
                std::fs::write(&file, b"x").expect("write case-rename file");
            })),
        });
    } else {
        skipped.push("case_rename_root (case-sensitive fs)".to_owned());
    }

    // Let every watch settle before mutating, then perform all mutations.
    executor.timer(Duration::from_millis(250)).await;
    for scenario in &mut scenarios {
        if let Some(action) = scenario.action.take() {
            action();
        }
    }

    let mut failures = Vec::new();
    for scenario in &mut scenarios {
        let delivered = watcher_delivered_event(
            &mut scenario.events,
            &executor,
            Duration::from_secs(3),
            scenario.path_matches.as_ref(),
        )
        .await;
        eprintln!("scenario {}: delivered={delivered}", scenario.name);
        if !delivered {
            failures.push(scenario.name);
        }
    }

    for name in &skipped {
        eprintln!("scenario skipped: {name}");
    }

    assert!(
        failures.is_empty(),
        "watchers failed to deliver events for {failures:?} (skipped: {skipped:?})"
    );
}

#[gpui::test]
#[ignore = "stress test; run explicitly when needed"]
async fn test_realfs_watch_stress_reports_missed_paths(
    executor: BackgroundExecutor,
    cx: &mut TestAppContext,
) {
    const FILE_COUNT: usize = 32000;
    cx.executor().allow_parking();

    let fs = RealFs::new(None, executor.clone());
    let temp_dir = TempDir::new().expect("create temp dir");
    let root = temp_dir.path();

    let mut file_paths = Vec::with_capacity(FILE_COUNT);
    let mut expected_paths = BTreeSet::new();

    for index in 0..FILE_COUNT {
        let dir_path = root.join(format!("dir-{index:04}"));
        let file_path = dir_path.join("file.txt");
        fs.create_dir(&dir_path).await.expect("create watched dir");
        fs.write(&file_path, b"before")
            .await
            .expect("create initial file");
        expected_paths.insert(file_path.clone());
        file_paths.push(file_path);
    }

    let (mut events, watcher) = fs.watch(root, Duration::from_millis(10)).await;
    let _watcher = watcher;

    for file_path in &expected_paths {
        _watcher
            .add(file_path.parent().expect("file has parent"))
            .expect("add explicit directory watch");
    }

    for (index, file_path) in file_paths.iter().enumerate() {
        let content = format!("after-{index}");
        fs.write(file_path, content.as_bytes())
            .await
            .expect("modify watched file");
    }

    let mut changed_paths = BTreeSet::new();
    let mut rescan_count: u32 = 0;
    let timeout = executor.timer(Duration::from_secs(10)).fuse();

    futures::pin_mut!(timeout);

    let mut ticks = 0;
    while ticks < 1000 {
        if let Some(batch) = events.next().fuse().now_or_never().flatten() {
            for event in batch {
                if event.kind == Some(PathEventKind::Rescan) {
                    rescan_count += 1;
                }
                if expected_paths.contains(&event.path) {
                    changed_paths.insert(event.path);
                }
            }
            if changed_paths.len() == expected_paths.len() {
                break;
            }
            ticks = 0;
        } else {
            ticks += 1;
            executor.timer(Duration::from_millis(10)).await;
        }
    }

    let missed_paths: BTreeSet<_> = expected_paths.difference(&changed_paths).cloned().collect();

    eprintln!(
        "realfs watch stress: expected={}, observed={}, missed={}, rescan={}",
        expected_paths.len(),
        changed_paths.len(),
        missed_paths.len(),
        rescan_count
    );

    assert!(
        missed_paths.is_empty() || rescan_count > 0,
        "missed {} paths without rescan being reported",
        missed_paths.len()
    );
}

fn extra_mtime_case() -> (MTime, MTime) {
    (
        MTime::from_seconds_and_nanos(10, 250),
        MTime::from_seconds_and_nanos(20, 500),
    )
}

#[test]
fn extra_mtime_epoch_roundtrip() {
    let time = MTime::from_seconds_and_nanos(0, 0);
    assert_eq!(time.to_seconds_and_nanos_for_persistence(), Some((0, 0)));
}

#[test]
fn extra_mtime_seconds_roundtrip() {
    let time = MTime::from_seconds_and_nanos(123, 0);
    assert_eq!(time.to_seconds_and_nanos_for_persistence(), Some((123, 0)));
}

#[test]
fn extra_mtime_nanos_roundtrip() {
    let time = MTime::from_seconds_and_nanos(123, 456_789);
    assert_eq!(
        time.to_seconds_and_nanos_for_persistence(),
        Some((123, 456_789))
    );
}

#[test]
fn extra_mtime_max_nanos_roundtrip() {
    let time = MTime::from_seconds_and_nanos(7, 999_999_999);
    assert_eq!(
        time.to_seconds_and_nanos_for_persistence(),
        Some((7, 999_999_999))
    );
}

#[test]
fn extra_mtime_timestamp_for_user_epoch() {
    let time = MTime::from_seconds_and_nanos(0, 0);
    assert_eq!(time.timestamp_for_user(), std::time::UNIX_EPOCH);
}

#[test]
fn extra_mtime_timestamp_for_user_seconds() {
    let time = MTime::from_seconds_and_nanos(42, 0);
    assert_eq!(
        time.timestamp_for_user(),
        std::time::UNIX_EPOCH + std::time::Duration::from_secs(42)
    );
}

#[test]
fn extra_mtime_timestamp_for_user_nanos() {
    let time = MTime::from_seconds_and_nanos(42, 900);
    assert_eq!(
        time.timestamp_for_user(),
        std::time::UNIX_EPOCH + std::time::Duration::new(42, 900)
    );
}

#[test]
fn extra_mtime_greater_than_earlier() {
    let (earlier, later) = extra_mtime_case();
    assert!(later.bad_is_greater_than(earlier));
    assert!(!earlier.bad_is_greater_than(later));
}

#[test]
fn extra_mtime_greater_than_equal_false() {
    let (earlier, _) = extra_mtime_case();
    assert!(!earlier.bad_is_greater_than(earlier));
}

#[test]
fn extra_mtime_greater_than_by_nanos() {
    let earlier = MTime::from_seconds_and_nanos(10, 100);
    let later = MTime::from_seconds_and_nanos(10, 101);
    assert!(later.bad_is_greater_than(earlier));
    assert!(!earlier.bad_is_greater_than(later));
}

#[test]
fn extra_mtime_equality_ignores_representation() {
    let left = MTime::from_seconds_and_nanos(5, 10);
    let right = MTime::from_seconds_and_nanos(4, 1_000_000_010);
    assert_eq!(left, right);
}

#[test]
fn extra_path_event_into_path_buf() {
    let path = PathBuf::from("/root/file.txt");
    let event = PathEvent {
        path: path.clone(),
        kind: Some(PathEventKind::Changed),
    };
    assert_eq!(PathBuf::from(event), path);
}

#[test]
fn extra_path_event_kind_order_creation_before_change() {
    assert!(PathEventKind::Removed < PathEventKind::Created);
    assert!(PathEventKind::Created < PathEventKind::Changed);
}

#[test]
fn extra_path_event_kind_order_change_before_rescan() {
    assert!(PathEventKind::Changed < PathEventKind::Rescan);
}

#[test]
fn extra_trash_id_proto_roundtrip() {
    for (value, expected) in [
        (0_u64, 1_u64 << 32),
        (1_u64, (1_u64 << 32) | 1),
        (42_u64, (1_u64 << 32) | 42),
        (999_999_u64, (1_u64 << 32) | 999_999),
        ((3_u64 << 32) | 7, (3_u64 << 32) | 7),
        ((2_u64 << 32) | 9, (3_u64 << 32) | 9),
    ] {
        assert_eq!(TrashId::from_proto(value).to_proto(), expected);
    }
}

macro_rules! extra_fs_test {
    ($name:ident, |$fs:ident| $body:block) => {
        #[gpui::test]
        async fn $name(executor: BackgroundExecutor) {
            let $fs = FakeFs::new(executor.clone());
            $fs.create_dir(Path::new("/root")).await.unwrap();
            $body
        }
    };
}

extra_fs_test!(extra_fs_is_fake, |fs| {
    assert!(fs.is_fake());
    assert!(Arc::ptr_eq(&fs.as_fake(), &fs));
});

extra_fs_test!(extra_fs_case_sensitive_by_default, |fs| {
    assert!(fs.is_case_sensitive().await);
    assert!(fs.is_path_case_sensitive(Path::new("/root")));
});

extra_fs_test!(extra_fs_set_case_sensitive_false, |fs| {
    fs.set_case_sensitive(false);
    assert!(!fs.is_case_sensitive().await);
    assert!(!fs.is_path_case_sensitive(Path::new("/root")));
    fs.write(Path::new("/root/File.TXT"), b"hello")
        .await
        .unwrap();
    assert!(fs.is_file(Path::new("/root/file.txt")).await);
    assert_eq!(fs.load(Path::new("/root/file.txt")).await.unwrap(), "hello");
    assert_eq!(
        fs.canonicalize(Path::new("/root/file.txt")).await.unwrap(),
        PathBuf::from("/root/File.TXT")
    );
});

extra_fs_test!(extra_fs_case_sensitive_rejects_case_mismatch, |fs| {
    assert!(fs.is_case_sensitive().await);
    assert!(fs.is_path_case_sensitive(Path::new("/root")));
    fs.write(Path::new("/root/File.TXT"), b"hello")
        .await
        .unwrap();
    assert!(!fs.is_file(Path::new("/root/file.txt")).await);
    assert!(fs.canonicalize(Path::new("/root/file.txt")).await.is_err());
});

extra_fs_test!(extra_fs_create_dir_nested_chain, |fs| {
    fs.create_dir(Path::new("/a/b/c")).await.unwrap();
    assert!(fs.is_dir(Path::new("/a")).await);
    assert!(fs.is_dir(Path::new("/a/b")).await);
    assert!(fs.is_dir(Path::new("/a/b/c")).await);
    assert!(!fs.is_file(Path::new("/a/b/c")).await);
});

extra_fs_test!(extra_fs_create_dir_existing_is_ok, |fs| {
    fs.create_dir(Path::new("/a/b")).await.unwrap();
    fs.create_dir(Path::new("/a/b")).await.unwrap();
    assert!(fs.is_dir(Path::new("/a/b")).await);
});

extra_fs_test!(extra_fs_create_dir_assigns_distinct_inodes, |fs| {
    fs.create_dir(Path::new("/a/b")).await.unwrap();
    let a = fs.metadata(Path::new("/a")).await.unwrap().unwrap();
    let b = fs.metadata(Path::new("/a/b")).await.unwrap().unwrap();
    assert_ne!(a.inode, b.inode);
    assert!(!a.mtime.bad_is_greater_than(b.mtime));
});

extra_fs_test!(extra_fs_metadata_missing_returns_none, |fs| {
    assert!(fs.metadata(Path::new("/missing")).await.unwrap().is_none());
});

extra_fs_test!(extra_fs_metadata_counts_calls, |fs| {
    fs.create_dir(Path::new("/root")).await.unwrap();
    let before = fs.metadata_call_count();
    #[expect(
        clippy::let_underscore_must_use,
        reason = "The error has to be handled"
    )]
    let _ = fs.metadata(Path::new("/root")).await;
    #[expect(
        clippy::let_underscore_must_use,
        reason = "The error has to be handled"
    )]
    let _ = fs.metadata(Path::new("/missing")).await;
    assert!(fs.metadata_call_count() >= before + 2);
});

extra_fs_test!(extra_fs_is_file_and_dir_missing_false, |fs| {
    assert!(!fs.is_file(Path::new("/missing")).await);
    assert!(!fs.is_dir(Path::new("/missing")).await);
});

extra_fs_test!(extra_fs_metadata_reports_file_len, |fs| {
    fs.insert_file(Path::new("/root/file.txt"), b"0123456789".to_vec())
        .await;
    let metadata = fs
        .metadata(Path::new("/root/file.txt"))
        .await
        .unwrap()
        .unwrap();
    assert!(!metadata.is_dir);
    assert!(!metadata.is_symlink);
    assert_eq!(metadata.len, 10);
    assert!(metadata.is_writable);
    assert!(!metadata.is_executable);
    assert!(!metadata.is_fifo);
});

extra_fs_test!(extra_fs_insert_file_load_string, |fs| {
    fs.insert_file(Path::new("/root/file.txt"), b"hello".to_vec())
        .await;
    assert_eq!(fs.load(Path::new("/root/file.txt")).await.unwrap(), "hello");
});

extra_fs_test!(extra_fs_insert_file_load_bytes, |fs| {
    fs.insert_file(Path::new("/root/file.bin"), vec![0, 1, 2, 255])
        .await;
    assert_eq!(
        fs.load_bytes(Path::new("/root/file.bin")).await.unwrap(),
        vec![0, 1, 2, 255]
    );
});

extra_fs_test!(extra_fs_load_invalid_utf8_errors, |fs| {
    fs.insert_file(Path::new("/root/file.bin"), vec![0, 255, 1])
        .await;
    assert!(fs.load(Path::new("/root/file.bin")).await.is_err());
});

extra_fs_test!(extra_fs_load_missing_errors, |fs| {
    assert!(fs.load(Path::new("/root/missing")).await.is_err());
    assert!(fs.load_bytes(Path::new("/root/missing")).await.is_err());
});

extra_fs_test!(extra_fs_read_file_sync_reads_bytes, |fs| {
    fs.insert_file(Path::new("/root/file.txt"), b"sync".to_vec())
        .await;
    assert_eq!(
        fs.read_file_sync(Path::new("/root/file.txt")).unwrap(),
        b"sync"
    );
    assert!(fs.read_file_sync(Path::new("/root/missing")).is_err());
});

extra_fs_test!(extra_fs_write_creates_parent_directories, |fs| {
    fs.write(Path::new("/root/a/b/file.txt"), b"content")
        .await
        .unwrap();
    assert!(fs.is_dir(Path::new("/root/a/b")).await);
    assert_eq!(
        fs.load(Path::new("/root/a/b/file.txt")).await.unwrap(),
        "content"
    );
});

extra_fs_test!(extra_fs_write_overwrites_content, |fs| {
    fs.insert_file(Path::new("/root/file.txt"), b"old".to_vec())
        .await;
    fs.write(Path::new("/root/file.txt"), b"newer")
        .await
        .unwrap();
    assert_eq!(fs.load(Path::new("/root/file.txt")).await.unwrap(), "newer");
});

extra_fs_test!(extra_fs_write_count_for_path, |fs| {
    fs.insert_file(Path::new("/root/file.txt"), b"one".to_vec())
        .await;
    fs.write(Path::new("/root/file.txt"), b"two").await.unwrap();
    fs.write(Path::new("/root/file.txt"), b"three")
        .await
        .unwrap();
    assert_eq!(fs.write_count_for_path(Path::new("/root/file.txt")), 3);
    assert_eq!(fs.write_count_for_path(Path::new("/root/other.txt")), 0);
});

extra_fs_test!(extra_fs_atomic_write_needs_the_folder, |fs| {
    let path = PathBuf::from("/root/a/b.txt");
    assert!(
        fs.atomic_write(path.clone(), "atomic".into())
            .await
            .is_err()
    );
    fs.create_dir(Path::new("/root/a")).await.unwrap();
    fs.atomic_write(path.clone(), "atomic".into())
        .await
        .unwrap();
    assert_eq!(fs.load(&path).await.unwrap(), "atomic");
});

extra_fs_test!(extra_fs_atomic_write_replaces_content, |fs| {
    fs.insert_file(Path::new("/root/file.txt"), b"old".to_vec())
        .await;
    fs.atomic_write(PathBuf::from("/root/file.txt"), "new".into())
        .await
        .unwrap();
    assert_eq!(fs.load(Path::new("/root/file.txt")).await.unwrap(), "new");
});

extra_fs_test!(extra_fs_get_and_increment_mtime_monotonic, |fs| {
    let first = fs.get_and_increment_mtime();
    let second = fs.get_and_increment_mtime();
    assert!(second.bad_is_greater_than(first));
});

extra_fs_test!(extra_fs_set_next_mtime, |fs| {
    let target = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_000);
    fs.set_next_mtime(target);
    let mtime = fs.get_and_increment_mtime();
    assert_eq!(mtime.timestamp_for_user(), target);
});

extra_fs_test!(extra_fs_touch_path_creates_missing_file, |fs| {
    fs.touch_path(Path::new("/root/touched.txt")).await;
    assert!(fs.is_file(Path::new("/root/touched.txt")).await);
    let metadata = fs
        .metadata(Path::new("/root/touched.txt"))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(metadata.len, 0);
});

extra_fs_test!(extra_fs_touch_path_updates_existing_mtime, |fs| {
    fs.insert_file(Path::new("/root/file.txt"), b"body".to_vec())
        .await;
    let before = fs
        .metadata(Path::new("/root/file.txt"))
        .await
        .unwrap()
        .unwrap();
    fs.touch_path(Path::new("/root/file.txt")).await;
    let after = fs
        .metadata(Path::new("/root/file.txt"))
        .await
        .unwrap()
        .unwrap();
    assert!(after.mtime.bad_is_greater_than(before.mtime));
    assert_eq!(fs.load(Path::new("/root/file.txt")).await.unwrap(), "body");
});

extra_fs_test!(extra_fs_path_exists_file_dir_and_missing, |fs| {
    fs.create_dir(Path::new("/root/dir")).await.unwrap();
    fs.insert_file(Path::new("/root/file.txt"), Vec::new())
        .await;
    assert!(fs.path_exists(Path::new("/root/dir")));
    assert!(fs.path_exists(Path::new("/root/file.txt")));
    assert!(!fs.path_exists(Path::new("/root/missing")));
});

extra_fs_test!(extra_fs_path_exists_broken_symlink, |fs| {
    fs.create_dir(Path::new("/root")).await.unwrap();
    fs.create_symlink(Path::new("/root/link"), PathBuf::from("/root/missing"))
        .await
        .unwrap();
    assert!(fs.path_exists(Path::new("/root/link")));
});

extra_fs_test!(extra_fs_create_file_new_empty, |fs| {
    fs.create_dir(Path::new("/root")).await.unwrap();
    fs.create_file(Path::new("/root/new.txt"), Default::default())
        .await
        .unwrap();
    assert!(fs.is_file(Path::new("/root/new.txt")).await);
    assert_eq!(fs.load(Path::new("/root/new.txt")).await.unwrap(), "");
});

extra_fs_test!(extra_fs_create_file_missing_parent_errors, |fs| {
    assert!(
        fs.create_file(Path::new("/root/missing/file.txt"), Default::default())
            .await
            .is_err()
    );
});

extra_fs_test!(extra_fs_create_file_existing_errors_by_default, |fs| {
    fs.insert_file(Path::new("/root/file.txt"), b"keep".to_vec())
        .await;
    let result = fs
        .create_file(Path::new("/root/file.txt"), Default::default())
        .await;
    assert!(result.is_err());
    assert_eq!(fs.load(Path::new("/root/file.txt")).await.unwrap(), "keep");
});

extra_fs_test!(extra_fs_create_file_ignore_if_exists_keeps_content, |fs| {
    fs.insert_file(Path::new("/root/file.txt"), b"keep".to_vec())
        .await;
    fs.create_file(
        Path::new("/root/file.txt"),
        CreateOptions {
            overwrite: false,
            ignore_if_exists: true,
        },
    )
    .await
    .unwrap();
    assert_eq!(fs.load(Path::new("/root/file.txt")).await.unwrap(), "keep");
});

extra_fs_test!(extra_fs_create_file_overwrite_clears_content, |fs| {
    fs.insert_file(Path::new("/root/file.txt"), b"old".to_vec())
        .await;
    fs.create_file(
        Path::new("/root/file.txt"),
        CreateOptions {
            overwrite: true,
            ignore_if_exists: false,
        },
    )
    .await
    .unwrap();
    assert_eq!(fs.load(Path::new("/root/file.txt")).await.unwrap(), "");
    let metadata = fs
        .metadata(Path::new("/root/file.txt"))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(metadata.len, 0);
});

extra_fs_test!(extra_fs_create_symlink_and_read_link, |fs| {
    fs.create_dir(Path::new("/root")).await.unwrap();
    fs.insert_file(Path::new("/root/target.txt"), b"target".to_vec())
        .await;
    fs.create_symlink(Path::new("/root/link"), PathBuf::from("/root/target.txt"))
        .await
        .unwrap();
    assert_eq!(
        fs.read_link(Path::new("/root/link")).await.unwrap(),
        PathBuf::from("/root/target.txt")
    );
    assert_eq!(fs.load(Path::new("/root/link")).await.unwrap(), "target");
});

extra_fs_test!(extra_fs_create_symlink_keeps_an_existing_link, |fs| {
    fs.create_dir(Path::new("/root")).await.unwrap();
    fs.create_symlink(Path::new("/root/link"), PathBuf::from("/root/one"))
        .await
        .unwrap();
    assert!(
        fs.create_symlink(Path::new("/root/link"), PathBuf::from("/root/two"))
            .await
            .is_err()
    );
    assert_eq!(
        fs.read_link(Path::new("/root/link")).await.unwrap(),
        PathBuf::from("/root/one")
    );
});

extra_fs_test!(extra_fs_read_link_on_regular_file_errors, |fs| {
    fs.insert_file(Path::new("/root/file.txt"), Vec::new())
        .await;
    assert!(fs.read_link(Path::new("/root/file.txt")).await.is_err());
});

extra_fs_test!(extra_fs_read_link_missing_errors, |fs| {
    assert!(fs.read_link(Path::new("/root/missing")).await.is_err());
});

extra_fs_test!(extra_fs_metadata_symlink_points_at_target, |fs| {
    fs.create_dir(Path::new("/root")).await.unwrap();
    fs.insert_file(Path::new("/root/target.txt"), b"1234".to_vec())
        .await;
    fs.create_symlink(Path::new("/root/link"), PathBuf::from("/root/target.txt"))
        .await
        .unwrap();
    let metadata = fs.metadata(Path::new("/root/link")).await.unwrap().unwrap();
    assert!(metadata.is_symlink);
    assert!(!metadata.is_dir);
    assert_eq!(metadata.len, 4);
});

extra_fs_test!(extra_fs_metadata_describes_a_broken_symlink, |fs| {
    fs.create_dir(Path::new("/root")).await.unwrap();
    fs.create_symlink(Path::new("/root/link"), PathBuf::from("/root/missing"))
        .await
        .unwrap();
    let metadata = fs.metadata(Path::new("/root/link")).await.unwrap().unwrap();
    assert!(metadata.is_symlink);
    assert!(!metadata.is_dir);
});

extra_fs_test!(extra_fs_is_dir_follows_symlink, |fs| {
    fs.create_dir(Path::new("/root/target")).await.unwrap();
    fs.create_symlink(Path::new("/root/link"), PathBuf::from("/root/target"))
        .await
        .unwrap();
    assert!(fs.is_dir(Path::new("/root/link")).await);
    assert!(!fs.is_file(Path::new("/root/link")).await);
});

extra_fs_test!(
    extra_fs_canonicalize_follows_symlink_and_parent_components,
    |fs| {
        fs.insert_tree(
            path!("/root"),
            json!({
                "dir": {
                    "file.txt": "body"
                }
            }),
        )
        .await;
        fs.create_symlink(Path::new("/root/link"), PathBuf::from("dir"))
            .await
            .unwrap();
        assert_eq!(
            fs.canonicalize(Path::new("/root/link/file.txt"))
                .await
                .unwrap(),
            PathBuf::from("/root/dir/file.txt")
        );
        assert_eq!(
            fs.canonicalize(Path::new("/root/dir/./sub/../file.txt"))
                .await
                .unwrap(),
            PathBuf::from("/root/dir/file.txt")
        );
    }
);

extra_fs_test!(extra_fs_canonicalize_missing_errors, |fs| {
    assert!(fs.canonicalize(Path::new("/root/missing")).await.is_err());
});

extra_fs_test!(extra_fs_rename_to_new_path, |fs| {
    fs.insert_file(Path::new("/root/old.txt"), b"moved".to_vec())
        .await;
    fs.rename(
        Path::new("/root/old.txt"),
        Path::new("/root/new.txt"),
        Default::default(),
    )
    .await
    .unwrap();
    assert!(!fs.is_file(Path::new("/root/old.txt")).await);
    assert_eq!(fs.load(Path::new("/root/new.txt")).await.unwrap(), "moved");
});

extra_fs_test!(extra_fs_rename_existing_errors_by_default, |fs| {
    fs.insert_file(Path::new("/root/source.txt"), b"source".to_vec())
        .await;
    fs.insert_file(Path::new("/root/target.txt"), b"target".to_vec())
        .await;
    let result = fs
        .rename(
            Path::new("/root/source.txt"),
            Path::new("/root/target.txt"),
            Default::default(),
        )
        .await;
    assert!(result.is_err());
    assert_eq!(
        fs.load(Path::new("/root/source.txt")).await.unwrap(),
        "source"
    );
    assert_eq!(
        fs.load(Path::new("/root/target.txt")).await.unwrap(),
        "target"
    );
});

extra_fs_test!(extra_fs_rename_ignore_if_exists_keeps_both, |fs| {
    fs.insert_file(Path::new("/root/source.txt"), b"source".to_vec())
        .await;
    fs.insert_file(Path::new("/root/target.txt"), b"target".to_vec())
        .await;
    fs.rename(
        Path::new("/root/source.txt"),
        Path::new("/root/target.txt"),
        RenameOptions {
            ignore_if_exists: true,
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert_eq!(
        fs.load(Path::new("/root/source.txt")).await.unwrap(),
        "source"
    );
    assert_eq!(
        fs.load(Path::new("/root/target.txt")).await.unwrap(),
        "target"
    );
});

extra_fs_test!(extra_fs_rename_overwrite_replaces_target, |fs| {
    fs.insert_file(Path::new("/root/source.txt"), b"source".to_vec())
        .await;
    fs.insert_file(Path::new("/root/target.txt"), b"target".to_vec())
        .await;
    fs.rename(
        Path::new("/root/source.txt"),
        Path::new("/root/target.txt"),
        RenameOptions {
            overwrite: true,
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert!(!fs.is_file(Path::new("/root/source.txt")).await);
    assert_eq!(
        fs.load(Path::new("/root/target.txt")).await.unwrap(),
        "source"
    );
});

extra_fs_test!(extra_fs_rename_create_parents, |fs| {
    fs.insert_file(Path::new("/root/source.txt"), b"source".to_vec())
        .await;
    fs.rename(
        Path::new("/root/source.txt"),
        Path::new("/root/new/nested/target.txt"),
        RenameOptions {
            create_parents: true,
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert_eq!(
        fs.load(Path::new("/root/new/nested/target.txt"))
            .await
            .unwrap(),
        "source"
    );
});

extra_fs_test!(extra_fs_rename_missing_source_errors, |fs| {
    fs.create_dir(Path::new("/root")).await.unwrap();
    let result = fs
        .rename(
            Path::new("/root/missing.txt"),
            Path::new("/root/new.txt"),
            Default::default(),
        )
        .await;
    assert!(result.is_err());
    assert!(!fs.path_exists(Path::new("/root/new.txt")));
});

extra_fs_test!(extra_fs_copy_file_copies_bytes, |fs| {
    fs.insert_file(Path::new("/root/source.bin"), vec![1, 2, 3])
        .await;
    fs.copy_file(
        Path::new("/root/source.bin"),
        Path::new("/root/target.bin"),
        Default::default(),
    )
    .await
    .unwrap();
    assert_eq!(
        fs.load_bytes(Path::new("/root/target.bin")).await.unwrap(),
        vec![1, 2, 3]
    );
    assert_eq!(
        fs.load_bytes(Path::new("/root/source.bin")).await.unwrap(),
        vec![1, 2, 3]
    );
});

extra_fs_test!(extra_fs_copy_file_existing_errors_by_default, |fs| {
    fs.insert_file(Path::new("/root/source.bin"), b"new".to_vec())
        .await;
    fs.insert_file(Path::new("/root/target.bin"), b"old".to_vec())
        .await;
    let result = fs
        .copy_file(
            Path::new("/root/source.bin"),
            Path::new("/root/target.bin"),
            Default::default(),
        )
        .await;
    assert!(result.is_err());
    assert_eq!(fs.load(Path::new("/root/target.bin")).await.unwrap(), "old");
});

extra_fs_test!(extra_fs_copy_file_ignore_if_exists_keeps_target, |fs| {
    fs.insert_file(Path::new("/root/source.bin"), b"new".to_vec())
        .await;
    fs.insert_file(Path::new("/root/target.bin"), b"old".to_vec())
        .await;
    fs.copy_file(
        Path::new("/root/source.bin"),
        Path::new("/root/target.bin"),
        CopyOptions {
            overwrite: false,
            ignore_if_exists: true,
        },
    )
    .await
    .unwrap();
    assert_eq!(fs.load(Path::new("/root/target.bin")).await.unwrap(), "old");
});

extra_fs_test!(extra_fs_copy_file_overwrite_replaces_content, |fs| {
    fs.insert_file(Path::new("/root/source.bin"), b"new".to_vec())
        .await;
    fs.insert_file(Path::new("/root/target.bin"), b"old".to_vec())
        .await;
    fs.copy_file(
        Path::new("/root/source.bin"),
        Path::new("/root/target.bin"),
        CopyOptions {
            overwrite: true,
            ignore_if_exists: false,
        },
    )
    .await
    .unwrap();
    assert_eq!(fs.load(Path::new("/root/target.bin")).await.unwrap(), "new");
});

extra_fs_test!(extra_fs_copy_file_missing_source_errors, |fs| {
    fs.create_dir(Path::new("/root")).await.unwrap();
    assert!(
        fs.copy_file(
            Path::new("/root/missing.bin"),
            Path::new("/root/target.bin"),
            Default::default(),
        )
        .await
        .is_err()
    );
});

extra_fs_test!(extra_fs_copy_file_onto_directory_errors, |fs| {
    fs.insert_file(Path::new("/root/source.bin"), b"new".to_vec())
        .await;
    fs.create_dir(Path::new("/root/target")).await.unwrap();
    assert!(
        fs.copy_file(
            Path::new("/root/source.bin"),
            Path::new("/root/target"),
            CopyOptions {
                overwrite: true,
                ignore_if_exists: false,
            },
        )
        .await
        .is_err()
    );
    assert!(fs.is_dir(Path::new("/root/target")).await);
});

extra_fs_test!(extra_fs_remove_file_deletes_it, |fs| {
    fs.insert_file(Path::new("/root/file.txt"), b"body".to_vec())
        .await;
    fs.remove_file(Path::new("/root/file.txt"), Default::default())
        .await
        .unwrap();
    assert!(!fs.is_file(Path::new("/root/file.txt")).await);
    assert!(fs.load(Path::new("/root/file.txt")).await.is_err());
});

extra_fs_test!(extra_fs_remove_file_missing_errors, |fs| {
    fs.create_dir(Path::new("/root")).await.unwrap();
    assert!(
        fs.remove_file(Path::new("/root/missing"), Default::default())
            .await
            .is_err()
    );
});

extra_fs_test!(extra_fs_remove_file_missing_ignore_if_not_exists, |fs| {
    fs.create_dir(Path::new("/root")).await.unwrap();
    fs.remove_file(
        Path::new("/root/missing"),
        RemoveOptions {
            recursive: false,
            ignore_if_not_exists: true,
        },
    )
    .await
    .unwrap();
});

extra_fs_test!(extra_fs_remove_file_on_directory_errors, |fs| {
    fs.create_dir(Path::new("/root/dir")).await.unwrap();
    assert!(
        fs.remove_file(Path::new("/root/dir"), Default::default())
            .await
            .is_err()
    );
    assert!(fs.is_dir(Path::new("/root/dir")).await);
});

extra_fs_test!(extra_fs_remove_file_symlink_leaves_target, |fs| {
    fs.insert_file(Path::new("/root/target.txt"), b"body".to_vec())
        .await;
    fs.create_symlink(Path::new("/root/link"), PathBuf::from("/root/target.txt"))
        .await
        .unwrap();
    fs.remove_file(Path::new("/root/link"), Default::default())
        .await
        .unwrap();
    assert!(!fs.path_exists(Path::new("/root/link")));
    assert_eq!(
        fs.load(Path::new("/root/target.txt")).await.unwrap(),
        "body"
    );
});

extra_fs_test!(extra_fs_remove_dir_non_recursive_nonempty_errors, |fs| {
    fs.write(Path::new("/root/dir/file.txt"), b"body")
        .await
        .unwrap();
    assert!(
        fs.remove_dir(Path::new("/root/dir"), Default::default())
            .await
            .is_err()
    );
    assert!(fs.is_file(Path::new("/root/dir/file.txt")).await);
});

extra_fs_test!(extra_fs_remove_dir_recursive_removes_children, |fs| {
    fs.write(Path::new("/root/dir/sub/file.txt"), b"body")
        .await
        .unwrap();
    fs.remove_dir(
        Path::new("/root/dir"),
        RemoveOptions {
            recursive: true,
            ignore_if_not_exists: false,
        },
    )
    .await
    .unwrap();
    assert!(!fs.path_exists(Path::new("/root/dir")));
    assert!(!fs.path_exists(Path::new("/root/dir/sub/file.txt")));
});

extra_fs_test!(extra_fs_remove_dir_missing_errors, |fs| {
    fs.create_dir(Path::new("/root")).await.unwrap();
    assert!(
        fs.remove_dir(Path::new("/root/missing"), Default::default())
            .await
            .is_err()
    );
});

extra_fs_test!(extra_fs_remove_dir_missing_ignore_if_not_exists, |fs| {
    fs.create_dir(Path::new("/root")).await.unwrap();
    fs.remove_dir(
        Path::new("/root/missing"),
        RemoveOptions {
            recursive: false,
            ignore_if_not_exists: true,
        },
    )
    .await
    .unwrap();
});

extra_fs_test!(extra_fs_remove_dir_empty_succeeds, |fs| {
    fs.create_dir(Path::new("/root/dir")).await.unwrap();
    fs.remove_dir(Path::new("/root/dir"), Default::default())
        .await
        .unwrap();
    assert!(!fs.path_exists(Path::new("/root/dir")));
});

extra_fs_test!(extra_fs_remove_dir_on_file_errors, |fs| {
    fs.insert_file(Path::new("/root/file.txt"), b"body".to_vec())
        .await;
    assert!(
        fs.remove_dir(Path::new("/root/file.txt"), Default::default())
            .await
            .is_err()
    );
    assert!(fs.is_file(Path::new("/root/file.txt")).await);
});

extra_fs_test!(extra_fs_remove_dir_root_errors, |fs| {
    assert!(
        fs.remove_dir(Path::new("/"), Default::default())
            .await
            .is_err()
    );
});

extra_fs_test!(extra_fs_remove_dir_injected_error_and_clear, |fs| {
    fs.create_dir(Path::new("/root/dir")).await.unwrap();
    fs.set_remove_dir_error(Path::new("/root/dir"), "disk offline".to_string());
    let error = fs
        .remove_dir(Path::new("/root/dir"), Default::default())
        .await
        .unwrap_err();
    assert!(error.to_string().contains("disk offline"));
    assert!(fs.is_dir(Path::new("/root/dir")).await);
    fs.clear_remove_dir_error(Path::new("/root/dir"));
    fs.remove_dir(Path::new("/root/dir"), Default::default())
        .await
        .unwrap();
    assert!(!fs.path_exists(Path::new("/root/dir")));
});

extra_fs_test!(extra_fs_read_dir_returns_sorted_names, |fs| {
    fs.insert_tree(
        path!("/root"),
        json!({
            "z.txt": "",
            "a.txt": "",
            "m": {
                "inner.txt": ""
            },
            "b.txt": ""
        }),
    )
    .await;
    let mut stream = fs.read_dir(Path::new("/root")).await.unwrap();
    let mut names = Vec::new();
    while let Some(path) = stream.next().await {
        names.push(
            path.unwrap()
                .file_name()
                .unwrap()
                .to_string_lossy()
                .into_owned(),
        );
    }
    assert_eq!(names, vec!["a.txt", "b.txt", "m", "z.txt"]);
});

extra_fs_test!(extra_fs_read_dir_counts_calls, |fs| {
    fs.create_dir(Path::new("/root")).await.unwrap();
    let before = fs.read_dir_call_count();
    #[expect(
        clippy::let_underscore_must_use,
        reason = "The error has to be handled"
    )]
    let _ = fs.read_dir(Path::new("/root")).await.unwrap();
    assert_eq!(fs.read_dir_call_count(), before + 1);
});

extra_fs_test!(extra_fs_read_dir_missing_errors, |fs| {
    assert!(fs.read_dir(Path::new("/root/missing")).await.is_err());
});

extra_fs_test!(extra_fs_read_dir_on_file_errors, |fs| {
    fs.insert_file(Path::new("/root/file.txt"), Vec::new())
        .await;
    assert!(fs.read_dir(Path::new("/root/file.txt")).await.is_err());
});

extra_fs_test!(extra_fs_read_dir_items_recursive_order, |fs| {
    fs.insert_tree(
        path!("/root"),
        json!({
            "b": "",
            "a": {
                "c": "",
                "d": {}
            }
        }),
    )
    .await;
    let items = read_dir_items(fs.as_ref(), Path::new("/root"))
        .await
        .unwrap();
    assert_eq!(
        items,
        vec![
            (PathBuf::from("/root"), true),
            (PathBuf::from("/root/a"), true),
            (PathBuf::from("/root/a/c"), false),
            (PathBuf::from("/root/a/d"), true),
            (PathBuf::from("/root/b"), false),
        ]
    );
});

extra_fs_test!(extra_fs_read_dir_items_single_file, |fs| {
    fs.insert_file(Path::new("/root/file.txt"), b"body".to_vec())
        .await;
    let items = read_dir_items(fs.as_ref(), Path::new("/root/file.txt"))
        .await
        .unwrap();
    assert_eq!(items, vec![(PathBuf::from("/root/file.txt"), false)]);
});

extra_fs_test!(extra_fs_read_dir_items_missing_errors, |fs| {
    assert!(
        read_dir_items(fs.as_ref(), Path::new("/root/missing"))
            .await
            .is_err()
    );
});

extra_fs_test!(extra_fs_copy_recursive_to_new_directory, |fs| {
    fs.insert_tree(
        path!("/src"),
        json!({
            "a.txt": "A",
            "nested": {
                "b.txt": "B"
            }
        }),
    )
    .await;
    copy_recursive(
        fs.as_ref(),
        Path::new("/src"),
        Path::new("/dst"),
        Default::default(),
    )
    .await
    .unwrap();
    assert_eq!(fs.load(Path::new("/dst/a.txt")).await.unwrap(), "A");
    assert_eq!(fs.load(Path::new("/dst/nested/b.txt")).await.unwrap(), "B");
});

extra_fs_test!(extra_fs_copy_recursive_existing_target_errors, |fs| {
    fs.insert_tree(path!("/src"), json!({ "a.txt": "A" })).await;
    fs.create_dir(Path::new("/dst")).await.unwrap();
    assert!(
        copy_recursive(
            fs.as_ref(),
            Path::new("/src"),
            Path::new("/dst"),
            Default::default()
        )
        .await
        .is_err()
    );
});

extra_fs_test!(
    extra_fs_copy_recursive_ignore_if_exists_skips_existing,
    |fs| {
        fs.insert_tree(path!("/src"), json!({ "a.txt": "new" }))
            .await;
        fs.write(Path::new("/dst/a.txt"), b"old").await.unwrap();
        copy_recursive(
            fs.as_ref(),
            Path::new("/src"),
            Path::new("/dst"),
            CopyOptions {
                overwrite: false,
                ignore_if_exists: true,
            },
        )
        .await
        .unwrap();
        assert_eq!(fs.load(Path::new("/dst/a.txt")).await.unwrap(), "old");
    }
);

extra_fs_test!(extra_fs_copy_recursive_overwrite_replaces_existing, |fs| {
    fs.insert_tree(path!("/src"), json!({ "a.txt": "new" }))
        .await;
    fs.write(Path::new("/dst/a.txt"), b"old").await.unwrap();
    copy_recursive(
        fs.as_ref(),
        Path::new("/src"),
        Path::new("/dst"),
        CopyOptions {
            overwrite: true,
            ignore_if_exists: false,
        },
    )
    .await
    .unwrap();
    assert_eq!(fs.load(Path::new("/dst/a.txt")).await.unwrap(), "new");
});

extra_fs_test!(extra_fs_copy_recursive_missing_source_errors, |fs| {
    assert!(
        copy_recursive(
            fs.as_ref(),
            Path::new("/missing"),
            Path::new("/dst"),
            Default::default(),
        )
        .await
        .is_err()
    );
});

extra_fs_test!(extra_fs_open_handle_file_current_path, |fs| {
    fs.insert_file(Path::new("/root/file.txt"), b"body".to_vec())
        .await;
    let handle = fs.open_handle(Path::new("/root/file.txt")).await.unwrap();
    let fs_dyn: Arc<dyn Fs> = fs.clone();
    assert_eq!(
        handle.current_path(&fs_dyn).unwrap(),
        PathBuf::from("/root/file.txt")
    );
});

extra_fs_test!(extra_fs_open_handle_directory_current_path, |fs| {
    fs.create_dir(Path::new("/root/dir")).await.unwrap();
    let handle = fs.open_handle(Path::new("/root/dir")).await.unwrap();
    let fs_dyn: Arc<dyn Fs> = fs.clone();
    assert_eq!(
        handle.current_path(&fs_dyn).unwrap(),
        PathBuf::from("/root/dir")
    );
});

extra_fs_test!(extra_fs_open_handle_missing_errors, |fs| {
    fs.create_dir(Path::new("/root")).await.unwrap();
    assert!(fs.open_handle(Path::new("/root/missing")).await.is_err());
});

extra_fs_test!(extra_fs_open_handle_current_path_after_rename, |fs| {
    fs.insert_file(Path::new("/root/file.txt"), b"body".to_vec())
        .await;
    let handle = fs.open_handle(Path::new("/root/file.txt")).await.unwrap();
    fs.rename(
        Path::new("/root/file.txt"),
        Path::new("/root/renamed.txt"),
        Default::default(),
    )
    .await
    .unwrap();
    let fs_dyn: Arc<dyn Fs> = fs.clone();
    assert_eq!(
        handle.current_path(&fs_dyn).unwrap(),
        PathBuf::from("/root/renamed.txt")
    );
});

extra_fs_test!(extra_fs_open_sync_reads_content, |fs| {
    fs.insert_file(Path::new("/root/file.txt"), b"streamed".to_vec())
        .await;
    let mut reader = fs.open_sync(Path::new("/root/file.txt")).await.unwrap();
    let mut bytes = Vec::new();
    std::io::Read::read_to_end(&mut *reader, &mut bytes).unwrap();
    assert_eq!(bytes, b"streamed");
});

extra_fs_test!(extra_fs_open_sync_missing_errors, |fs| {
    assert!(fs.open_sync(Path::new("/root/missing")).await.is_err());
});

extra_fs_test!(extra_fs_trash_and_restore_file, |fs| {
    let path = PathBuf::from("/root/file.txt");
    fs.insert_file(&path, b"body".to_vec()).await;
    let trash_id = fs.trash(&path, Default::default()).await.unwrap();
    assert!(!fs.is_file(&path).await);
    assert_eq!(fs.trashed_paths(), vec![path.clone()]);
    assert_eq!(fs.original_path_for_trash_id(trash_id), Some(path.clone()));
    let restored = fs.restore(trash_id).await.unwrap();
    assert_eq!(restored, path);
    assert_eq!(fs.load(&path).await.unwrap(), "body");
});

extra_fs_test!(extra_fs_restore_twice_reports_already_restored, |fs| {
    let path = PathBuf::from("/root/file.txt");
    fs.insert_file(&path, b"body".to_vec()).await;
    let trash_id = fs.trash(&path, Default::default()).await.unwrap();
    fs.restore(trash_id).await.unwrap();
    assert!(matches!(
        fs.restore(trash_id).await,
        Err(TrashRestoreError::AlreadyRestored)
    ));
});

extra_fs_test!(extra_fs_restore_collision_reports_path, |fs| {
    let path = PathBuf::from("/root/file.txt");
    fs.insert_file(&path, b"body".to_vec()).await;
    let trash_id = fs.trash(&path, Default::default()).await.unwrap();
    fs.insert_file(&path, b"replacement".to_vec()).await;
    let error = fs.restore(trash_id).await.unwrap_err();
    assert!(
        matches!(error, TrashRestoreError::Collision { ref path } if path == &PathBuf::from("/root/file.txt"))
    );
    assert_eq!(fs.load(&path).await.unwrap(), "replacement");
});

extra_fs_test!(extra_fs_trash_and_restore_directory_recursive, |fs| {
    let path = PathBuf::from("/root/dir");
    fs.write(Path::new("/root/dir/nested/file.txt"), b"body")
        .await
        .unwrap();
    let trash_id = fs
        .trash(
            &path,
            RemoveOptions {
                recursive: true,
                ignore_if_not_exists: false,
            },
        )
        .await
        .unwrap();
    assert!(!fs.path_exists(&path));
    fs.restore(trash_id).await.unwrap();
    assert_eq!(
        fs.load(Path::new("/root/dir/nested/file.txt"))
            .await
            .unwrap(),
        "body"
    );
});

extra_fs_test!(extra_fs_trash_missing_errors, |fs| {
    fs.create_dir(Path::new("/root")).await.unwrap();
    assert!(
        fs.trash(Path::new("/root/missing"), Default::default())
            .await
            .is_err()
    );
});

extra_fs_test!(extra_fs_original_path_unknown_trash_id_none, |fs| {
    assert_eq!(
        fs.original_path_for_trash_id(TrashId::from_proto(999_999)),
        None
    );
});

extra_fs_test!(extra_fs_restore_unknown_trash_id_already_restored, |fs| {
    assert!(matches!(
        fs.restore(TrashId::from_proto(424242)).await,
        Err(TrashRestoreError::AlreadyRestored)
    ));
});

extra_fs_test!(extra_fs_pause_events_buffers_and_clear, |fs| {
    fs.create_dir(Path::new("/root")).await.unwrap();
    fs.pause_events();
    fs.create_file(Path::new("/root/one"), Default::default())
        .await
        .unwrap();
    fs.create_file(Path::new("/root/two"), Default::default())
        .await
        .unwrap();
    assert_eq!(fs.buffered_event_count(), 2);
    fs.clear_buffered_events();
    assert_eq!(fs.buffered_event_count(), 0);
});

extra_fs_test!(extra_fs_unpause_events_flushes_buffer, |fs| {
    fs.create_dir(Path::new("/root")).await.unwrap();
    fs.pause_events();
    fs.create_file(Path::new("/root/one"), Default::default())
        .await
        .unwrap();
    assert_eq!(fs.buffered_event_count(), 1);
    fs.unpause_events_and_flush();
    assert_eq!(fs.buffered_event_count(), 0);
});

#[gpui::test]
async fn extra_fs_watch_reports_created_file(executor: BackgroundExecutor) {
    let fs = FakeFs::new(executor.clone());
    fs.create_dir(Path::new("/root")).await.unwrap();
    let (mut events, watcher) = fs.watch(Path::new("/root"), Duration::ZERO).await;
    fs.insert_file(Path::new("/root/file.txt"), b"body".to_vec())
        .await;
    let batch = events.next().await.unwrap();
    assert!(batch.iter().any(|event| {
        event.path.as_path() == Path::new("/root/file.txt")
            && event.kind == Some(PathEventKind::Created)
    }));
    drop(events);
    drop(watcher);
}

#[gpui::test]
async fn extra_fs_watch_reports_changed_file(executor: BackgroundExecutor) {
    let fs = FakeFs::new(executor.clone());
    fs.create_dir(Path::new("/root")).await.unwrap();
    fs.insert_file(Path::new("/root/file.txt"), b"old".to_vec())
        .await;
    let (mut events, watcher) = fs.watch(Path::new("/root"), Duration::ZERO).await;
    fs.write(Path::new("/root/file.txt"), b"new").await.unwrap();
    let batch = events.next().await.unwrap();
    assert!(batch.iter().any(|event| {
        event.path.as_path() == Path::new("/root/file.txt")
            && event.kind == Some(PathEventKind::Changed)
    }));
    drop(events);
    drop(watcher);
}

#[gpui::test]
async fn extra_fs_watch_reports_removed_file(executor: BackgroundExecutor) {
    let fs = FakeFs::new(executor.clone());
    fs.create_dir(Path::new("/root")).await.unwrap();
    fs.insert_file(Path::new("/root/file.txt"), b"body".to_vec())
        .await;
    let (mut events, watcher) = fs.watch(Path::new("/root"), Duration::ZERO).await;
    fs.remove_file(Path::new("/root/file.txt"), Default::default())
        .await
        .unwrap();
    let batch = events.next().await.unwrap();
    assert!(batch.iter().any(|event| {
        event.path.as_path() == Path::new("/root/file.txt")
            && event.kind == Some(PathEventKind::Removed)
    }));
    drop(events);
    drop(watcher);
}

#[gpui::test]
async fn extra_fs_watch_reports_rescan_on_overflow(executor: BackgroundExecutor) {
    let fs = FakeFs::new(executor.clone());
    fs.create_dir(Path::new("/root")).await.unwrap();
    let (mut events, watcher) = fs.watch(Path::new("/root"), Duration::ZERO).await;
    fs.simulate_watcher_overflow("/root");
    let batch = events.next().await.unwrap();
    assert!(batch.iter().any(|event| {
        event.path.as_path() == Path::new("/root") && event.kind == Some(PathEventKind::Rescan)
    }));
    drop(events);
    drop(watcher);
}

#[gpui::test]
async fn extra_fs_watch_tracks_registered_paths(executor: BackgroundExecutor) {
    let fs = FakeFs::new(executor.clone());
    fs.create_dir(Path::new("/root/project")).await.unwrap();
    let (events, watcher) = fs.watch(Path::new("/root/project"), Duration::ZERO).await;
    assert!(fs.watch_calls().contains(&PathBuf::from("/root/project")));
    assert!(
        fs.registered_watch_paths()
            .contains(&PathBuf::from("/root/project"))
    );
    assert!(fs.watched_paths().contains(&PathBuf::from("/root/project")));
    drop(events);
    drop(watcher);
    assert!(fs.watched_paths().is_empty());
}

#[gpui::test]
async fn extra_fs_watch_pause_suppresses_buffered_delivery(executor: BackgroundExecutor) {
    let fs = FakeFs::new(executor.clone());
    fs.create_dir(Path::new("/root")).await.unwrap();
    let (mut events, watcher) = fs.watch(Path::new("/root"), Duration::ZERO).await;
    fs.pause_events();
    fs.insert_file(Path::new("/root/file.txt"), b"body".to_vec())
        .await;
    assert_eq!(fs.buffered_event_count(), 1);
    fs.unpause_events_and_flush();
    let batch = events.next().await.unwrap();
    assert!(
        batch
            .iter()
            .any(|event| event.path.as_path() == Path::new("/root/file.txt"))
    );
    drop(events);
    drop(watcher);
}

#[gpui::test]
async fn extra_fs_remove_dir_error_blocks_only_configured_path(executor: BackgroundExecutor) {
    let fs = FakeFs::new(executor.clone());
    fs.create_dir(Path::new("/root/one")).await.unwrap();
    fs.create_dir(Path::new("/root/two")).await.unwrap();
    fs.set_remove_dir_error(Path::new("/root/one"), "blocked".to_string());
    assert!(
        fs.remove_dir(Path::new("/root/one"), Default::default())
            .await
            .is_err()
    );
    fs.remove_dir(Path::new("/root/two"), Default::default())
        .await
        .unwrap();
    assert!(!fs.path_exists(Path::new("/root/two")));
    assert!(fs.path_exists(Path::new("/root/one")));
}

#[gpui::test]
async fn extra_fs_real_write_load_and_metadata(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let dir = TempDir::new().unwrap();
    let fs = RealFs::new(None, cx.executor());
    let path = dir.path().join("file.txt");
    fs.create_dir(dir.path()).await.unwrap();
    fs.write(&path, b"real body").await.unwrap();
    assert_eq!(fs.load(&path).await.unwrap(), "real body");
    let metadata = fs.metadata(&path).await.unwrap().unwrap();
    assert!(!metadata.is_dir);
    assert_eq!(metadata.len, 9);
    assert!(fs.is_file(&path).await);
    assert!(!fs.is_dir(&path).await);
}

#[gpui::test]
async fn extra_fs_real_atomic_write_and_load_bytes(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let dir = TempDir::new().unwrap();
    let fs = RealFs::new(None, cx.executor());
    let path = dir.path().join("atomic.txt");
    fs.atomic_write(path.clone(), "atomic body".into())
        .await
        .unwrap();
    assert_eq!(fs.load_bytes(&path).await.unwrap(), b"atomic body");
}

#[gpui::test]
async fn extra_fs_real_metadata_missing_returns_none(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let dir = TempDir::new().unwrap();
    let fs = RealFs::new(None, cx.executor());
    let path = dir.path().join("missing");
    assert!(fs.metadata(&path).await.unwrap().is_none());
    assert!(!fs.path_exists(&path));
}

#[gpui::test]
async fn extra_fs_real_canonicalize_missing_errors(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let dir = TempDir::new().unwrap();
    let fs = RealFs::new(None, cx.executor());
    assert!(fs.canonicalize(&dir.path().join("missing")).await.is_err());
}

#[gpui::test]
async fn extra_fs_real_copy_rename_and_remove(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let dir = TempDir::new().unwrap();
    let fs = RealFs::new(None, cx.executor());
    let source = dir.path().join("source.txt");
    let copy = dir.path().join("copy.txt");
    let renamed = dir.path().join("renamed.txt");
    fs.write(&source, b"body").await.unwrap();
    fs.copy_file(&source, &copy, Default::default())
        .await
        .unwrap();
    assert_eq!(fs.load(&copy).await.unwrap(), "body");
    fs.rename(&copy, &renamed, Default::default())
        .await
        .unwrap();
    assert!(!fs.path_exists(&copy));
    assert_eq!(fs.load(&renamed).await.unwrap(), "body");
    fs.remove_file(&renamed, Default::default()).await.unwrap();
    assert!(!fs.path_exists(&renamed));
}

#[gpui::test]
async fn extra_fs_real_read_dir_lists_children(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let dir = TempDir::new().unwrap();
    let fs = RealFs::new(None, cx.executor());
    fs.write(&dir.path().join("a.txt"), b"a").await.unwrap();
    fs.write(&dir.path().join("b.txt"), b"b").await.unwrap();
    let mut stream = fs.read_dir(dir.path()).await.unwrap();
    let mut names = Vec::new();
    while let Some(path) = stream.next().await {
        names.push(
            path.unwrap()
                .file_name()
                .unwrap()
                .to_string_lossy()
                .into_owned(),
        );
    }
    names.sort();
    assert_eq!(names, vec!["a.txt", "b.txt"]);
}

#[gpui::test]
async fn extra_fs_real_remove_dir_requires_recursive(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let dir = TempDir::new().unwrap();
    let fs = RealFs::new(None, cx.executor());
    let nested = dir.path().join("nested");
    fs.create_dir(&nested).await.unwrap();
    fs.write(&nested.join("file.txt"), b"body").await.unwrap();
    assert!(fs.remove_dir(&nested, Default::default()).await.is_err());
    fs.remove_dir(
        &nested,
        RemoveOptions {
            recursive: true,
            ignore_if_not_exists: false,
        },
    )
    .await
    .unwrap();
    assert!(!fs.path_exists(&nested));
}

#[gpui::test]
async fn extra_fs_real_symlink_canonicalize_and_read_link(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let dir = TempDir::new().unwrap();
    let fs = RealFs::new(None, cx.executor());
    let target = dir.path().join("target.txt");
    let link = dir.path().join("link.txt");
    fs.write(&target, b"body").await.unwrap();
    fs.create_symlink(&link, target.clone()).await.unwrap();
    assert_eq!(fs.read_link(&link).await.unwrap(), target);
    assert_eq!(fs.load(&link).await.unwrap(), "body");
    assert_eq!(
        fs.canonicalize(&link).await.unwrap(),
        fs.canonicalize(&target).await.unwrap()
    );
}

#[gpui::test]
async fn restore_can_be_retried_after_collision(cx: &mut TestAppContext) {
    let fs = FakeFs::new(cx.background_executor.clone());
    let path = path!("/root/a.txt");
    let remove_options = RemoveOptions::default();
    fs.insert_tree(path!("/root"), json!({ "a.txt": "original"}))
        .await;

    // We'll first trash the `a.txt` file so we can hold onto its `TrashId`,
    // allowing us to later attempt restoring it again, ensuring that it didn't
    // get removed from the trash state, even if restoring failed.
    let trash_id = fs.trash(path.as_ref(), remove_options).await.unwrap();

    fs.insert_file(path, "conflicting".into()).await;
    let err = fs.restore(trash_id).await.unwrap_err();
    assert!(matches!(err, TrashRestoreError::Collision { .. }));

    fs.remove_file(path.as_ref(), remove_options).await.unwrap();
    let restored_path = fs.restore(trash_id).await.unwrap();
    assert_eq!(fs.load(restored_path.as_path()).await.unwrap(), "original");

    assert!(matches!(
        fs.restore(trash_id).await.unwrap_err(),
        TrashRestoreError::AlreadyRestored
    ));
}

#[gpui::test]
#[cfg(unix)]
async fn test_realfs_copy_recursive_keeps_symlinks_inside_a_directory(
    executor: BackgroundExecutor,
) {
    executor.allow_parking();
    let temp_dir = TempDir::new().unwrap();
    let source = temp_dir.path().join("source");
    let target = temp_dir.path().join("target");
    std::fs::create_dir_all(source.join("assets")).unwrap();
    std::fs::write(source.join("assets/logo.svg"), "logo").unwrap();
    std::os::unix::fs::symlink("assets", source.join("static")).unwrap();
    std::os::unix::fs::symlink("missing", source.join("dangling")).unwrap();
    let fs = RealFs::new(None, executor);

    copy_recursive(fs.as_ref(), &source, &target, Default::default())
        .await
        .unwrap();

    assert_eq!(
        std::fs::read_link(target.join("static")).ok(),
        Some(PathBuf::from("assets"))
    );
    assert_eq!(
        std::fs::read_link(target.join("dangling")).ok(),
        Some(PathBuf::from("missing"))
    );
}

#[gpui::test]
#[cfg(unix)]
async fn test_realfs_atomic_write_keeps_permissions(executor: BackgroundExecutor) {
    use std::os::unix::fs::PermissionsExt as _;

    executor.allow_parking();
    let temp_dir = TempDir::new().unwrap();
    let path = temp_dir.path().join("settings.json");
    std::fs::write(&path, "{}").unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
    let fs = RealFs::new(None, executor);

    fs.atomic_write(path.clone(), "{ }".into()).await.unwrap();

    let mode = std::fs::metadata(&path).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o644);
}
