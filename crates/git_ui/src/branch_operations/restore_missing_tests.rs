use gpui::TestAppContext;

use super::checkout;
use super::operation_tests::Fixture;
use crate::branch_refs::RefTarget;

#[gpui::test]
async fn a_file_removed_meanwhile_is_not_restored_as_an_empty_one(cx: &mut TestAppContext) {
    let mut fixture = Fixture::open(cx, |_, _| {}).await;
    fixture.open_file("a.txt");
    let removed = fixture.workspace.read_with(&fixture.cx, |workspace, cx| {
        let path = workspace.active_item(cx)?.project_path(cx)?;
        workspace.project().read(cx).absolute_path(&path, cx)
    });
    let removed = removed.expect("a file is open");
    fixture.run(|context, window, cx| {
        checkout::checkout(context, RefTarget::local("topic"), window, cx)
    });
    fixture.close_file("a.txt");
    fs::Fs::remove_file(fixture.fs.as_ref(), &removed, Default::default())
        .await
        .expect("the file is removed");
    fixture.cx.run_until_parked();

    fixture.run(|context, window, cx| {
        checkout::checkout(context, RefTarget::local("main"), window, cx)
    });

    assert_eq!(fixture.open_file_names(), Vec::<String>::new());
    assert!(
        fixture
            .notice_texts()
            .iter()
            .any(|(_, text)| text.contains("a.txt")),
        "{:?}",
        fixture.notice_texts()
    );
}

#[gpui::test]
async fn editors_are_left_alone_when_workspace_restoring_is_off(cx: &mut TestAppContext) {
    let mut fixture = Fixture::open(cx, |_, _| {}).await;
    fixture.update_settings(|settings| {
        settings
            .git
            .get_or_insert_default()
            .restore_workspace_on_branch_switch = Some(false);
    });
    fixture.open_file("a.txt");
    fixture.run(|context, window, cx| {
        checkout::checkout(context, RefTarget::local("topic"), window, cx)
    });
    fixture.close_file("a.txt");
    fixture.open_file("b.txt");
    fixture.run(|context, window, cx| {
        checkout::checkout(context, RefTarget::local("main"), window, cx)
    });
    assert_eq!(fixture.open_file_names(), vec!["b.txt".to_string()]);
}
