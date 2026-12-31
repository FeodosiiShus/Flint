use std::{
    ops::ControlFlow,
    path::{Path, PathBuf},
};

use git::repository::repo_path;
use image::ExtendedColorType;
use util::{paths::PathStyle, rel_path::rel_path};

use crate::{
    debugger::memory::{MemoryCell, MemoryIterator, PageAddress, PageContents},
    git_store::{
        first_line_ending, is_submodule_git_dir,
        job_debug_queue::{CompletedJobStatus, GitJobDebugQueue},
        linked_worktree_short_name,
        pending_op::{GitStatus, JobStatus, PendingOp, PendingOpId, PendingOps},
        repo_identity_path, repo_identity_path_if_local, worktrees_directory_for_repo,
    },
    image_store::{ImageColorInfo, ImageItem},
    manifest_tree::path_trie::{LabelPresence, RootPathTrie, TriePath},
    yarn::resolve_virtual,
};

#[test]
fn the_worktree_directory_setting_is_resolved_against_the_repository() {
    for (repository, setting, expected) in [
        (
            "/home/me/proj",
            "../worktrees///",
            "/home/me/worktrees/proj",
        ),
        ("/home/me/proj/", "../worktrees", "/home/me/worktrees/proj"),
        ("/home/me/proj", "./a//b", "/home/me/proj/a/b"),
        ("/home/me/proj", ".git/../wt", "/home/me/proj/wt"),
        (
            "/home/me/proj",
            "../proj/worktrees",
            "/home/me/proj/worktrees",
        ),
        ("/home/me/proj", "nested/..", "/home/me/proj"),
        ("/home/me/proj", "a/../../b", "/home/me/b/proj"),
        ("/home/me/proj", "~/worktrees", "/home/me/proj/~/worktrees"),
        ("/proj", "../worktrees", "/worktrees/proj"),
    ] {
        let directory =
            worktrees_directory_for_repo(Path::new(repository), setting, PathStyle::Unix).unwrap();
        assert_eq!(directory, PathBuf::from(expected), "{setting}");
    }
    for (setting, error) in [
        ("\\abs", "relative path"),
        ("///", "relative path"),
        ("../..", "outside"),
        ("../../etc", "outside"),
    ] {
        let result =
            worktrees_directory_for_repo(Path::new("/home/me/proj"), setting, PathStyle::Unix);
        let message = result.unwrap_err().to_string();
        assert!(message.contains(error), "{setting}: {message}");
    }
}

#[test]
fn a_repository_is_identified_by_the_folder_around_its_hidden_git_directory() {
    for (style, path, expected) in [
        (PathStyle::Unix, "/work/repo/.git/", "/work/repo"),
        (PathStyle::Unix, "/work/repo/.bare", "/work/repo"),
        (PathStyle::Unix, "/work/repo/.jj", "/work/repo"),
        (PathStyle::Unix, "/work/repo/zed.git", "/work/repo/zed.git"),
        (PathStyle::Unix, "/work/repo", "/work/repo"),
        (PathStyle::Unix, "/.git", "/"),
        (
            PathStyle::Unix,
            "/work/.git/worktrees/feature",
            "/work/.git/worktrees/feature",
        ),
        (PathStyle::Windows, "C:\\work\\repo\\.git", "C:\\work\\repo"),
        (PathStyle::Windows, "C:\\.git", "C:\\"),
        (
            PathStyle::Windows,
            "\\\\server\\share\\repo\\.git",
            "\\\\server\\share\\repo",
        ),
    ] {
        assert_eq!(
            repo_identity_path(Path::new(path), style),
            Path::new(expected),
            "{path}"
        );
    }
    let foreign = match PathStyle::local() {
        PathStyle::Unix => PathStyle::Windows,
        PathStyle::Windows => PathStyle::Unix,
    };
    assert_eq!(
        repo_identity_path_if_local(Path::new("/w/repo/.git"), foreign),
        None,
        "a path of another system can't be resolved here"
    );
}

#[test]
fn only_a_modules_folder_inside_a_git_directory_holds_submodules() {
    for (path, expected) in [
        ("/.git/modules/x", true),
        ("/x/.git/modules", true),
        ("/Foo/.git/moduleslike/Bar", false),
        ("/Foo/.git/modules2/Bar", false),
        ("/Foo/.git2/modules/Bar", false),
        ("/Foo/.git/worktrees/modules/x", false),
        ("modules", false),
        ("", false),
    ] {
        assert_eq!(is_submodule_git_dir(Path::new(path)), expected, "{path}");
    }
}

#[test]
fn a_linked_worktree_with_the_same_folder_name_is_named_after_its_parent() {
    for (main, linked, expected) in [
        ("/code/old/proj", "/code/feature/sub/proj", Some("sub")),
        ("/code/old/proj", "/code/new/proj/", Some("new")),
        ("/", "/code/feature", None),
        ("/code/proj", "/", None),
    ] {
        let name = linked_worktree_short_name(Path::new(main), Path::new(linked));
        assert_eq!(name.as_deref(), expected, "{main} and {linked}");
    }
}

#[test]
fn a_file_counts_as_staged_by_its_latest_operation() {
    let mut ops = PendingOps::new(&repo_path("src/file.rs"));
    for (git_status, job_status, staged, staging, errored) in [
        (GitStatus::Staged, JobStatus::Running, false, true, false),
        (GitStatus::Staged, JobStatus::Finished, true, false, false),
        (GitStatus::Unstaged, JobStatus::Running, false, false, false),
        (GitStatus::Staged, JobStatus::Skipped, false, true, false),
        (GitStatus::Staged, JobStatus::Error, false, true, true),
        (
            GitStatus::Reverted,
            JobStatus::Finished,
            false,
            false,
            false,
        ),
        (
            GitStatus::Unchanged,
            JobStatus::Finished,
            false,
            false,
            false,
        ),
    ] {
        ops.ops.push(PendingOp {
            id: PendingOpId(1),
            git_status,
            job_status,
        });
        assert_eq!(
            (ops.staged(), ops.staging(), ops.last_op_errored()),
            (staged, staging, errored),
            "{git_status:?} {job_status:?}"
        );
    }
}

fn ids(queue: &GitJobDebugQueue) -> Vec<u64> {
    let value = queue.to_debug_value();
    value["entries"]
        .as_array()
        .expect("the log lists its entries")
        .iter()
        .filter_map(|entry| entry["id"].as_u64())
        .collect()
}

#[test]
fn the_git_job_log_follows_each_job_until_it_is_complete() {
    let mut queue = GitJobDebugQueue::new();
    let summary = |queue: &GitJobDebugQueue| queue.to_debug_value()["summary"].clone();
    let counts = |pending: u64, running: u64, finished: u64, skipped: u64| {
        serde_json::json!({
            "pending": pending,
            "running": running,
            "finished": finished,
            "skipped": skipped,
        })
    };
    queue.add(3, "fetch", Some("repository".into()));
    queue.add(1, "pull", None);
    queue.add(2, "push", None);
    assert_eq!(ids(&queue), [3, 1, 2], "jobs are listed in the order added");
    let entry = queue.to_debug_value()["entries"][0].clone();
    assert_eq!(entry["description"], "fetch");
    assert_eq!(entry["key"], "repository");
    assert!(entry.get("run_time").is_none());

    queue.mark_running(3);
    queue.mark_running(3);
    queue.mark_running(99);
    assert_eq!(summary(&queue), counts(2, 1, 0, 0));

    queue.mark_complete(3, CompletedJobStatus::Finished);
    queue.mark_complete(3, CompletedJobStatus::Skipped);
    queue.mark_complete(42, CompletedJobStatus::Finished);
    assert_eq!(summary(&queue), counts(2, 0, 1, 0));
    assert!(
        queue.to_debug_value()["entries"][0]
            .get("run_time")
            .is_some()
    );

    queue.mark_unfinished_complete(CompletedJobStatus::Skipped);
    assert_eq!(summary(&queue), counts(0, 0, 1, 2));
    let rendered: serde_json::Value = serde_json::from_str(&queue.to_debug_string()).unwrap();
    assert_eq!(rendered["summary"], counts(0, 0, 1, 2));
}

#[test]
fn the_git_job_log_keeps_the_last_500_completed_jobs_and_all_pending_ones() {
    let mut queue = GitJobDebugQueue::new();
    queue.add(1000, "waiting", None);
    for id in 1..=505 {
        queue.add(id, "job", None);
        queue.mark_complete(id, CompletedJobStatus::Finished);
    }
    let ids = ids(&queue);
    assert_eq!(ids.len(), 501);
    assert!(!ids.contains(&5) && ids.contains(&6) && ids.contains(&1000));
}

#[test]
fn an_image_reports_its_channels_and_depth() {
    for (color, channels, bits) in [
        (ExtendedColorType::L8, 1, 8),
        (ExtendedColorType::La16, 2, 16),
        (ExtendedColorType::Rgb8, 3, 8),
        (ExtendedColorType::Rgba16, 4, 16),
        (ExtendedColorType::Cmyk8, 4, 8),
    ] {
        let info = ImageColorInfo::from_color_type(color).unwrap();
        assert_eq!(
            (info.channels, info.bits_per_channel, info.bits_per_pixel()),
            (channels, bits, channels * bits),
            "{color:?}"
        );
    }
    assert!(ImageItem::compute_metadata_from_bytes(b"not an image").is_err());
}

#[test]
fn memory_that_no_page_maps_is_shown_as_unreadable() {
    let cells = |range, pages: &[(u64, Option<Vec<u8>>)]| {
        let pages = pages.iter().map(|(address, bytes)| {
            let contents = match bytes {
                Some(bytes) => PageContents::mapped(bytes.clone()),
                None => PageContents::Unmapped,
            };
            (PageAddress(*address), contents)
        });
        MemoryIterator::new(range, pages.collect::<Vec<_>>().into_iter())
            .map(|MemoryCell(byte)| byte)
            .collect::<Vec<_>>()
    };
    assert_eq!(cells(0..=1, &[]), [None, None]);
    assert_eq!(cells(0..=1, &[(0, None)]), [None, None]);
    assert_eq!(cells(0..=0, &[(0, Some(Vec::new()))]), [None]);
    assert_eq!(
        cells(1..=3, &[(0, Some(vec![10, 11, 12]))]),
        [Some(11), Some(12), None]
    );
    assert_eq!(
        cells(3..=6, &[(5, Some(vec![1]))]),
        [None, None, Some(1), None]
    );
    assert_eq!(cells(0..=1, &[(10, Some(vec![9]))]), [None, None]);
    let page = vec![7; 4096];
    assert_eq!(
        cells(4095..=4096, &[(0, Some(page.clone())), (4096, Some(page))]),
        [Some(7), Some(7)]
    );
}

#[test]
fn yarn_virtual_paths_are_resolved_to_the_files_they_stand_for() {
    for (path, expected) in [
        ("/a/__virtual__x/h/0/b", None),
        ("/a/__virtual__/h/-1/file", None),
        ("/a/__virtual__/h/999999999999999999999999/file", None),
        ("/a/b/__virtual__/h/2/d/e", Some("/d/e")),
        ("/a/__virtual__/h/5/file", Some("/file")),
        ("a/b/c/__virtual__/h/2/d", Some("a/d")),
        ("__virtual__/h/0", Some("")),
        ("/a/b/__virtual__/h/1/c/__virtual__/h/0/d", Some("/a/c/d")),
    ] {
        assert_eq!(
            resolve_virtual(Path::new(path)).as_deref(),
            expected.map(Path::new),
            "{path}"
        );
    }
}

#[test]
fn the_project_root_lookup_visits_the_known_ancestors_of_a_path() {
    let path = |path: &str| TriePath::new(rel_path(path));
    let visited = |trie: &RootPathTrie<u32>, query: &str| {
        let mut visited = Vec::new();
        trie.walk(&path(query), &mut |ancestor, _| {
            visited.push(ancestor.as_unix_str().to_string());
            ControlFlow::Continue(())
        });
        visited
    };
    let mut trie = RootPathTrie::default();
    for (label, root) in ["", "a/b", "a/b/c/d", "a/x"].iter().enumerate() {
        trie.insert(&path(root), label as u32, LabelPresence::Present);
    }
    assert_eq!(visited(&trie, "a"), [""]);
    assert_eq!(visited(&trie, "a/b/c/d/e"), ["", "a/b", "a/b/c/d"]);

    let mut first = Vec::new();
    trie.walk(&path("a/b/c/d"), &mut |ancestor, _| {
        first.push(ancestor.as_unix_str().to_string());
        ControlFlow::Break(())
    });
    assert_eq!(first, [""]);

    trie.remove(&path("a/b"));
    trie.remove(&path("z/z"));
    trie.remove(&path(""));
    assert_eq!(visited(&trie, "a/b/c/d"), [""]);
    assert_eq!(visited(&trie, "a/x"), ["", "a/x"]);
}

#[test]
fn repo_path_to_abs_path_handles_a_non_utf8_work_directory() {
    use std::sync::Arc;

    use crate::git_store::{MergeDetails, RepositoryId, RepositorySnapshot};
    use git::{repository::repo_path, stash::GitStash};

    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStringExt;

        let work_directory = PathBuf::from(std::ffi::OsString::from_vec(vec![
            b'/', b'w', 0xFF, b'o', b'r', b'k',
        ]));
        let snapshot = RepositorySnapshot {
            id: RepositoryId(1),
            statuses_by_path: Default::default(),
            work_directory_abs_path: Arc::from(work_directory.as_path()),
            dot_git_abs_path: Arc::from(Path::new("/tmp/.git")),
            repository_dir_abs_path: Arc::from(Path::new("/tmp/.git")),
            common_dir_abs_path: Arc::from(Path::new("/tmp/.git")),
            path_style: PathStyle::Unix,
            branch: None,
            branch_list: Arc::from([]),
            branch_list_error: None,
            head_commit: None,
            scan_id: 0,
            merge: MergeDetails::default(),
            remote_origin_url: None,
            remote_upstream_url: None,
            stash_entries: GitStash::default(),
            linked_worktrees: Arc::from([]),
        };

        let abs_path = snapshot.repo_path_to_abs_path(&repo_path("файл 😀.rs"));
        assert_eq!(abs_path, work_directory.join("файл 😀.rs"));
    }
}

#[test]
fn first_line_ending_handles_crlf_cr_and_unicode() {
    use text::LineEnding;

    assert_eq!(
        first_line_ending("привет 😀\r\nnext"),
        Some(LineEnding::Windows)
    );
    assert_eq!(first_line_ending("привет\rnext\n"), Some(LineEnding::Unix));
    assert_eq!(first_line_ending("\n"), Some(LineEnding::Unix));
    assert_eq!(first_line_ending("\r\n"), Some(LineEnding::Windows));
    assert_eq!(first_line_ending("без перевода строки"), None);
}

#[gpui::test]
async fn graph_data_clamps_ranges_to_the_loaded_commits(cx: &mut gpui::TestAppContext) {
    use std::sync::Arc;

    use git::{
        Oid,
        repository::{InitialGraphCommitData, LogOrder, LogSource},
    };

    cx.update(|cx| {
        let store = settings::SettingsStore::test(cx);
        cx.set_global(store);
    });

    for commit_count in [0, 3] {
        let fs = fs::FakeFs::new(cx.executor());
        fs.insert_tree(util::path!("/root"), serde_json::json!({ ".git": {} }))
            .await;
        let commits = (1..=commit_count)
            .map(|byte| {
                Arc::new(InitialGraphCommitData {
                    sha: Oid::from_bytes(&[byte; 20]).expect("a 20 byte object id"),
                    parents: Default::default(),
                    ref_names: Vec::new(),
                    committer_timestamp: 0,
                    dotted_parents: Default::default(),
                })
            })
            .collect::<Vec<_>>();
        fs.set_graph_commits(Path::new(util::path!("/root/.git")), commits);
        let project = crate::Project::test(fs.clone(), [Path::new(util::path!("/root"))], cx).await;
        cx.run_until_parked();
        let repository = project.read_with(cx, |project, cx| {
            project
                .repositories(cx)
                .values()
                .next()
                .cloned()
                .expect("a repository")
        });
        let loaded = |range: std::ops::Range<usize>, cx: &mut gpui::TestAppContext| {
            repository.update(cx, |repository, cx| {
                repository
                    .graph_data(LogSource::All, LogOrder::DateOrder, range, cx)
                    .commits
                    .len()
            })
        };
        loaded(0..usize::MAX, cx);
        cx.run_until_parked();

        let len = usize::from(commit_count);
        for (range, expected) in [
            (0..0, 0),
            (0..len, len),
            (len..len, 0),
            (len..len + 5, 0),
            (len + 5..len + 10, 0),
            (std::ops::Range { start: 10, end: 2 }, 0),
        ] {
            assert_eq!(loaded(range.clone(), cx), expected, "{range:?} of {len}");
        }
    }
}
