use std::{path::PathBuf, sync::Arc};

use futures::channel::oneshot;
use gpui::{Entity, Modifiers, TestAppContext, VisualTestContext, point, px};
use picker::Picker;
use project::Project;
use serde_json::json;
use util::path;
use workspace::{AppState, MultiWorkspace, Workspace};

use crate::{OpenPathDelegate, OpenPathPrompt};

fn init_test(cx: &mut TestAppContext) -> Arc<AppState> {
    cx.update(|cx| {
        let state = AppState::test(cx);
        theme_settings::init(theme::LoadThemes::JustBase, cx);
        editor::init(cx);
        state
    })
}

fn draw(cx: &mut VisualTestContext) {
    cx.update(|window, cx| {
        window.refresh();
        window.draw(cx).clear(cx);
    });
}

fn replace_prompt<'a>(
    project: Entity<Project>,
    query: &str,
    cx: &'a mut TestAppContext,
) -> (
    Entity<Workspace>,
    oneshot::Receiver<Option<Vec<PathBuf>>>,
    &'a mut VisualTestContext,
) {
    cx.update(|cx| {
        cx.bind_keys([
            gpui::KeyBinding::new("down", menu::SelectNext, None),
            gpui::KeyBinding::new("tab", menu::SelectNext, None),
            gpui::KeyBinding::new("shift-tab", menu::SelectPrevious, None),
            gpui::KeyBinding::new("left", menu::SelectPrevious, Some("Prompt")),
            gpui::KeyBinding::new("right", menu::SelectNext, Some("Prompt")),
            gpui::KeyBinding::new("enter", menu::Confirm, None),
            gpui::KeyBinding::new("escape", menu::Cancel, None),
        ])
    });
    let (multi_workspace, cx) =
        cx.add_window_view(|window, cx| MultiWorkspace::test_new(project.clone(), window, cx));
    let workspace =
        multi_workspace.read_with(cx, |multi_workspace, _| multi_workspace.workspace().clone());
    let (sender, receiver) = oneshot::channel();
    workspace.update_in(cx, |workspace, window, cx| {
        let lister = project::DirectoryLister::Project(project);
        OpenPathPrompt::prompt_for_new_path(workspace, lister, None, sender, window, cx);
    });
    cx.run_until_parked();
    cx.simulate_input(query);
    cx.run_until_parked();
    (workspace, receiver, cx)
}

fn picker_stays_open(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> bool {
    workspace
        .read_with(cx, |workspace, cx| {
            workspace.active_modal::<Picker<OpenPathDelegate>>(cx)
        })
        .is_some()
}

#[gpui::test]
async fn clicks_in_the_lower_half_of_the_replace_question_hit_its_buttons(cx: &mut TestAppContext) {
    let app_state = init_test(cx);
    let fs = app_state.fs.as_fake();
    fs.insert_tree(path!("/root"), json!({ "notes.md": "" }))
        .await;
    let project = Project::test(app_state.fs.clone(), [path!("/root").as_ref()], cx).await;
    let (workspace, mut chosen, cx) = replace_prompt(project, "note", cx);

    cx.simulate_keystrokes("down enter");
    cx.run_until_parked();
    draw(cx);

    let dialogs = cx.debug_bounds_with_prefix("SURFACE-Dialog");
    assert_eq!(dialogs.len(), 1, "{dialogs:?}");
    let dialog = dialogs[0].1;
    let viewport = cx.update(|window, _| window.viewport_size());
    assert!(
        (dialog.center().x - viewport.width / 2.).abs() <= px(1.),
        "the question stands in the middle of the window: {dialog:?}"
    );
    let cancel = cx
        .debug_bounds("open-path-replace-cancel")
        .expect("Cancel is drawn");
    let replace = cx
        .debug_bounds("open-path-replace-confirm")
        .expect("Replace is drawn");
    assert!(
        cancel.center().y > dialog.center().y && replace.center().y > dialog.center().y,
        "the buttons lie in the lower half of the question: {dialog:?}"
    );

    let between_buttons = point((cancel.right() + replace.left()) / 2., replace.center().y);
    cx.simulate_click(between_buttons, Modifiers::none());
    cx.run_until_parked();
    assert_eq!(chosen.try_recv(), Ok(None), "no row behind is activated");
    assert!(
        picker_stays_open(&workspace, cx),
        "the prompt stays open after a press inside the question"
    );

    let cancel_lower = point(cancel.center().x, cancel.bottom() - px(1.));
    cx.simulate_click(cancel_lower, Modifiers::none());
    cx.run_until_parked();
    assert_eq!(chosen.try_recv(), Ok(None));
    assert!(picker_stays_open(&workspace, cx));

    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    draw(cx);
    let replace = cx
        .debug_bounds("open-path-replace-confirm")
        .expect("Replace is drawn");
    let replace_lower = point(replace.center().x, replace.bottom() - px(1.));
    cx.simulate_click(replace_lower, Modifiers::none());
    cx.run_until_parked();
    assert_eq!(
        chosen.try_recv(),
        Ok(Some(Some(vec![PathBuf::from(path!("/root/notes.md"))])))
    );
}

#[gpui::test]
async fn a_click_below_the_replace_question_hits_neither_a_row_nor_the_backdrop(
    cx: &mut TestAppContext,
) {
    let app_state = init_test(cx);
    let fs = app_state.fs.as_fake();
    fs.insert_tree(path!("/root"), json!({ "notes.md": "", "other.md": "" }))
        .await;
    let project = Project::test(app_state.fs.clone(), [path!("/root").as_ref()], cx).await;
    let (workspace, mut chosen, cx) = replace_prompt(project, "note", cx);

    cx.simulate_keystrokes("down enter");
    cx.run_until_parked();
    cx.simulate_keystrokes("tab");
    cx.run_until_parked();
    draw(cx);

    let dialog = cx
        .debug_bounds_with_prefix("SURFACE-Dialog")
        .first()
        .expect("the question is drawn")
        .1;
    let below_dialog = point(dialog.center().x, dialog.bottom() + px(12.));
    cx.simulate_click(below_dialog, Modifiers::none());
    cx.run_until_parked();
    assert_eq!(chosen.try_recv(), Ok(None), "no row behind is activated");
    assert!(
        picker_stays_open(&workspace, cx),
        "the prompt stays open after a click below the question"
    );
}
