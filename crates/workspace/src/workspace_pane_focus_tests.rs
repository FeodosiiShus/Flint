use fs::FakeFs;
use gpui::{AppContext as _, Entity, Focusable as _, TestAppContext, VisualTestContext};
use project::Project;
use serde_json::json;
use util::path;

use crate::{Pane, SplitDirection, Workspace, item::test::TestItem};

fn add_item(pane: &Entity<Pane>, label: &str, cx: &mut VisualTestContext) -> Entity<TestItem> {
    pane.update_in(cx, |pane, window, cx| {
        let item = cx.new(|cx| TestItem::new(cx).with_label(label));
        pane.add_item(Box::new(item.clone()), false, false, None, window, cx);
        item
    })
}

#[gpui::test]
async fn moving_focus_to_another_pane_redraws_the_tab_of_the_previous_pane(
    cx: &mut TestAppContext,
) {
    crate::tests::init_test(cx);
    let fs = FakeFs::new(cx.executor());
    fs.insert_tree(path!("/root"), json!({ "a.rs": "" })).await;
    let project = Project::test(fs, [path!("/root").as_ref()], cx).await;
    let (workspace, cx) = cx.add_window_view(|window, cx| Workspace::test_new(project, window, cx));
    let first_pane = workspace.read_with(cx, |workspace, _| workspace.active_pane().clone());
    let second_pane = workspace.update_in(cx, |workspace, window, cx| {
        workspace.split_pane(first_pane.clone(), SplitDirection::Right, window, cx)
    });

    let first_item = add_item(&first_pane, "first.rs", cx);
    let second_item = add_item(&second_pane, "second.rs", cx);
    let first_focus = first_pane.read_with(cx, |pane, cx| pane.focus_handle(cx));
    cx.update(|window, cx| window.focus(&first_focus, cx));
    cx.run_until_parked();

    let strong = cx.update(|_, cx| ui::pill_tab_label_color(true, cx));
    let muted = cx.update(|_, cx| ui::pill_tab_label_color(false, cx));
    assert_eq!(
        first_item.read_with(cx, |item, _| item.tab_label_color.get()),
        Some(strong)
    );
    assert_eq!(
        second_item.read_with(cx, |item, _| item.tab_label_color.get()),
        Some(muted)
    );

    let elsewhere = cx.update(|_, cx| cx.focus_handle());
    cx.update(|window, cx| window.focus(&elsewhere, cx));
    cx.run_until_parked();
    first_item.update(cx, |item, _| item.tab_label_color.set(None));
    second_item.update(cx, |item, _| item.tab_label_color.set(None));

    let second_focus = second_pane.read_with(cx, |pane, cx| pane.focus_handle(cx));
    cx.update(|window, cx| window.focus(&second_focus, cx));
    cx.run_until_parked();

    assert_eq!(
        first_item.read_with(cx, |item, _| item.tab_label_color.get()),
        Some(muted),
        "the tab of the pane that stopped being active is redrawn in the inactive colour"
    );
    assert_eq!(
        second_item.read_with(cx, |item, _| item.tab_label_color.get()),
        Some(strong)
    );
}
