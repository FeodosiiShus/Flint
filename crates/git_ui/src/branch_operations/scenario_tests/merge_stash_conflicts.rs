use super::super::branch_notification::BranchNotification;
use super::*;

const MERGED_WITH_CONFLICTS: &str = "topic Merged with Conflicts";

/// In the merge window for the restored stash: take the upstream text for the
/// conflicted first line and apply the stashed last-line change.
async fn resolve_restore_in_merge_window(fixture: &mut GitFixture, root: &Path) {
    let mut dialog = open_conflicts(fixture).expect("the restore dialog is open");
    let dialog_window: AnyWindowHandle = dialog.window.into();
    dialog.review();
    fixture
        .wait_for("the merge window", |fixture| {
            fixture
                .cx
                .update(|_, cx| cx.windows())
                .into_iter()
                .any(|window| {
                    window != dialog_window && window.downcast::<DialogWindowShell>().is_some()
                })
        })
        .await;
    let merge_window = fixture
        .cx
        .update(|_, cx| cx.windows())
        .into_iter()
        .find(|window| *window != dialog_window && window.downcast::<DialogWindowShell>().is_some())
        .expect("the merge window is open");
    let mut merge_cx = gpui::VisualTestContext::from_window(merge_window, &fixture.cx);
    fixture
        .wait_for("the merge window to settle", |fixture| {
            fixture
                .cx
                .update(|_, cx| cx.windows())
                .contains(&merge_window)
                && read_file(root.join("file.txt")).contains("SEVEN")
        })
        .await;
    let shell_handle: Option<gpui::WindowHandle<DialogWindowShell>> = merge_window.downcast();
    let viewer = shell_handle.and_then(|shell_handle| {
        shell_handle
            .read_with(&merge_cx, |shell, cx| {
                shell
                    .content::<MergeWindow>()
                    .map(|entity| entity.read(cx).viewer().clone())
            })
            .ok()
            .flatten()
    });
    if let Some(viewer) = viewer {
        use gpui::Focusable as _;
        merge_cx.update(|window, cx| {
            let fh = viewer.read(cx).focus_handle(cx);
            window.focus(&fh, cx);
        });
        merge_cx.update(|window, cx| {
            let delivered = window.simulate_next_frame(cx);
            assert!(delivered > 0, "the first frame carries the caret placement");
        });
        merge_cx.run_until_parked();
        merge_cx.dispatch_action(ResolveUsingLeft);
        merge_cx.run_until_parked();
        merge_cx.dispatch_action(ApplyNonConflictingAll);
        merge_cx.run_until_parked();
        merge_cx.dispatch_action(menu::Confirm);
        merge_cx.run_until_parked();
    }
    fixture
        .wait_for("the merge window to close", |fixture| {
            !fixture
                .cx
                .update(|_, cx| cx.windows())
                .contains(&merge_window)
        })
        .await;
}

#[gpui::test]
async fn finishing_a_conflicted_merge_from_its_notice_restores_the_local_changes(
    cx: &mut TestAppContext,
) {
    let Sandbox { directory, root } = sandbox(cx).await;
    commit_content(&root, "notes.txt", "notes\n", "notes").await;
    git(&root, &["switch", "-q", "-c", "topic"]).await;
    commit_content(&root, "file.txt", FIRST_LINE_CHANGED, "theirs").await;
    git(&root, &["switch", "-q", "main"]).await;
    commit_content(&root, "file.txt", FIRST_LINE_OTHER, "ours").await;
    write(&root, "file.txt", LAST_LINE_CHANGED);
    let mut fixture = GitFixture::open(cx, directory).await;

    menu(
        &mut fixture,
        MenuAction::MergeIntoCurrent,
        RefTarget::local("topic"),
    );
    modal::<SmartOperationDialog>(&mut fixture).await;
    fixture.cx.dispatch_action(menu::Confirm);
    fixture
        .wait_for("the conflicts dialog", |fixture| {
            open_conflicts(fixture).is_some()
        })
        .await;
    assert!(root.join(".git/MERGE_HEAD").exists());
    assert_ne!(stashes(&root).await, "");

    close_conflicts(&mut fixture).await;
    fixture
        .wait_for("the merged with conflicts notice", |fixture| {
            fixture.reported(MERGED_WITH_CONFLICTS)
                && fixture.reported("Local changes were not restored")
        })
        .await;
    assert!(root.join(".git/MERGE_HEAD").exists());
    assert_ne!(stashes(&root).await, "");

    let (notification, index) = fixture.workspace.read_with(&fixture.cx, |workspace, cx| {
        workspace
            .notification_views()
            .into_iter()
            .filter_map(|view| view.downcast::<BranchNotification>().ok())
            .find_map(|notification| {
                let notice = notification.read(cx).notice();
                if notice.title.as_deref() != Some(MERGED_WITH_CONFLICTS) {
                    return None;
                }
                let index = notice
                    .actions
                    .iter()
                    .position(|action| action.label.as_ref() == "Resolve…")?;
                Some((notification.clone(), index))
            })
            .expect("the merged with conflicts notice offers Resolve…")
    });
    notification.update_in(&mut fixture.cx, |notification, window, cx| {
        notification.invoke_action(index, window, cx);
    });
    fixture.cx.run_until_parked();
    accept_every_conflict(&mut fixture, Side::Right).await;
    open_conflicts(&mut fixture)
        .expect("the dialog reopened")
        .accept_and_finish();
    fixture
        .wait_for("the merge to be committed", |_fixture| {
            !root.join(".git/MERGE_HEAD").exists()
        })
        .await;
    fixture.cx.run_until_parked();
    git_jobs_finished(&mut fixture).await;

    // Restoring the stash conflicts on the first line, so a second dialog
    // asks for that one: keep both sides there.
    fixture
        .wait_for("the restore conflicts dialog", |fixture| {
            open_conflicts(fixture).is_some()
        })
        .await;
    resolve_restore_in_merge_window(&mut fixture, &root).await;
    accept_every_conflict(&mut fixture, Side::Left).await;
    open_conflicts(&mut fixture)
        .expect("the restore dialog reopened")
        .accept_and_finish();
    fixture
        .wait_for("the restore dialog to close", |fixture| {
            open_conflicts(fixture).is_none()
        })
        .await;
    fixture.cx.run_until_parked();
    git_jobs_finished(&mut fixture).await;

    assert_eq!(parent_count(&root, "HEAD").await, 2);
    assert_eq!(read_file(root.join("file.txt")), BOTH_ENDS_CHANGED);
    assert_eq!(stashes(&root).await, "");
}
