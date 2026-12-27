//! macOS reports a change in a Git directory under its real path, which is not the path that the
//! repository was opened with when a link leads there.

use std::{cell::RefCell, path::Path, rc::Rc, sync::Arc};

use fs::{FakeFs, Fs as _};
use gpui::TestAppContext;
use serde_json::json;
use settings::WorktreeId;
use util::path;
use worktree::{Event, Worktree};

use super::init_test;

/// Checks out `topic` in the Git directory at `git_dir` and returns the working directories of
/// the repositories that a worktree opened at `root` reloads.
async fn repositories_reloaded_by_a_checkout(
    fs: Arc<FakeFs>,
    root: &str,
    git_dir: &str,
    cx: &mut TestAppContext,
) -> Vec<Arc<Path>> {
    let tree = Worktree::local(
        Path::new(root),
        true,
        fs.clone(),
        Default::default(),
        true,
        WorktreeId::from_proto(0),
        &mut cx.to_async(),
    )
    .await
    .expect("the worktree opens");
    tree.update(cx, |tree, _| {
        tree.as_local().expect("a local worktree").scan_complete()
    })
    .await;
    cx.run_until_parked();

    let reloaded = Rc::new(RefCell::new(Vec::new()));
    tree.update(cx, {
        let reloaded = reloaded.clone();
        |_, cx| {
            cx.subscribe(&cx.entity(), move |_, _, event, _| {
                if let Event::UpdatedGitRepositories(updates) = event {
                    reloaded.borrow_mut().extend(
                        updates
                            .iter()
                            .filter_map(|update| update.new_work_directory_abs_path.clone()),
                    );
                }
            })
            .detach();
        }
    });

    fs.set_branch_name(Path::new(git_dir), Some("topic"));
    cx.run_until_parked();

    reloaded.take()
}

#[gpui::test]
async fn test_a_checkout_reloads_a_repository_whose_dot_git_is_a_symlink(cx: &mut TestAppContext) {
    init_test(cx);
    let fs = FakeFs::new(cx.background_executor.clone());
    fs.insert_tree(path!("/project"), json!({ "file.txt": "content" }))
        .await;
    fs.insert_tree(
        path!("/store"),
        json!({ "app": { "HEAD": "ref: refs/heads/main", "config": "" } }),
    )
    .await;
    fs.create_symlink(path!("/project/.git").as_ref(), path!("/store/app").into())
        .await
        .expect("the link is made");

    let reloaded =
        repositories_reloaded_by_a_checkout(fs, path!("/project"), path!("/store/app"), cx).await;

    assert_eq!(reloaded, [Arc::from(Path::new(path!("/project")))]);
}

#[gpui::test]
async fn test_a_checkout_reloads_the_main_repository_of_a_linked_project_with_a_worktree_inside(
    cx: &mut TestAppContext,
) {
    init_test(cx);
    let fs = FakeFs::new(cx.background_executor.clone());
    fs.insert_tree(
        path!("/target"),
        json!({
            ".git": { "worktrees": { "nested": {
                "HEAD": "ref: refs/heads/nested",
                "commondir": "../..",
            } } },
            "nested": { ".git": "gitdir: ../.git/worktrees/nested" },
        }),
    )
    .await;
    fs.create_symlink(path!("/link").as_ref(), path!("/target").into())
        .await
        .expect("the link is made");

    let reloaded =
        repositories_reloaded_by_a_checkout(fs, path!("/link"), path!("/target/.git"), cx).await;

    assert!(
        reloaded.contains(&Arc::from(Path::new(path!("/link")))),
        "the main repository should be reloaded, got {reloaded:?}"
    );
}
