use super::*;

fn hide_open_commit_modal(
    workspace: &gpui::Entity<workspace::Workspace>,
    cx: &mut gpui::VisualTestContext,
) {
    let open = workspace
        .read_with(cx, |workspace, cx| {
            workspace.active_modal::<CommitModal>(cx)
        })
        .is_some();
    assert!(open, "the commit dialog stays open");
    workspace.update_in(cx, |workspace, window, cx| workspace.hide_modal(window, cx));
    cx.run_until_parked();
}

#[gpui::test]
async fn batch_does_not_continue_when_conflict_commit_fails(cx: &mut gpui::TestAppContext) {
    conflict_commit_failed(cx, ApplyOperation::CherryPick).await;
}

#[gpui::test]
async fn batch_revert_does_not_continue_when_conflict_commit_fails(cx: &mut gpui::TestAppContext) {
    conflict_commit_failed(cx, ApplyOperation::Revert).await;
}

async fn conflict_commit_failed(cx: &mut gpui::TestAppContext, operation: ApplyOperation) {
    use gpui::Focusable as _;
    let (fs, workspace, _, task, mut cx) = batch_fixture(cx, operation, false, true).await;
    fs.set_simulated_git_failure_for_repo(
        std::path::Path::new("/project/.git"),
        fs::FakeGitOperation::Commit,
        Some((GitFailureKind::Other, "pre-commit hook rejected the commit")),
    );
    cx.run_until_parked();
    let modal = workspace
        .read_with(&cx, |workspace, cx| {
            workspace.active_modal::<CommitModal>(cx)
        })
        .expect("conflict commit modal");
    modal.update_in(&mut cx, |modal, window, cx| {
        modal.focus_handle(cx).focus(window, cx);
        window.dispatch_action(Box::new(git::Commit), cx);
    });
    cx.run_until_parked();
    hide_open_commit_modal(&workspace, &mut cx);
    task.await;
    assert!(applied(&fs, operation).is_empty());
    fs.with_git_state(std::path::Path::new("/project/.git"), false, |state| {
        let marker = match operation {
            ApplyOperation::CherryPick => "CHERRY_PICK_HEAD",
            ApplyOperation::Revert => "REVERT_HEAD",
        };
        assert!(state.refs.contains_key(marker));
        assert_ne!(state.index_contents, state.head_contents);
        assert!(state.commit_history.is_empty());
    })
    .expect("failure preserves resolution and does not commit");
    assert_batch_requests(&fs, operation, Some(fs::FakeGitOperation::Commit), false);
}

#[gpui::test]
async fn batch_modal_hook_error_on_empty_resolution_is_not_skipped(cx: &mut gpui::TestAppContext) {
    use gpui::Focusable as _;
    let (fs, workspace, _, task, mut cx) =
        batch_fixture(cx, ApplyOperation::CherryPick, false, true).await;
    cx.run_until_parked();
    let head = fs
        .with_git_state(std::path::Path::new("/project/.git"), false, |state| {
            state.index_contents = state.head_contents.clone();
            state
                .head_contents
                .get(&git::repository::repo_path("file.txt"))
                .cloned()
                .expect("HEAD file")
        })
        .expect("empty resolved index");
    fs.insert_file(std::path::Path::new("/project/file.txt"), head)
        .await;
    fs.set_simulated_git_failure_for_repo(
        std::path::Path::new("/project/.git"),
        fs::FakeGitOperation::Commit,
        Some((GitFailureKind::Other, "hook failed: nothing to commit")),
    );
    let modal = workspace
        .read_with(&cx, |workspace, cx| {
            workspace.active_modal::<CommitModal>(cx)
        })
        .expect("commit modal");
    modal.update_in(&mut cx, |modal, window, cx| {
        modal.focus_handle(cx).focus(window, cx);
        window.dispatch_action(Box::new(git::Commit), cx);
    });
    cx.run_until_parked();
    hide_open_commit_modal(&workspace, &mut cx);
    task.await;
    assert_batch_requests(
        &fs,
        ApplyOperation::CherryPick,
        Some(fs::FakeGitOperation::Commit),
        false,
    );
    fs.with_git_state(std::path::Path::new("/project/.git"), false, |state| {
        assert!(state.refs.contains_key("CHERRY_PICK_HEAD"));
        assert!(state.commit_history.is_empty());
    })
    .expect("hook failure preserves stopped operation");
    cx.read(|cx| {
        let notices = cx.global::<BatchNotices>().0.borrow();
        assert!(
            notices.is_empty(),
            "closing the refused commit stops the batch: {:?}",
            notices
                .iter()
                .map(|notice| &notice.message)
                .collect::<Vec<_>>()
        );
    });
}

#[gpui::test]
async fn batch_waits_for_backend_commit_while_modal_stays_open(cx: &mut gpui::TestAppContext) {
    use gpui::Focusable as _;
    let (fs, workspace, _, task, mut cx) =
        batch_fixture(cx, ApplyOperation::CherryPick, false, true).await;
    let gate = fs::FakeBlobReadGate::default();
    fs.with_git_state(std::path::Path::new("/project/.git"), false, |state| {
        state.commit_gate = Some(gate.clone())
    })
    .expect("gate commit completion");
    cx.run_until_parked();
    let modal = workspace
        .read_with(&cx, |workspace, cx| {
            workspace.active_modal::<CommitModal>(cx)
        })
        .expect("commit modal");
    modal.update_in(&mut cx, |modal, window, cx| {
        modal.focus_handle(cx).focus(window, cx);
        window.dispatch_action(Box::new(git::Commit), cx);
    });
    cx.run_until_parked();
    assert_eq!(gate.waiting(), 1);
    assert!(
        workspace
            .read_with(&cx, |workspace, cx| workspace
                .active_modal::<CommitModal>(cx))
            .is_some(),
        "the dialog stays open while the commit runs"
    );
    assert_batch_requests(
        &fs,
        ApplyOperation::CherryPick,
        Some(fs::FakeGitOperation::Commit),
        false,
    );
    assert!(applied(&fs, ApplyOperation::CherryPick).is_empty());
    gate.open();
    task.await;
    assert_batch_requests(
        &fs,
        ApplyOperation::CherryPick,
        Some(fs::FakeGitOperation::Commit),
        true,
    );
    assert_eq!(
        applied(&fs, ApplyOperation::CherryPick),
        vec![description(2, "").sha, description(3, "").sha]
    );
}

#[gpui::test]
async fn batch_later_conflict_commit_failure_preserves_prior_success_and_stops(
    cx: &mut gpui::TestAppContext,
) {
    use gpui::Focusable as _;
    let (fs, workspace, _, task, mut cx) =
        batch_fixture(cx, ApplyOperation::CherryPick, false, false).await;
    fs.with_git_state(std::path::Path::new("/project/.git"), true, |state| {
        state
            .cherry_pick_conflicts
            .insert(description(2, "").sha, Vec::new());
        state.index_contents.insert(
            git::repository::repo_path("file.txt"),
            b"resolved\n".to_vec(),
        );
        state.head_contents.insert(
            git::repository::repo_path("file.txt"),
            b"original\n".to_vec(),
        );
    })
    .expect("conflict in B after A succeeds");
    cx.run_until_parked();
    assert_eq!(
        applied(&fs, ApplyOperation::CherryPick),
        vec![description(1, "").sha]
    );
    fs.set_simulated_git_failure_for_repo(
        std::path::Path::new("/project/.git"),
        fs::FakeGitOperation::Commit,
        Some((GitFailureKind::Other, "hook rejected B")),
    );
    let modal = workspace
        .read_with(&cx, |workspace, cx| {
            workspace.active_modal::<CommitModal>(cx)
        })
        .expect("B commit modal");
    modal.update_in(&mut cx, |modal, window, cx| {
        modal.focus_handle(cx).focus(window, cx);
        window.dispatch_action(Box::new(git::Commit), cx);
    });
    cx.run_until_parked();
    hide_open_commit_modal(&workspace, &mut cx);
    task.await;
    assert_eq!(
        applied(&fs, ApplyOperation::CherryPick),
        vec![description(1, "").sha]
    );
    fs.with_git_state(std::path::Path::new("/project/.git"), false, |state| {
        assert_eq!(
            state.sequencer_requests,
            vec![
                (
                    fs::FakeGitOperation::CherryPick,
                    vec![description(1, "").sha]
                ),
                (
                    fs::FakeGitOperation::CherryPick,
                    vec![description(2, "").sha]
                ),
                (fs::FakeGitOperation::Commit, Vec::new()),
            ]
        );
        assert_eq!(
            state.refs.get("CHERRY_PICK_HEAD"),
            Some(&description(2, "").sha.to_string())
        );
    })
    .expect("C is not attempted and B remains stopped");
    cx.read(|cx| {
        let notices = cx.global::<BatchNotices>().0.borrow();
        assert_eq!(notices.len(), 1);
        assert_eq!(notices[0].severity, NoticeSeverity::Warning);
        assert!(notices[0].message.contains("Commit cancelled"));
        assert!(notices[0].message.contains("01010101 Change"));
    });
}

pub(super) fn commit_message(
    workspace: &gpui::Entity<workspace::Workspace>,
    cx: &mut gpui::VisualTestContext,
) -> gpui::Entity<language::Buffer> {
    workspace.read_with(cx, |workspace, cx| {
        workspace
            .panel::<GitPanel>(cx)
            .expect("git panel")
            .read(cx)
            .commit_message
            .buffer()
            .clone()
    })
}
