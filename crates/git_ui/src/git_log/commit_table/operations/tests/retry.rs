use std::time::{Duration, Instant};

use super::*;

#[gpui::test]
async fn batch_continues_after_a_failed_conflict_commit_is_retried(cx: &mut gpui::TestAppContext) {
    use gpui::Focusable as _;
    let (fs, workspace, _, task, mut cx) =
        batch_fixture(cx, ApplyOperation::CherryPick, false, true).await;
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
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
        if cx.debug_bounds("commit-modal-error-banner").is_some() {
            break;
        }
        assert!(Instant::now() < deadline, "the hook failure is shown");
        cx.executor().timer(Duration::from_millis(10)).await;
    }
    fs.set_simulated_git_failure_for_repo(
        std::path::Path::new("/project/.git"),
        fs::FakeGitOperation::Commit,
        None,
    );
    modal.update_in(&mut cx, |modal, window, cx| {
        modal.focus_handle(cx).focus(window, cx);
        window.dispatch_action(Box::new(git::Commit), cx);
    });
    task.await;
    assert_eq!(
        applied(&fs, ApplyOperation::CherryPick),
        vec![description(2, "").sha, description(3, "").sha]
    );
    fs.with_git_state(std::path::Path::new("/project/.git"), false, |state| {
        assert_eq!(
            state.sequencer_requests,
            vec![
                (
                    fs::FakeGitOperation::CherryPick,
                    vec![description(1, "").sha]
                ),
                (fs::FakeGitOperation::Commit, Vec::new()),
                (fs::FakeGitOperation::Commit, Vec::new()),
                (
                    fs::FakeGitOperation::CherryPick,
                    vec![description(2, "").sha]
                ),
                (
                    fs::FakeGitOperation::CherryPick,
                    vec![description(3, "").sha]
                ),
            ]
        );
        assert!(!state.refs.contains_key("CHERRY_PICK_HEAD"));
    })
    .expect("verify the retry completed the batch");
}
