use language::Buffer;

use super::*;

const RESOLVED: &str = "resolved\ntwo\nthree\nfour\nfive\nsix\nseven\n";
const RESOLVED_THEN_EDITED: &str = "resolved\ntwo\nthree\nfour\nfive\nsix\nSEVEN\n";
const OTHER_FILE: &str = "other\n";
const OTHER_FILE_EDITED: &str = "other edited\n";
const OTHER_FILE_EDITED_PRESENT: &str = "other\nedited\n";

async fn stopped_rebase(cx: &mut TestAppContext) -> (GitFixture, PathBuf) {
    let Sandbox { directory, root } = sandbox(cx).await;
    git(&root, &["switch", "-q", "-c", "topic"]).await;
    commit_content(&root, "file.txt", FIRST_LINE_CHANGED, "theirs").await;
    git(&root, &["switch", "-q", "-c", "work", "main"]).await;
    commit_content(&root, "file.txt", FIRST_LINE_OTHER, "ours").await;
    commit_file(&root, "other.txt", OTHER_FILE.trim_end()).await;
    stop_git(&root, &["rebase", "topic"]).await;
    (GitFixture::open(cx, directory).await, root)
}

async fn stopped_cherry_pick(cx: &mut TestAppContext) -> (GitFixture, PathBuf) {
    let Sandbox { directory, root } = sandbox(cx).await;
    git(&root, &["switch", "-q", "-c", "topic"]).await;
    commit_content(&root, "file.txt", FIRST_LINE_CHANGED, "theirs").await;
    git(&root, &["switch", "-q", "main"]).await;
    commit_content(&root, "file.txt", FIRST_LINE_OTHER, "ours").await;
    commit_file(&root, "other.txt", OTHER_FILE.trim_end()).await;
    stop_git(&root, &["cherry-pick", "topic"]).await;
    (GitFixture::open(cx, directory).await, root)
}

async fn open_edited(
    fixture: &mut GitFixture,
    root: &Path,
    name: &str,
    text: &str,
) -> Entity<Buffer> {
    let project = fixture
        .workspace
        .read_with(&fixture.cx, |workspace, _| workspace.project().clone());
    let buffer = project
        .update(&mut fixture.cx, |project, cx| {
            project.open_local_buffer(root.join(name), cx)
        })
        .await
        .expect("the file opens");
    let length = buffer.read_with(&fixture.cx, |buffer, _| buffer.len());
    buffer.update(&mut fixture.cx, |buffer, cx| {
        buffer.edit([(0..length, text)], None, cx)
    });
    assert!(buffer.read_with(&fixture.cx, |buffer, _| buffer.is_dirty()));
    buffer
}

fn continue_rebase(fixture: &mut GitFixture) {
    fixture.start(|context, window, cx| {
        run_ongoing_action(context, OngoingOperationAction::ContinueRebase, window, cx)
    });
}

fn continue_cherry_pick(fixture: &mut GitFixture) {
    fixture.start(|context, window, cx| {
        run_ongoing_action(
            context,
            OngoingOperationAction::ContinueCherryPick,
            window,
            cx,
        )
    });
}

fn stopped_operation(_fixture: &mut GitFixture, root: &Path) -> bool {
    root.join(".git/rebase-merge").exists() || root.join(".git/CHERRY_PICK_HEAD").exists()
}

async fn run_continue_to_rest(fixture: &mut GitFixture) {
    // Wait for either outcome notice (refused) or completion, whichever
    // this code produces, so the same test runs with and without the fix
    // and fails on the on-disk assertions below, not on a missing notice.
    fixture
        .wait_for("the continue to settle", |fixture| {
            fixture.reported("Rebase Error")
                || fixture.reported("Continue rebase failed")
                || fixture.reported("Rebase successful")
                || fixture.reported("Continue cherry-pick failed")
                || fixture.reported("Cherry-pick continue successful")
        })
        .await;
    git_jobs_finished(fixture).await;
}

#[gpui::test]
async fn continue_rebase_saves_the_last_edit_before_running_git(cx: &mut TestAppContext) {
    let (mut fixture, root) = stopped_rebase(cx).await;
    write(&root, "file.txt", RESOLVED);
    git(&root, &["add", "file.txt"]).await;
    let _buffer = open_edited(&mut fixture, &root, "file.txt", RESOLVED_THEN_EDITED).await;

    continue_rebase(&mut fixture);
    run_continue_to_rest(&mut fixture).await;

    assert!(
        stopped_operation(&mut fixture, &root),
        "continue must not commit the staged text while the last edit is unstaged"
    );
    assert_eq!(read_file(root.join("file.txt")), RESOLVED_THEN_EDITED);
    assert_eq!(git(&root, &["show", ":file.txt"]).await, RESOLVED.trim());

    git(&root, &["add", "file.txt"]).await;
    continue_rebase(&mut fixture);
    reported(&mut fixture, "Rebase successful").await;

    assert!(!root.join(".git/rebase-merge").exists());
    assert_eq!(
        git(&root, &["show", "HEAD:file.txt"]).await,
        RESOLVED_THEN_EDITED.trim()
    );
}

#[gpui::test]
async fn continue_cherry_pick_saves_the_last_edit_before_running_git(cx: &mut TestAppContext) {
    let (mut fixture, root) = stopped_cherry_pick(cx).await;
    write(&root, "file.txt", RESOLVED);
    git(&root, &["add", "file.txt"]).await;
    let _buffer = open_edited(&mut fixture, &root, "file.txt", RESOLVED_THEN_EDITED).await;

    continue_cherry_pick(&mut fixture);
    run_continue_to_rest(&mut fixture).await;

    assert!(
        stopped_operation(&mut fixture, &root),
        "continue must not commit the staged text while the last edit is unstaged"
    );
    assert_eq!(read_file(root.join("file.txt")), RESOLVED_THEN_EDITED);
    assert_eq!(git(&root, &["show", ":file.txt"]).await, RESOLVED.trim());

    git(&root, &["add", "file.txt"]).await;
    continue_cherry_pick(&mut fixture);
    reported(&mut fixture, "Cherry-pick continue successful").await;

    assert!(!root.join(".git/CHERRY_PICK_HEAD").exists());
    assert_eq!(
        git(&root, &["show", "HEAD:file.txt"]).await,
        RESOLVED_THEN_EDITED.trim()
    );
}

#[gpui::test]
async fn continue_cherry_pick_allows_an_unrelated_unstaged_edit(cx: &mut TestAppContext) {
    let (mut fixture, root) = stopped_cherry_pick(cx).await;
    write(&root, "file.txt", RESOLVED);
    git(&root, &["add", "file.txt"]).await;
    // An unsaved edit in a tracked file the pick does not touch: with the
    // resolved file staged, Continue saves it and leaves it unstaged
    // instead of blocking or staging it into the commit.
    let _other = open_edited(&mut fixture, &root, "other.txt", OTHER_FILE_EDITED_PRESENT).await;

    continue_cherry_pick(&mut fixture);
    reported(&mut fixture, "Cherry-pick continue successful").await;
    git_jobs_finished(&mut fixture).await;

    assert!(!root.join(".git/CHERRY_PICK_HEAD").exists());
    assert_eq!(
        git(&root, &["show", "HEAD:file.txt"]).await,
        RESOLVED.trim()
    );
    assert_eq!(read_file(root.join("other.txt")), OTHER_FILE_EDITED_PRESENT);
    assert_eq!(git(&root, &["show", ":other.txt"]).await, OTHER_FILE.trim());
}

#[gpui::test]
async fn continue_cherry_pick_resolved_to_head_refuses_an_unstaged_last_edit(
    cx: &mut TestAppContext,
) {
    let (mut fixture, root) = stopped_cherry_pick(cx).await;
    // Resolve by taking HEAD's text and stage it (index equals HEAD), then
    // edit once more without saving: the saved edit is plain unstaged, so
    // git would report the pick empty and a naive continue would skip it.
    write(&root, "file.txt", FIRST_LINE_OTHER);
    git(&root, &["add", "file.txt"]).await;
    let _buffer = open_edited(&mut fixture, &root, "file.txt", RESOLVED_THEN_EDITED).await;

    continue_cherry_pick(&mut fixture);
    run_continue_to_rest(&mut fixture).await;

    assert!(
        root.join(".git/CHERRY_PICK_HEAD").exists(),
        "continue must not silently skip the pick while the last edit is unstaged"
    );
    assert_eq!(read_file(root.join("file.txt")), RESOLVED_THEN_EDITED);
    assert_eq!(
        git(&root, &["show", ":file.txt"]).await,
        FIRST_LINE_OTHER.trim()
    );

    git(&root, &["add", "file.txt"]).await;
    continue_cherry_pick(&mut fixture);
    reported(&mut fixture, "Cherry-pick continue successful").await;

    assert!(!root.join(".git/CHERRY_PICK_HEAD").exists());
    assert_eq!(
        git(&root, &["show", "HEAD:file.txt"]).await,
        RESOLVED_THEN_EDITED.trim()
    );
}

#[gpui::test]
async fn skip_commit_keeps_an_unsaved_edit_in_another_file(cx: &mut TestAppContext) {
    let (mut fixture, root) = stopped_rebase(cx).await;
    let buffer = open_edited(&mut fixture, &root, "other.txt", OTHER_FILE_EDITED).await;

    fixture.start(|context, window, cx| {
        run_ongoing_action(context, OngoingOperationAction::SkipCommit, window, cx)
    });
    // Skip resets the conflicted file, but the other tab must stay unsaved.
    fixture.cx.run_until_parked();
    git_jobs_finished(&mut fixture).await;
    assert!(!root.join(".git/rebase-merge").exists());

    assert_eq!(
        buffer.read_with(&fixture.cx, |buffer, _| buffer.text()),
        OTHER_FILE_EDITED
    );
    assert!(buffer.read_with(&fixture.cx, |buffer, _| buffer.is_dirty()));
    assert_eq!(read_file(root.join("other.txt")), OTHER_FILE.trim_end());
}

#[gpui::test]
async fn abort_rebase_keeps_an_unsaved_edit_in_another_file(cx: &mut TestAppContext) {
    let (mut fixture, root) = stopped_rebase(cx).await;
    let work = tip(&root, "refs/heads/work").await;
    let buffer = open_edited(&mut fixture, &root, "other.txt", OTHER_FILE_EDITED).await;

    fixture.start(|context, window, cx| {
        run_ongoing_action(context, OngoingOperationAction::AbortRebase, window, cx)
    });
    answer(&mut fixture, "Abort").await;
    reported(&mut fixture, "Abort rebase succeeded").await;

    assert_eq!(tip(&root, "HEAD").await, work);
    assert_eq!(
        buffer.read_with(&fixture.cx, |buffer, _| buffer.text()),
        OTHER_FILE_EDITED
    );
    assert!(buffer.read_with(&fixture.cx, |buffer, _| buffer.is_dirty()));
    assert_eq!(read_file(root.join("other.txt")), OTHER_FILE.trim_end());
    assert_eq!(read_file(root.join("file.txt")), FIRST_LINE_OTHER);
}
