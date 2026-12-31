//! Flint's own git commands take edits out of an open file without offering them back.

use super::*;
use std::{cell::Cell, rc::Rc};

const ORIGINAL: &str = "one\ntwo\n";
const EDITED: &str = "mine one\ntwo\n";

/// A repository with `file.txt` open in an editor, "mine " typed at its start and saved.
async fn edited_file(cx: &mut TestAppContext) -> (Scenario, PathBuf, Entity<Editor>) {
    let sandbox = Sandbox::new(cx);
    let repository = new_repository(&sandbox.root, "project");
    commit_file(&repository, "file.txt", ORIGINAL, "add the file");
    let mut scenario = Scenario::open(cx, sandbox, &[&repository]).await;
    let path = repository.join("file.txt");
    let editor = scenario
        .workspace
        .update_in(&mut scenario.cx, |workspace, window, cx| {
            workspace.open_abs_path(path, Default::default(), window, cx)
        })
        .await
        .expect("the file opens")
        .downcast::<Editor>()
        .expect("in an editor");
    scenario.cx.run_until_parked();
    scenario.cx.simulate_input("mine ");
    // The file has the new text a moment before the buffer notes its save.
    let saved = Rc::new(Cell::new(false));
    let _subscription = scenario.cx.update(|_, cx| {
        let buffer = editor.read(cx).buffer().clone();
        let saved = saved.clone();
        cx.subscribe(&buffer, move |_, event, _| {
            if matches!(event, multi_buffer::Event::Saved) {
                saved.set(true);
            }
        })
    });
    scenario
        .cx
        .dispatch_action(workspace::Save { save_intent: None });
    scenario.wait_for("the save", |_| saved.get()).await;
    assert_eq!(read(&repository, "file.txt"), EDITED);
    (scenario, repository, editor)
}

impl Scenario {
    async fn expect_reload_without_an_offer(&mut self, editor: &Entity<Editor>) {
        self.wait_for("the reload", |scenario| {
            editor.read_with(&scenario.cx, |editor, cx| editor.text(cx)) == ORIGINAL
        })
        .await;
        for _ in 0..10 {
            self.cx.run_until_parked();
            let tick = self.cx.executor().timer(TICK);
            tick.await;
        }
        assert_eq!(self.cx.debug_bounds("BALLOON_ACTION_0"), None);
        assert_eq!(self.cx.debug_bounds("disk-banner"), None);
    }
}

/// Commits the edit, and returns a commit on top of it that takes the edit out again.
async fn committed_edit_and_its_revert(scenario: &mut Scenario, repository: &Path) -> String {
    let before = git(repository, &["rev-parse", "HEAD^{tree}"]);
    git(repository, &["commit", "-q", "-a", "-m", "mine"]);
    let revert = git(
        repository,
        &["commit-tree", &before, "-p", "HEAD", "-m", "revert"],
    );
    scenario.cx.run_until_parked();
    revert
}

#[gpui::test]
async fn an_external_write_of_the_old_text_is_offered_back(cx: &mut TestAppContext) {
    let (mut scenario, repository, _editor) = edited_file(cx).await;

    write(&repository, "file.txt", ORIGINAL);

    scenario
        .wait_for("the offer", |scenario| {
            scenario.cx.debug_bounds("disk-restore").is_some()
        })
        .await;
}

#[gpui::test]
async fn discarding_in_flint_offers_nothing(cx: &mut TestAppContext) {
    let (mut scenario, repository, editor) = edited_file(cx).await;

    let restored =
        scenario
            .repository_at(&repository)
            .update(&mut scenario.cx, |repository, cx| {
                let path = git::repository::repo_path("file.txt");
                repository.checkout_files("HEAD", vec![path], cx)
            });
    restored.await.expect("the file is restored");

    scenario.expect_reload_without_an_offer(&editor).await;
}

#[gpui::test]
async fn stashing_in_flint_offers_nothing(cx: &mut TestAppContext) {
    let (mut scenario, repository, editor) = edited_file(cx).await;
    let git_repository = scenario.repository_at(&repository);
    scenario
        .wait_for("the status", |scenario| {
            git_repository.read_with(&scenario.cx, |repository, _| {
                repository.cached_status().next().is_some()
            })
        })
        .await;

    let stashed = git_repository.update(&mut scenario.cx, |repository, cx| {
        repository.stash_all_except_untracked(None, cx)
    });
    stashed.await.expect("the change is stashed");

    scenario.expect_reload_without_an_offer(&editor).await;
}

#[gpui::test]
async fn checking_out_a_branch_in_flint_offers_nothing(cx: &mut TestAppContext) {
    let (mut scenario, repository, editor) = edited_file(cx).await;
    git(&repository, &["branch", "old"]);
    git(&repository, &["commit", "-q", "-a", "-m", "mine"]);
    scenario.cx.run_until_parked();

    let switched = scenario
        .repository_at(&repository)
        .update(&mut scenario.cx, |repository, _| {
            repository.change_branch("old".to_string())
        });
    switched
        .await
        .expect("the switch job runs")
        .expect("the branch is checked out");

    scenario.expect_reload_without_an_offer(&editor).await;
}

#[gpui::test]
async fn merging_in_flint_offers_nothing(cx: &mut TestAppContext) {
    let (mut scenario, repository, editor) = edited_file(cx).await;
    let revert = committed_edit_and_its_revert(&mut scenario, &repository).await;
    git(&repository, &["branch", "remover", &revert]);

    let merged = scenario
        .repository_at(&repository)
        .update(&mut scenario.cx, |repository, _| {
            repository.merge("remover".to_string())
        });
    merged
        .await
        .expect("the merge job runs")
        .expect("the branch is merged");

    scenario.expect_reload_without_an_offer(&editor).await;
}

#[gpui::test]
async fn pulling_in_flint_offers_nothing(cx: &mut TestAppContext) {
    let (mut scenario, repository, editor) = edited_file(cx).await;
    let remote = repository.with_file_name("remote.git");
    std::fs::create_dir_all(&remote).expect("the remote directory is created");
    git(&remote, &["init", "-q", "--bare", "-b", "main"]);
    let remote_path = remote.to_str().expect("a unicode path");
    git(&repository, &["remote", "add", "origin", remote_path]);
    let revert = committed_edit_and_its_revert(&mut scenario, &repository).await;
    git(&repository, &["push", "-q", "-u", "origin", "main"]);
    git(
        &repository,
        &["push", "-q", "origin", &format!("{revert}:refs/heads/main")],
    );

    let pulled = scenario
        .repository_at(&repository)
        .update(&mut scenario.cx, |repository, cx| {
            let askpass = askpass::AskPassDelegate::new(&mut cx.to_async(), |_, _, _| {});
            repository.pull(Some("main".into()), "origin".into(), false, askpass, cx)
        });
    pulled
        .await
        .expect("the pull job runs")
        .expect("the branch is pulled");

    scenario.expect_reload_without_an_offer(&editor).await;
}

#[gpui::test]
async fn checking_out_a_branch_into_the_worktree_offers_nothing(cx: &mut TestAppContext) {
    let (mut scenario, repository, editor) = edited_file(cx).await;
    git(&repository, &["branch", "old"]);
    git(&repository, &["commit", "-q", "-a", "-m", "mine"]);
    scenario.cx.run_until_parked();

    let switched =
        scenario
            .repository_at(&repository)
            .update(&mut scenario.cx, |git_repository, _| {
                git_repository.checkout_branch_in_worktree(
                    "old".to_string(),
                    repository.clone(),
                    false,
                )
            });
    switched
        .await
        .expect("the switch job runs")
        .expect("the branch is checked out");

    scenario.expect_reload_without_an_offer(&editor).await;
}

#[gpui::test]
async fn the_discard_of_a_forced_checkout_offers_nothing(cx: &mut TestAppContext) {
    let (mut scenario, repository, editor) = edited_file(cx).await;

    let discarded =
        scenario
            .repository_at(&repository)
            .update(&mut scenario.cx, |repository, _| {
                let path = git::repository::repo_path("file.txt");
                repository.discard_for_checkout(vec![path])
            });
    discarded
        .await
        .expect("the discard job runs")
        .expect("the change is discarded");

    scenario.expect_reload_without_an_offer(&editor).await;
}

#[gpui::test]
async fn the_strip_shows_how_the_text_differs_from_the_disk(cx: &mut TestAppContext) {
    let (mut scenario, repository, editor) = edited_file(cx).await;
    scenario.cx.simulate_input("unsaved ");
    write(&repository, "file.txt", "agent\n");
    scenario
        .wait_for("the strip", |scenario| {
            scenario.cx.debug_bounds("disk-show-difference").is_some()
        })
        .await;

    let button = scenario
        .cx
        .debug_bounds("disk-show-difference")
        .expect("the button is shown");
    scenario
        .cx
        .simulate_click(button.center(), gpui::Modifiers::none());
    scenario
        .wait_for("the difference", |scenario| {
            scenario
                .workspace
                .read_with(&scenario.cx, |workspace, cx| {
                    let item = workspace.active_item(cx)?;
                    Some(item.tab_content_text(0, cx) == "On disk ↔ file.txt")
                })
                .unwrap_or(false)
        })
        .await;
    assert!(scenario.cx.debug_bounds("disk-keep-mine").is_some());
    assert_eq!(scenario.cx.debug_bounds("disk-show-difference"), None);
    editor.read_with(&scenario.cx, |editor, cx| {
        assert_eq!(editor.text(cx), "mine unsaved one\ntwo\n");
    });
    assert_eq!(read(&repository, "file.txt"), "agent\n");
}
