//! A bare repository inside the project has no working directory, so it is
//! not registered as a repository to work in. A linked worktree of a bare
//! repository still is.

use std::path::Path;

use fs::{FakeFs, Fs as _, PathEventKind};
use gpui::BorrowAppContext as _;
use gpui::TestAppContext;
use serde_json::json;
use settings::{SettingsStore, SplicingVec, WorktreeId};
use util::path;
use worktree::{Worktree, WorktreeModelHandle as _};

use super::init_test;

#[gpui::test]
async fn test_bare_repository_inside_project_is_not_a_repository(cx: &mut TestAppContext) {
    init_test(cx);
    let fs = FakeFs::new(cx.background_executor.clone());
    fs.insert_tree(
        path!("/project"),
        json!({
            ".git": {
                "HEAD": "ref: refs/heads/main\n",
                "config": "[core]\n\trepositoryformatversion = 0\n\tbare = false\n",
            },
            "src": { "main.rs": "fn main() {}\n" },
            ".qa": {
                "remote.git": {
                    "HEAD": "ref: refs/heads/main\n",
                    "config": "[core]\n\trepositoryformatversion = 0\n\tbare = true\n",
                    "objects": {},
                    "refs": {},
                },
            },
        }),
    )
    .await;

    let tree = Worktree::local(
        path!("/project").as_ref(),
        true,
        fs.clone(),
        Default::default(),
        true,
        WorktreeId::from_proto(0),
        &mut cx.to_async(),
    )
    .await
    .unwrap();
    tree.update(cx, |tree, _| tree.as_local().unwrap().scan_complete())
        .await;
    cx.run_until_parked();

    tree.read_with(cx, |tree, _| {
        let local = tree.as_local().unwrap();
        let mut repositories = local.repositories();
        repositories.sort();
        // Only the project repository itself is registered; the bare
        // repository inside it has no working directory to work in.
        assert_eq!(repositories.len(), 1, "repositories: {repositories:?}");
        assert_eq!(
            repositories.first().map(|path| path.as_ref()),
            Some(Path::new(path!("/project"))),
        );
        assert_eq!(
            local.root_repo_common_dir().map(|path| path.as_ref()),
            Some(Path::new(path!("/project/.git"))),
        );
    });

    // A bare repository created after the project was opened is not
    // registered either.
    fs.create_dir(path!("/project/.qa/late.git").as_ref())
        .await
        .unwrap();
    fs.write(
        path!("/project/.qa/late.git/config").as_ref(),
        b"[core]\n\tbare = true\n",
    )
    .await
    .unwrap();
    fs.write(
        path!("/project/.qa/late.git/HEAD").as_ref(),
        b"ref: refs/heads/main\n",
    )
    .await
    .unwrap();
    fs.emit_fs_event(
        path!("/project/.qa/late.git/HEAD"),
        Some(PathEventKind::Changed),
    );
    tree.flush_fs_events(cx).await;
    cx.run_until_parked();

    tree.read_with(cx, |tree, _| {
        assert_eq!(tree.as_local().unwrap().repositories().len(), 1);
    });
}

#[gpui::test]
async fn test_opening_a_bare_repository_yields_no_repository(cx: &mut TestAppContext) {
    init_test(cx);
    let fs = FakeFs::new(cx.background_executor.clone());
    fs.insert_tree(
        path!("/remote.git"),
        json!({
            "HEAD": "ref: refs/heads/main\n",
            "config": "[core]\n\tbare = true\n",
            "objects": {},
            "refs": {},
        }),
    )
    .await;

    let tree = Worktree::local(
        path!("/remote.git").as_ref(),
        true,
        fs.clone(),
        Default::default(),
        true,
        WorktreeId::from_proto(0),
        &mut cx.to_async(),
    )
    .await
    .unwrap();
    tree.update(cx, |tree, _| tree.as_local().unwrap().scan_complete())
        .await;
    cx.run_until_parked();

    tree.read_with(cx, |tree, _| {
        let local = tree.as_local().unwrap();
        assert!(
            local.repositories().is_empty(),
            "repositories: {:?}",
            local.repositories()
        );
        // The folder itself is not inside a working repository, so it
        // does not become the root repository.
        assert_eq!(local.root_repo_common_dir(), None);
    });
}

#[gpui::test]
async fn test_worktree_of_bare_repository_keeps_its_repository(cx: &mut TestAppContext) {
    init_test(cx);
    let fs = FakeFs::new(cx.background_executor.clone());
    fs.insert_tree(
        path!("/project"),
        json!({
            ".bare": {
                "HEAD": "ref: refs/heads/main\n",
                "config": "[core]\n\tbare = true\n",
                "worktrees": {
                    "main": {
                        "HEAD": "ref: refs/heads/main\n",
                        "commondir": "../..\n",
                    },
                },
            },
            "main": {
                ".git": "gitdir: /project/.bare/worktrees/main",
                "file.txt": "content",
            },
        }),
    )
    .await;

    let tree = Worktree::local(
        path!("/project").as_ref(),
        true,
        fs.clone(),
        Default::default(),
        true,
        WorktreeId::from_proto(0),
        &mut cx.to_async(),
    )
    .await
    .unwrap();
    tree.update(cx, |tree, _| tree.as_local().unwrap().scan_complete())
        .await;
    cx.run_until_parked();

    tree.read_with(cx, |tree, _| {
        let local = tree.as_local().unwrap();
        let mut repositories = local.repositories();
        repositories.sort();
        assert_eq!(repositories.len(), 1, "repositories: {repositories:?}");
        assert_eq!(
            repositories.first().map(|path| path.as_ref()),
            Some(Path::new(path!("/project/main"))),
        );
    });
}

#[gpui::test]
async fn test_bare_config_spellings_and_symlinked_bare_are_not_repositories(
    cx: &mut TestAppContext,
) {
    init_test(cx);
    let fs = FakeFs::new(cx.background_executor.clone());
    fs.insert_tree(
        path!("/store"),
        json!({
            "bare.git": {
                "HEAD": "ref: refs/heads/main\n",
                "config": "[core]\n\tbare = true # a local remote\n",
                "objects": {},
                "refs": {},
            },
        }),
    )
    .await;
    fs.insert_tree(
        path!("/project"),
        json!({
            ".git": {
                "HEAD": "ref: refs/heads/main\n",
                "config": "[core]\n\tbare = false\n",
            },
            "src": { "main.rs": "fn main() {}\n" },
            "commented.git": {
                "HEAD": "ref: refs/heads/main\n",
                "config": "[core]\n\tbare = true ; remote\n",
                "objects": {},
                "refs": {},
            },
            "section-commented.git": {
                "HEAD": "ref: refs/heads/main\n",
                "config": "[core] ; remote\n\tbare = true\n",
                "objects": {},
                "refs": {},
            },
            "valueless.git": {
                "HEAD": "ref: refs/heads/main\n",
                "config": "[core]\n\tbare\n",
                "objects": {},
                "refs": {},
            },
            "repos": {
                "overridden.git": {
                    "HEAD": "ref: refs/heads/main\n",
                    "config": "[core]\n\tbare = true\n\tbare = false\n",
                    "objects": {},
                    "refs": {},
                },
            },
        }),
    )
    .await;
    fs.create_symlink(
        path!("/project/linked.git").as_ref(),
        path!("/store/bare.git").into(),
    )
    .await
    .unwrap();

    let tree = Worktree::local(
        path!("/project").as_ref(),
        true,
        fs.clone(),
        Default::default(),
        true,
        WorktreeId::from_proto(0),
        &mut cx.to_async(),
    )
    .await
    .unwrap();
    tree.update(cx, |tree, _| tree.as_local().unwrap().scan_complete())
        .await;
    cx.run_until_parked();

    tree.read_with(cx, |tree, _| {
        let local = tree.as_local().unwrap();
        let mut repositories = local.repositories();
        repositories.sort();
        assert_eq!(
            repositories
                .iter()
                .map(|path| path.as_ref())
                .collect::<Vec<_>>(),
            [Path::new(path!("/project"))],
            "repositories: {repositories:?}"
        );
    });

    // A bare root is discovered through a change inside it, as when
    // searching or opening a file there. The commented and valueless bare
    // configs and the symlink to a bare repository register nothing; the
    // overridden one is not bare (the last value wins, as in git), so it
    // stays a repository.
    for dir in [
        "commented.git",
        "section-commented.git",
        "valueless.git",
        "repos/overridden.git",
        "linked.git",
    ] {
        fs.emit_fs_event(
            Path::new(path!("/project")).join(dir).join("HEAD"),
            Some(PathEventKind::Changed),
        );
    }
    tree.flush_fs_events(cx).await;
    cx.run_until_parked();

    tree.read_with(cx, |tree, _| {
        let local = tree.as_local().unwrap();
        let mut repositories = local.repositories();
        repositories.sort();
        assert_eq!(
            repositories
                .iter()
                .map(|path| path.as_ref())
                .collect::<Vec<_>>(),
            [
                Path::new(path!("/project")),
                Path::new(path!("/project/repos")),
            ],
            "repositories: {repositories:?}"
        );
    });
}

#[gpui::test]
async fn test_dot_git_symlink_to_bare_is_not_a_repository_but_to_working_copy_is(
    cx: &mut TestAppContext,
) {
    init_test(cx);
    let fs = FakeFs::new(cx.background_executor.clone());
    fs.insert_tree(
        path!("/store"),
        json!({
            "bare.git": {
                "HEAD": "ref: refs/heads/main\n",
                "config": "[core]\n\tbare = true\n",
                "objects": {},
                "refs": {},
            },
            "working.git": {
                "HEAD": "ref: refs/heads/main\n",
                "config": "[core]\n\tbare = false\n",
            },
        }),
    )
    .await;
    fs.insert_tree(
        path!("/bare-project"),
        json!({ "src": { "main.rs": "fn main() {}\n" } }),
    )
    .await;
    fs.create_symlink(
        path!("/bare-project/.git").as_ref(),
        path!("/store/bare.git").into(),
    )
    .await
    .unwrap();
    fs.insert_tree(
        path!("/working-project"),
        json!({ "src": { "main.rs": "fn main() {}\n" } }),
    )
    .await;
    fs.create_symlink(
        path!("/working-project/.git").as_ref(),
        path!("/store/working.git").into(),
    )
    .await
    .unwrap();

    for (root, expected) in [
        (path!("/bare-project"), false),
        (path!("/working-project"), true),
    ] {
        let tree = Worktree::local(
            root.as_ref(),
            true,
            fs.clone(),
            Default::default(),
            true,
            WorktreeId::from_proto(0),
            &mut cx.to_async(),
        )
        .await
        .unwrap();
        tree.update(cx, |tree, _| tree.as_local().unwrap().scan_complete())
            .await;
        cx.run_until_parked();

        tree.read_with(cx, |tree, _| {
            let local = tree.as_local().unwrap();
            assert_eq!(
                local.repositories().is_empty(),
                !expected,
                "repositories for {root}: {:?}",
                local.repositories()
            );
            if expected {
                assert_eq!(
                    local.root_repo_common_dir().map(|path| path.as_ref()),
                    Some(Path::new(root).join(".git").as_path()),
                );
            }
        });
    }
}

/// The default settings exclude `node_modules`, which would hide the directory from the
/// gitignore and scan tests that deliberately put their fixtures inside it.
pub(super) fn stop_excluding_node_modules(cx: &mut TestAppContext) {
    cx.update(|cx| {
        cx.update_global::<SettingsStore, _>(|store, cx| {
            store.update_user_settings(cx, |settings| {
                settings.project.worktree.excluded_directories =
                    Some(SplicingVec::from(Vec::new()));
            });
        });
    });
}
