use fs::FakeFs;
use gpui::{Modifiers, TestAppContext, VisualTestContext, point, px};
use project::Project;

use super::*;

#[gpui::test]
async fn a_split_handle_shows_its_line_under_the_mouse_and_hides_it_when_the_mouse_leaves(
    cx: &mut TestAppContext,
) {
    crate::tests::init_test(cx);
    let fs = FakeFs::new(cx.executor());
    let project = Project::test(fs, ["root".as_ref()], cx).await;
    let (workspace, cx) =
        cx.add_window_view(|window, cx| crate::Workspace::test_new(project, window, cx));
    workspace.update_in(cx, |workspace, window, cx| {
        let active_pane = workspace.active_pane().clone();
        workspace.split_pane(active_pane, SplitDirection::Right, window, cx);
    });
    cx.run_until_parked();
    let center = cx
        .debug_bounds("center_island")
        .expect("the center island is drawn");
    let accent = cx.update(|_, cx| gpui::Background::from(cx.theme().colors().text_accent));
    let accent_quads = |cx: &mut VisualTestContext| {
        cx.update(|window, _| {
            window
                .painted_quads()
                .into_iter()
                .filter(|quad| quad.background == accent)
                .count()
        })
    };
    let before = accent_quads(cx);
    cx.simulate_mouse_move(
        point(center.center().x, center.top() + px(60.)),
        None::<gpui::MouseButton>,
        Modifiers::none(),
    );
    cx.run_until_parked();
    let hovered = accent_quads(cx);
    assert!(hovered > before, "the split line is drawn under the mouse");
    cx.simulate_mouse_move(
        point(center.left() + px(2.), center.top() + px(2.)),
        None::<gpui::MouseButton>,
        Modifiers::none(),
    );
    cx.run_until_parked();
    assert_eq!(
        accent_quads(cx),
        before,
        "the split line disappears when the mouse leaves"
    );
}
