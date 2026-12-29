use super::*;
use crate::git_log::commit_table::new_tag_dialog::NewTagDialog;

fn repaint(scenario: &mut Scenario) {
    scenario.cx.update(|window, _| window.refresh());
    scenario.cx.run_until_parked();
}

async fn open_new_tag_dialog(cx: &mut TestAppContext) -> (Scenario, History) {
    let (mut scenario, history) = open_branched(cx).await;
    scenario.right_click_commit(&history.second).await;
    scenario.choose("New Tag…").await;
    scenario.wait_for_modal().await;
    (scenario, history)
}

#[gpui::test]
async fn an_invalid_tag_name_says_what_is_wrong_under_the_field(cx: &mut TestAppContext) {
    let (mut scenario, history) = open_new_tag_dialog(cx).await;
    scenario.cx.simulate_input("v0.1 test");
    repaint(&mut scenario);

    let field = scenario
        .cx
        .debug_bounds("INPUT_FIELD")
        .expect("the tag name field is painted");
    let error = scenario
        .cx
        .debug_bounds("INPUT_FIELD_ERROR")
        .expect("an invalid tag name explains why under the field");
    assert!(
        error.top() >= field.bottom(),
        "the reason sits under the field: {error:?} vs {field:?}"
    );

    scenario.cx.dispatch_action(menu::Confirm);
    scenario.cx.run_until_parked();
    assert!(scenario.modal_is_open());
    assert_eq!(git(&history.repository, &["tag", "--list"]), "");
}

#[gpui::test]
async fn the_new_tag_title_shows_the_short_hash_instead_of_the_whole_one(cx: &mut TestAppContext) {
    let (mut scenario, history) = open_new_tag_dialog(cx).await;
    repaint(&mut scenario);
    assert!(
        scenario.cx.debug_bounds("INPUT_FIELD").is_some(),
        "the dialog is painted"
    );

    let modal = scenario
        .workspace
        .read_with(&scenario.cx, |workspace, cx| {
            workspace.active_modal::<NewTagDialog>(cx)
        })
        .expect("the new tag dialog is open");
    let title = modal.read_with(&scenario.cx, |dialog, _| dialog.title.to_string());
    let full_hash = history.second.as_str();
    let short_hash = full_hash
        .get(..7)
        .expect("a commit hash is at least seven characters");

    assert!(
        !title.contains(full_hash),
        "the title repeats the whole 40-character hash and gets cut: {title}"
    );
    assert!(
        title.contains(short_hash),
        "the title does not name the commit by its short hash {short_hash}: {title}"
    );
}
